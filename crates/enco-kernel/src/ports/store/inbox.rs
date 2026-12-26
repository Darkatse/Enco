//! What goes into an Inbox, with the channel connection that brings it, and what became of it.
use enco_core::*;

/// State returned to the connection owner for atomic acceptance.
#[derive(Clone)]
pub struct ConnectionWrite {
    /// The connection-state key, `<protocol>:<account>`.
    pub key: String,
    /// Complete state snapshot owned by this connection.
    pub state: serde_json::Value,
    /// Protocol update accepted with this state, absent for outbound or cursor-only progress.
    pub update: Option<String>,
    /// Final settlement of a Log-derived delivery, if any.
    pub settlement: Option<DeliverySettlement>,
}

/// Where a channel message became a Session's input.
pub struct ConsumedMessage {
    /// The Session that consumed it.
    pub session: SessionId,
    /// Its position in that Session's Log.
    pub pos: LogPos,
    /// Whether its sender was the owner when it was accepted.
    pub owner: bool,
}

/// How an Event was accepted on this node, whichever node holds its Session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accepted {
    /// Accepted for the first time.
    New,
    /// The Event ID was already accepted.
    Duplicate,
    /// The target Session is archived and accepts no input.
    Archived,
    /// It names a schedule that is not active in the target Session's effective view.
    ///
    /// That is a reminder or an owner's cancel of a schedule that is cancelled, of a one-time
    /// schedule that has reminded already, or of none the Session created.
    ///
    /// The commands and reminders still in the Inbox count.
    Inactive,
    /// It goes back to where the target Session's Log on this node has no message and nothing of a
    /// Round.
    ///
    /// The position was never one, or a takeover left out what stood there.
    NothingToGoBackTo,
    /// It is the halt an archive brings, and the target Session is not archived: what archived it
    /// was left out when another node took the tree over.
    NotArchived,
}

impl Accepted {
    /// Whether the Session takes the Event neither now nor later.
    ///
    /// Only an archived Session refuses an Event that names no schedule and no entry to go back to,
    /// and is no archive's halt.
    pub fn refused(self) -> bool {
        match self {
            Self::New | Self::Duplicate => false,
            Self::Archived | Self::Inactive | Self::NothingToGoBackTo | Self::NotArchived => true,
        }
    }
}
