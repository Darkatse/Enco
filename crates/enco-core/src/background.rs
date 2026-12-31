//! Commands that go on after the calls that started them have returned.
use crate::{CallId, DateTime, NodeRef, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A command that goes on after the call that started it has returned.
///
/// The ID of that call names it. It belongs to the Session, not to the Run that started it, and it
/// stays on its node wherever the Session goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundCommand {
    /// The node it runs on.
    pub node: NodeRef,
    /// The command line, on one line and cut where it is long; the call has all of it.
    pub line: String,
    /// When the call started it.
    pub started_at: DateTime<Utc>,
    /// The file on that node its output goes to, as [`Home::portable`](crate::Home::portable)
    /// writes it.
    pub output_file: String,
}

/// The end of a command in the background, as its Session is told of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundCommandEnded {
    /// The call that started it.
    pub call: CallId,
    /// What the settlement of that call says of it.
    pub command: BackgroundCommand,
    /// How it ended.
    pub end: BackgroundCommandEnd,
    /// The last part of its output; empty when there is none.
    pub output: String,
}

/// How a command in the background ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackgroundCommandEnd {
    /// By itself, or because something other than Enco ended it.
    Exited {
        /// Its exit code; none when a signal ended it.
        code: Option<i32>,
    },
    /// The Session stopped it.
    Stopped,
    /// Enco stopped on its node while it ran. Nothing says how far it came, and it may even have gone
    /// on by itself.
    CutOff,
}

/// Reads on from the command: "`make` was stopped".
impl fmt::Display for BackgroundCommandEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exited { code: Some(code) } => write!(f, "ended with exit code {code}"),
            Self::Exited { code: None } => f.write_str("was killed"),
            Self::Stopped => f.write_str("was stopped"),
            Self::CutOff => f.write_str("was cut off"),
        }
    }
}
