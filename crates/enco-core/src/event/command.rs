//! What the commands among the Inbox's Events act on, and when they take effect.
use super::EventBody;
use crate::RunEnd;

/// What a command acts on, which decides when it takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandOn {
    /// The conversation: it is consumed between two Runs.
    Conversation,
    /// The Session itself: it is consumed at the next Round boundary, at once while idle.
    Session,
}

impl EventBody {
    /// What this command acts on; an input, which is answered and drives a Run, has none.
    ///
    /// The match is exhaustive, so a new kind of Event must decide before it compiles.
    pub fn command_on(&self) -> Option<CommandOn> {
        match self {
            Self::Backtrack { .. } | Self::Halt(..) | Self::Compact => {
                Some(CommandOn::Conversation)
            }
            Self::SetProfile { .. }
            | Self::SetWorkingDir { .. }
            | Self::CancelSchedule { .. }
            | Self::Roam { .. } => Some(CommandOn::Session),
            Self::PluginRolledBack { .. }
            | Self::UserMessage { .. }
            | Self::Reminder { .. }
            | Self::SessionMessage(..)
            | Self::ChildRunEnded { .. }
            | Self::Fork(..)
            | Self::WorkCutOff { .. }
            | Self::Contact(..)
            | Self::BackgroundCommandEnded(..) => None,
        }
    }

    /// Whether this is a command, which is not answered, rather than an input.
    pub fn is_command(&self) -> bool {
        self.command_on().is_some()
    }

    /// How the current Run ends when this command stops it, as a backtrack or a halt does at its
    /// next boundary; none for any other Event.
    ///
    /// The match is exhaustive, so a new kind of Event must decide before it compiles.
    pub fn stops_run_as(&self) -> Option<RunEnd> {
        match self {
            Self::Backtrack { .. } => Some(RunEnd::Backtracked),
            Self::Halt(..) => Some(RunEnd::Halted),
            Self::PluginRolledBack { .. }
            | Self::UserMessage { .. }
            | Self::Reminder { .. }
            | Self::SessionMessage(..)
            | Self::ChildRunEnded { .. }
            | Self::Fork(..)
            | Self::WorkCutOff { .. }
            | Self::Contact(..)
            | Self::BackgroundCommandEnded(..)
            | Self::Compact
            | Self::SetProfile { .. }
            | Self::SetWorkingDir { .. }
            | Self::CancelSchedule { .. }
            | Self::Roam { .. } => None,
        }
    }

    /// Whether this command supersedes the inputs before it, which are then not answered: one that
    /// stops the current Run does.
    pub fn supersedes_inputs(&self) -> bool {
        self.stops_run_as().is_some()
    }

    /// Whether this command leaves the inputs before it as they were: a compaction request or a
    /// command acting on the Session.
    ///
    /// It is consumed on its own: the model does not see it, it starts no Run, and a reply owed or
    /// awaited, a halt and the reply destination stand as they were.
    pub fn leaves_inputs(&self) -> bool {
        self.is_command() && !self.supersedes_inputs()
    }

    /// Whether this command holds from the moment it is accepted, before the Session consumes it.
    ///
    /// The effective view shows a change to the Session, and while a halt waits the Session starts
    /// nothing in another. Anything else waits for the Session to act, a roam too.
    pub fn holds_once_accepted(&self) -> bool {
        match self {
            Self::SetProfile { .. }
            | Self::SetWorkingDir { .. }
            | Self::CancelSchedule { .. }
            | Self::Halt(..) => true,
            Self::PluginRolledBack { .. }
            | Self::UserMessage { .. }
            | Self::Reminder { .. }
            | Self::Backtrack { .. }
            | Self::SessionMessage(..)
            | Self::ChildRunEnded { .. }
            | Self::Fork(..)
            | Self::WorkCutOff { .. }
            | Self::Contact(..)
            | Self::BackgroundCommandEnded(..)
            | Self::Compact
            | Self::Roam { .. } => false,
        }
    }
}
