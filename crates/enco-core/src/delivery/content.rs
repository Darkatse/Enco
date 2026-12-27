use crate::{
    AttemptId, AttemptPurpose, AttemptResult, Entry, EntryBody, LogPos, Outgoing, ReplyDestination,
    RoundEnd, RunEnd, StoredOutcome,
};

/// What a Session hands to its reply destination at a delivery boundary.
#[derive(Debug, Clone, PartialEq)]
pub enum Deliverable {
    /// The reply that ended a Round.
    Reply(String),
    /// A `message_send` payload, handed over as its call settles.
    Message(Outgoing),
    /// How a Run that did not complete ended, handed over instead of a reply; never `Completed`.
    RunEnded(RunEnd),
}

/// A Log entry at which a Session hands content to its reply destination, or would if it had
/// any.
#[derive(Debug, Clone, PartialEq)]
pub struct Boundary {
    /// Where replies go at this entry.
    pub destination: Option<ReplyDestination>,
    /// Content to hand over; absent for a Round that ended without a reply, for a Run that
    /// completed, and where another node took the Session over.
    pub deliverable: Option<Deliverable>,
}

/// Folds a Session's Log, in order, into what it hands to its reply destination.
///
/// This is the only definition of that content: the channel shell and the delivery to a parent
/// both fold through it. A Round that replies has no tool calls, so no reply is in progress at a
/// boundary and resuming after one needs only the destination there.
#[derive(Debug, Clone, Default)]
pub struct DeliveryProjection {
    destination: Option<ReplyDestination>,
    reply_attempt: Option<AttemptId>,
    reply: String,
}

impl DeliveryProjection {
    /// Resume folding after a boundary that recorded this destination.
    pub fn resume(destination: Option<ReplyDestination>) -> Self {
        Self {
            destination,
            ..Self::default()
        }
    }

    /// How far back folding the end of a Log must start to reach the state folding all of it does.
    ///
    /// That is the latest Round start, which clears the reply in progress, or the latest input
    /// that chose a destination, whichever is earlier; `None` when either may lie before `entries`.
    pub fn reach(entries: &[Entry]) -> Option<LogPos> {
        let latest = |chooses: fn(&EntryBody) -> bool| {
            entries
                .iter()
                .rev()
                .find(|entry| chooses(&entry.body))
                .map(|entry| entry.pos)
        };
        let round = latest(|body| matches!(body, EntryBody::RoundStarted { .. }))?;
        let destination = latest(|body| match body {
            EntryBody::EventConsumed { event } => event.reply_destination().is_some(),
            _ => false,
        })?;
        Some(round.min(destination))
    }

    /// Where replies go after the entries folded so far: the latest input that asked for a reply.
    pub fn destination(&self) -> Option<&ReplyDestination> {
        self.destination.as_ref()
    }

    /// Fold the next entry; returns the boundary it completes, if it is one.
    pub fn step(&mut self, entry: &Entry) -> Option<Boundary> {
        let deliverable = match &entry.body {
            EntryBody::EventConsumed { event } => {
                if let Some(next) = event.reply_destination() {
                    self.destination = Some(next);
                }
                return None;
            }
            EntryBody::RoundStarted { .. } => {
                self.reply.clear();
                self.reply_attempt = None;
                return None;
            }
            EntryBody::AttemptStarted {
                attempt,
                purpose: AttemptPurpose::Reply,
                ..
            } => {
                self.reply_attempt = Some(*attempt);
                return None;
            }
            EntryBody::AttemptSettled {
                attempt,
                result: AttemptResult::Completed { message, .. },
                ..
            } if Some(*attempt) == self.reply_attempt => {
                self.reply = message.joined_text();
                return None;
            }
            EntryBody::ToolCallSettled {
                result:
                    StoredOutcome {
                        outgoing: Some(outgoing),
                        ..
                    },
                ..
            } => Some(Deliverable::Message(outgoing.clone())),
            EntryBody::RoundEnded { end, .. } => matches!(end, RoundEnd::Replied)
                .then(|| Deliverable::Reply(std::mem::take(&mut self.reply))),
            EntryBody::RunEnded { end, .. } => {
                unfinished(end).then(|| Deliverable::RunEnded(end.clone()))
            }
            // A Run whose end the Log does not have goes no further than here.
            body if body.taken_over_at().is_some() => None,
            _ => return None,
        };
        Some(Boundary {
            destination: self.destination.clone(),
            deliverable,
        })
    }
}

/// Whether a Run ended without completing; its end is handed over instead of a reply.
fn unfinished(end: &RunEnd) -> bool {
    !matches!(end, RunEnd::Completed)
}

/// Whether an entry answers the inputs consumed before it: a Round's reply, or how a Run that did
/// not complete ended.
pub(super) fn answers(body: &EntryBody) -> bool {
    match body {
        EntryBody::RoundEnded {
            end: RoundEnd::Replied,
            ..
        } => true,
        EntryBody::RunEnded { end, .. } => unfinished(end),
        _ => false,
    }
}
