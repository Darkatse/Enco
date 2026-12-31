//! What goes into an Inbox, with the channel connection that brings it, and what became of it.
use enco_core::*;
use serde::{Deserialize, Serialize};

/// What the connection of a channel account commits, with the input it brings, if any.
#[derive(Clone)]
pub struct ConnectionWrite {
    /// The account the connection is for.
    pub account: ChannelAccount,
    /// The hold of the account in which this node has the connection.
    pub held: Epoch,
    /// The complete state it has from then on.
    pub state: serde_json::Value,
    /// What it is done with from then on; none when only its state changes.
    pub handled: Option<Handled>,
}

/// What a connection is done with once and for all, which its later commits do not change.
///
/// What it is still busy with is in its state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Handled {
    /// The update of the service with this key, which it accepted.
    Update(String),
    /// A delivery, with its final outcome.
    Delivery(DeliverySettlement),
    /// A Session through the end of its Log: nothing of it is left to deliver or to show.
    ///
    /// A takeover may leave that end out. The Session goes on then, and its Log ends elsewhere, if
    /// it ends again.
    Session {
        /// The Session.
        id: SessionId,
        /// Where the entry stands that ended its Log.
        end: LogPos,
    },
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
    /// The target Session was given the Event before, by its ID.
    Duplicate,
    /// The target Session is archived and accepts no input.
    Archived,
    /// It names something that the target Session is through with, by the Session's effective view.
    ///
    /// That is a schedule, in a reminder or an owner's cancel, that is cancelled, that was to remind
    /// once and has, or that the Session never created. Or it is a command in the background, whose
    /// end this is, when the Session was halted since the call that started it.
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
    /// Only an archived Session refuses an Event that names no schedule, no command of its and no
    /// entry to go back to, and is no archive's halt.
    pub fn refused(self) -> bool {
        match self {
            Self::New | Self::Duplicate => false,
            Self::Archived | Self::Inactive | Self::NothingToGoBackTo | Self::NotArchived => true,
        }
    }
}
