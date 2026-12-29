//! Sends of one message, part by part, each with a bounded number of attempts and in the pace that
//! the protocol asks for.
use super::*;

pub(in crate::channel) struct Sent {
    pub outcome: Settlement,
    /// The protocol's IDs for the parts confirmed sent, in order.
    pub messages: Vec<String>,
    pub origins: Vec<MappingOrigin>,
    pub fatal: Option<Fault>,
}

/// Serializes paced sends across deliveries and command receipts, outside the connection owner.
pub(in crate::channel) struct PacingGate {
    gap: Option<ChannelPacingGap>,
    finished: tokio::sync::Mutex<Option<tokio::time::Instant>>,
}

impl PacingGate {
    pub fn new(gap: Option<ChannelPacingGap>) -> Self {
        Self {
            gap,
            finished: tokio::sync::Mutex::new(None),
        }
    }

    /// Run `send` in turn, after the gap since the previous one finished.
    async fn paced<T>(&self, send: impl Future<Output = T>) -> T {
        let Some(gap) = self.gap else {
            return send.await;
        };
        let mut finished = self.finished.lock().await;
        let now = tokio::time::Instant::now();
        let earliest = finished.map_or(now, |last| {
            last + Duration::from_millis(u64::from(gap.minimum_ms))
        });
        let jitter = Duration::from_millis(u64::from(rand::random_range(0..=gap.jitter_ms)));
        tokio::time::sleep_until(earliest.max(now) + jitter).await;
        let result = send.await;
        *finished = Some(tokio::time::Instant::now());
        result
    }
}

/// Send every part of `message` in turn; none when nothing of it was sent, for this node may not
/// speak for the account any more.
///
/// Each successful part leaves this loop permanently; unknown effects are never retried.
pub(in crate::channel) async fn send(
    adapter: Arc<dyn Adapter>,
    kernel: Arc<Kernel>,
    code: CodeRef,
    target: String,
    message: Outgoing<FileData>,
    stop: CancellationToken,
    pacing: Arc<PacingGate>,
) -> Result<Option<Sent>, ChannelError> {
    let parts = match health::call(&kernel, &code, adapter.split(message)).await {
        Ok(parts) => parts,
        Err(ChannelError::Protocol(ChannelCallError::Protocol(error))) => {
            return Ok(Some(Sent {
                outcome: Settlement::Failed {
                    failure: error.failure.clone(),
                },
                messages: Vec::new(),
                origins: Vec::new(),
                fatal: error.fatal.then_some(*error),
            }));
        }
        Err(error) => return Err(error),
    };
    let mut origins = Vec::new();
    let mut messages = Vec::with_capacity(parts.len());
    for (part, message) in parts.iter().enumerate() {
        let mut backoff = ChannelBackoff::default();
        for attempt in 1..=CHANNEL_ATTEMPTS {
            // A send future has effects: await it, and its gap, even after cancellation.
            let sent = health::call(&kernel, &code, adapter.send(&target, message));
            match pacing.paced(sent).await {
                Ok(sent) => {
                    if let Some(id) = sent.message {
                        messages.push(id);
                    }
                    origins.push(sent.origin);
                    break;
                }
                Err(ChannelError::Protocol(ChannelCallError::Protocol(mut error))) => {
                    if let Some(origin) = &error.origin {
                        origins.push(*origin);
                    }
                    if !error.unknown
                        && !error.fatal
                        && error.failure.retryable
                        && attempt < CHANNEL_ATTEMPTS
                        && !wait(backoff.next(error.retry_after), &stop).await
                    {
                        continue;
                    }
                    if error.unknown {
                        error.failure.retryable = false;
                    }
                    error.failure.message = format!(
                        "part {}/{} ({} earlier parts sent): {}",
                        part + 1,
                        parts.len(),
                        part,
                        error.failure.message
                    );
                    let outcome = if error.unknown {
                        Settlement::Unknown {
                            failure: error.failure.clone(),
                        }
                    } else {
                        Settlement::Failed {
                            failure: error.failure.clone(),
                        }
                    };
                    return Ok(Some(Sent {
                        outcome,
                        messages,
                        origins,
                        fatal: error.fatal.then_some(*error),
                    }));
                }
                Err(ChannelError::Protocol(ChannelCallError::NotSent(_))) => {
                    return Ok((part > 0).then(|| Sent::cut_off(part, &parts, messages, origins)));
                }
                Err(error) => return Err(error),
            }
        }
        if stop.is_cancelled() && part + 1 < parts.len() {
            return Ok(Some(Sent::cut_off(part + 1, &parts, messages, origins)));
        }
    }
    Ok(Some(Sent {
        outcome: Settlement::Ok,
        messages,
        origins,
        fatal: None,
    }))
}

impl Sent {
    /// What came of `parts` when the connection stopped after it sent `sent` of them, at least one:
    /// those it did not send are not sent later.
    fn cut_off(
        sent: usize,
        parts: &[Outgoing<FileData>],
        messages: Vec<String>,
        origins: Vec<MappingOrigin>,
    ) -> Self {
        Self {
            outcome: Settlement::Failed {
                failure: Failure {
                    code: code::CANCELLED.into(),
                    message: format!(
                        "channel stopped after sending {sent} of {} parts",
                        parts.len()
                    ),
                    retryable: false,
                },
            },
            messages,
            origins,
            fatal: None,
        }
    }
}

async fn wait(delay: Duration, stop: &CancellationToken) -> bool {
    tokio::select! {
        biased;
        _ = stop.cancelled() => true,
        _ = tokio::time::sleep(delay) => false,
    }
}
