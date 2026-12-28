//! How the command line shows what the daemon answers.
use crate::protocol::{Command, FullNodeCommand, Output};

/// Tell the owner, beside the output, the note an answer carries, if it does.
#[expect(
    clippy::print_stderr,
    reason = "a note is for the owner, kept off standard output"
)]
pub(crate) fn show_note(answer: &serde_json::Value) {
    if let Some(note) = answer["note"].as_str() {
        eprintln!("{note}");
    }
}

impl Output {
    pub(crate) fn for_json(json: bool) -> Self {
        if json { Self::Json } else { Self::Document }
    }
}

impl Command {
    /// How its answer is to be shown.
    pub(crate) fn output(&self) -> Output {
        match self {
            Self::Status { output } | Self::Nodes { output } | Self::SetNode { output, .. } => {
                *output
            }
            Self::Full(command) => command.output(),
        }
    }
}

impl FullNodeCommand {
    fn output(&self) -> Output {
        match self {
            Self::Secrets { output }
            | Self::RemoveNode { output, .. }
            | Self::SetVoters { output, .. }
            | Self::Apply { output, .. }
            | Self::History { output, .. }
            | Self::Rewind { output, .. }
            | Self::PluginRename { output, .. } => *output,
            Self::Takeover { .. } => Output::Document,
            Self::Send { .. }
            | Self::Subscribe { .. }
            | Self::Cancel { .. }
            | Self::Halt { .. }
            | Self::Roam { .. }
            | Self::Archive { .. }
            | Self::Backtrack { .. }
            | Self::Schedules { .. }
            | Self::CancelSchedule { .. }
            | Self::Memories { .. }
            | Self::ForgetMemory { .. }
            | Self::Sessions { .. }
            | Self::Log { .. }
            | Self::Rollback { .. }
            | Self::PluginScaffold { .. }
            | Self::Inspect { .. }
            | Self::SetProfile { .. }
            | Self::SetWorkingDir { .. }
            | Self::SafeMode { .. }
            | Self::SetSecret { .. }
            | Self::Invite { .. }
            | Self::RemoveSecret { .. } => Output::Json,
        }
    }
}
