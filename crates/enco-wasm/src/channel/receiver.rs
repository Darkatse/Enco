//! Runs one protocol state machine and hands readings to the connection without waiting for preparation.
//!
//! What it keeps open to the service, a request that waits for news or a socket, it lets go of once
//! this node may send nothing for now. The next one then waits until it may again.
use super::{Connection, convert, wire};
use enco_core::{Failure, MappingOrigin, code};
use enco_kernel::{
    CHANNEL_MAX_BACKOFF, CHANNEL_UNANSWERED_MAX, ChannelBackoff, ChannelCallError, ChannelFault,
    ChannelReading,
};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinSet,
    time::Instant,
};
use tokio_util::sync::CancellationToken;

pub(super) struct Receiver {
    pub connection: Connection,
    identity: wire::Identity,
    state: Option<String>,
    readings: mpsc::UnboundedSender<ChannelReading>,
    acknowledgments: JoinSet<()>,
    pub stop: CancellationToken,
}

pub(super) struct Actions {
    pub frames: Vec<String>,
    pub timer: Option<u32>,
    pub reconnect: bool,
}

pub(super) async fn receive(
    connection: &Connection,
    protocol: Option<Value>,
    readings: mpsc::UnboundedSender<ChannelReading>,
    stop: CancellationToken,
) -> Result<(), ChannelCallError> {
    let mut receiver = Receiver {
        connection: connection.clone(),
        identity: convert::identity(&connection.identity),
        state: protocol.map(|value| value.to_string()),
        readings,
        acknowledgments: JoinSet::new(),
        stop,
    };
    let result = receiver.run().await;
    // Confirmation has already reached the service; stopping waits for its result.
    while let Some(result) = receiver.acknowledgments.join_next().await {
        result.map_err(|error| task_error(format!("channel acknowledgment task: {error}")))?;
    }
    result
}

impl Receiver {
    /// Read until stopped.
    ///
    /// Retryable failures, and sockets that end before living as long as the longest backoff, wait
    /// a doubling backoff first, so a peer that keeps closing at once is not reconnected in a tight
    /// loop. When nothing but failures came for [`CHANNEL_UNANSWERED_MAX`], the last of them is the
    /// outcome, for another node may fare better.
    async fn run(&mut self) -> Result<(), ChannelCallError> {
        let mut backoff = ChannelBackoff::default();
        let mut failing_since = None;
        while !self.stop.is_cancelled() {
            let delay = match self.read().await {
                Ok(Some(lived)) if lived < CHANNEL_MAX_BACKOFF => {
                    failing_since = None;
                    backoff.next(None)
                }
                Ok(_) => {
                    failing_since = None;
                    backoff = ChannelBackoff::default();
                    continue;
                }
                Err(ChannelCallError::Protocol(error))
                    if !error.fatal
                        && error.failure.retryable
                        && failing_since.get_or_insert_with(Instant::now).elapsed()
                            < CHANNEL_UNANSWERED_MAX =>
                {
                    tracing::warn!(%error, "channel receive will retry");
                    backoff.next(error.retry_after)
                }
                Err(error) => return Err(error),
            };
            tokio::select! {
                () = self.stop.cancelled() => break,
                () = tokio::time::sleep(delay) => {}
            }
        }
        Ok(())
    }

    /// One read; for a socket, how long it stayed open.
    async fn read(&mut self) -> Result<Option<Duration>, ChannelCallError> {
        let next = self
            .connection
            .transport
            .mapper
            .call(async |guest, store| {
                guest
                    .call_read(store, &self.identity, self.state.as_ref())
                    .await
            })
            .await
            .map_err(|failure| convert::failure(failure, false, None))?
            .map_err(|fault| convert::fault(fault, None));
        let next = match next {
            Err(fault)
                if fault.failure.code == code::CHANNEL_INVALID_STATE && self.state.is_some() =>
            {
                let (accepted, committed) = oneshot::channel();
                self.readings
                    .send(ChannelReading::Reset {
                        failure: fault.failure,
                        accepted,
                    })
                    .map_err(|_| task_error("channel preparation stopped"))?;
                self.accepted(committed).await?;
                self.state = None;
                return Ok(None);
            }
            other => other?,
        };
        match next {
            wire::ReadStep::Request(request) => self.request(request).await.map(|()| None),
            wire::ReadStep::Socket(socket) => {
                let opened = Instant::now();
                super::socket::receive(self, socket).await?;
                Ok(Some(opened.elapsed()))
            }
        }
    }

    async fn request(&mut self, request: wire::HttpRequest) -> Result<(), ChannelCallError> {
        let response = tokio::select! {
            () = self.stop.cancelled() => return Ok(()),
            response = self.long_poll(request) => match response? {
                Some(response) => response,
                None => return Ok(()),
            },
        };
        let (accepted, committed) = oneshot::channel();
        self.arrived(wire::Arrival::Response(response), Some(accepted))
            .await?;
        // A request protocol may acknowledge its previous batch by making the next request.
        self.accepted(committed).await
    }

    /// The response to `request`, which the service may hold back until it has something to tell.
    ///
    /// None when the request is given up, for this node may send nothing for now.
    async fn long_poll(
        &self,
        request: wire::HttpRequest,
    ) -> Result<Option<wire::HttpResponse>, ChannelCallError> {
        let hold = &self.connection.hold;
        // It counts as suspended for as long as it may not send.
        hold.may_send().await?;
        tokio::select! {
            response = self.connection.http(request) => response.map(Some),
            () = hold.suspended() => Ok(None),
        }
    }

    async fn accepted(&self, committed: oneshot::Receiver<()>) -> Result<(), ChannelCallError> {
        tokio::select! {
            () = self.stop.cancelled() => Ok(()),
            result = committed => result.map_err(|_| task_error("channel reading was not accepted")),
        }
    }

    pub async fn arrived(
        &mut self,
        arrival: wire::Arrival,
        accepted: Option<oneshot::Sender<()>>,
    ) -> Result<Actions, ChannelCallError> {
        while let Some(result) = self.acknowledgments.try_join_next() {
            result.map_err(|error| task_error(format!("channel acknowledgment task: {error}")))?;
        }
        let (reading, origin) = self.interpreted(&arrival).await?;
        let wire::Reading {
            messages,
            state,
            frames,
            acknowledgments,
            timer,
            reconnect,
        } = reading;
        if matches!(arrival, wire::Arrival::Response(_))
            && (!frames.is_empty() || timer.is_some() || reconnect)
        {
            return Err(task_error(
                "channel request reading returned socket actions",
            ));
        }
        let protocol = state
            .as_deref()
            .map(|state| convert::json(state, "channel protocol state"))
            .transpose()
            .map_err(|failure| convert::failure(failure, false, origin))?;
        let messages = messages
            .into_iter()
            .enumerate()
            .map(|(index, message)| {
                let origin = origin.ok_or_else(|| {
                    task_error("channel timer returned a message without external input")
                })?;
                let index = u32::try_from(index).map_err(|error| task_error(error.to_string()))?;
                convert::message(message, MappingOrigin { index, ..origin })
                    .map_err(|failure| convert::failure(failure, false, Some(origin)).into())
            })
            .collect::<Result<Vec<_>, ChannelCallError>>()?;
        if let Some(state) = state {
            self.state = Some(state);
        }
        let (confirmed, acknowledged) = oneshot::channel();
        if acknowledgments.is_empty() {
            let _ = confirmed.send(());
        } else {
            let connection = self.connection.clone();
            self.acknowledgments.spawn(async move {
                futures_util::future::join_all(acknowledgments.into_iter().map(|request| {
                    let connection = &connection;
                    async move {
                        if let Err(error) = connection.notice(request).await {
                            tracing::warn!(%error, "channel acknowledgment failed");
                        }
                    }
                }))
                .await;
                let _ = confirmed.send(());
            });
        }
        self.readings
            .send(ChannelReading::Batch {
                messages,
                protocol,
                accepted,
                acknowledged,
            })
            .map_err(|_| task_error("channel preparation stopped"))?;
        Ok(Actions {
            frames,
            timer,
            reconnect,
        })
    }

    /// What the mapper asks of the host after `arrival`, and the origin of what it gives.
    ///
    /// The call is recorded when it fails or asks for anything. One that asks for nothing, such as
    /// for a poll that brought no news, leaves nothing that would be traced back to it.
    async fn interpreted(
        &self,
        arrival: &wire::Arrival,
    ) -> Result<(wire::Reading, Option<MappingOrigin>), ChannelCallError> {
        let mut interpreted = self
            .connection
            .transport
            .mapper
            .call(async |guest, store| {
                guest
                    .call_received(store, &self.identity, self.state.as_ref(), arrival)
                    .await
            })
            .await
            .map_err(|failure| convert::failure(failure, false, None))
            .and_then(|reading| reading.map_err(|fault| convert::fault(fault, None)));
        if let Ok(reading) = &mut interpreted {
            // A mapper may give back the state it was given, which changes nothing.
            let given = self.state.as_ref();
            reading.state.take_if(|state| given == Some(state));
        }
        let origin = match &interpreted {
            Ok(reading) if asks_nothing(reading) => None,
            Ok(_) | Err(_) => self.record(arrival).await?,
        };
        match interpreted {
            Ok(reading) => Ok((reading, origin)),
            Err(fault) => Err(ChannelFault { origin, ..fault }.into()),
        }
    }

    /// Record the call that interprets `arrival`; none for a timer, which is no external input.
    async fn record(
        &self,
        arrival: &wire::Arrival,
    ) -> Result<Option<MappingOrigin>, ChannelCallError> {
        let arrival = match arrival {
            wire::Arrival::Response(response) => {
                let transport = &self.connection.transport;
                json!({"response": transport.response_record(response).await?})
            }
            wire::Arrival::Frame(frame) => json!({"frame": frame}),
            wire::Arrival::Closed(wire::Closure { code, reason }) => {
                json!({"closed": {"code": code, "reason": reason}})
            }
            wire::Arrival::Timer => return Ok(None),
        };
        self.connection.transport.record("received", json!({
            "identity": {"protocol": self.identity.protocol, "account": self.identity.account, "facts": self.identity.facts},
            "state": self.state, "arrival": arrival,
        })).await.map(Some).map_err(Into::into)
    }
}

/// Whether the mapper leaves the host nothing to accept, keep or do.
fn asks_nothing(reading: &wire::Reading) -> bool {
    let wire::Reading {
        messages,
        state,
        frames,
        acknowledgments,
        timer,
        reconnect,
    } = reading;
    messages.is_empty()
        && state.is_none()
        && frames.is_empty()
        && acknowledgments.is_empty()
        && timer.is_none()
        && !reconnect
}

fn task_error(message: impl Into<String>) -> ChannelCallError {
    convert::failure(
        Failure {
            code: code::PLUGIN_CONTRACT.into(),
            message: message.into(),
            retryable: false,
        },
        false,
        None,
    )
    .into()
}

pub(super) fn network_error(message: String) -> ChannelFault {
    ChannelFault {
        failure: Failure {
            code: code::CHANNEL_NETWORK.into(),
            message,
            retryable: true,
        },
        unknown: false,
        fatal: false,
        retry_after: None,
        origin: None,
    }
}
