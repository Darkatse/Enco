//! The configured channels: how each stands on this node, and the deliveries that failed for good.
use super::code;
use crate::{
    channel::{ChannelState, ChannelStatus},
    clock::local_time,
    limits::CHANNEL_OTHERS_FIRST,
};
use enco_core::{Settlement, Tz};
use enco_kernel::name_list;

/// What the status says of `channels`, on a node that has `lost_contact` or not.
pub(super) fn channels(
    out: &mut String,
    channels: &[ChannelStatus],
    lost_contact: bool,
    timezone: Tz,
) {
    let each = channels
        .iter()
        .map(|channel| format!("{} {}", code(&channel.name), word(&channel.state)));
    let each: Vec<_> = each.collect();
    if !each.is_empty() {
        out.push_str(&format!("Channels: {}\n", each.join(" · ")));
    }
    for channel in channels {
        for line in lines(channel, lost_contact) {
            out.push_str(&format!("- {line}\n"));
        }
        for status in &channel.recent_failures {
            let failure = &status.settlement;
            let outcome = match &failure.outcome {
                Settlement::Ok => "ok".into(),
                Settlement::Failed { failure } => format!("failed: {}", failure.message),
                Settlement::Unknown { failure } => format!("unknown: {}", failure.message),
            };
            out.push_str(&format!(
                "- {} · Session {} · target {}: {outcome}\n",
                local_time(failure.at, timezone),
                code(&status.session.name),
                code(&failure.delivery.target)
            ));
        }
    }
}

fn word(state: &ChannelState) -> &'static str {
    match state {
        ChannelState::Opening { .. } => "opening",
        ChannelState::Standby { .. } => "standing by",
        ChannelState::Running => "running",
        ChannelState::Stopped { .. } => "stopped",
        ChannelState::Duplicate { .. } => "duplicate",
        ChannelState::AwaitingSecret { .. } => "awaiting a secret",
        ChannelState::Elsewhere { .. } => "not for this node",
    }
}

/// What there is to say of `channel` beyond that.
fn lines(channel: &ChannelStatus, lost_contact: bool) -> Vec<String> {
    let name = code(&channel.name);
    match &channel.state {
        ChannelState::Opening {
            retrying: Some(failure),
        } => vec![format!("{name} retries opening after: {}", failure.reason)],
        ChannelState::Standby {
            holder,
            others_first,
            copy_stopped,
        } => {
            let held = match holder {
                Some(holder) => format!(
                    "{name} runs on {} now; this node can go on with it",
                    code(holder)
                ),
                None => format!(
                    "{name} runs on no node now; this node takes it unless one that comes first does"
                ),
            };
            let others_first = others_first.as_ref().map(|failure| {
                format!(
                    "{name} got no answer from its service while it ran on this node, so the other nodes come first for {} minutes: {}",
                    CHANNEL_OTHERS_FIRST.as_secs() / 60,
                    failure.reason
                )
            });
            let stopped = copy_stopped.as_ref().map(|reason| {
                format!(
                    "this node hears no more of what {name} does elsewhere, and would go on with it from where that stopped: {reason}"
                )
            });
            let all = [Some(held), others_first, stopped];
            all.into_iter().flatten().collect()
        }
        ChannelState::Running if lost_contact => vec![format!(
            "{name} neither reads nor sends anything until this node is back in contact; a node listed after it may take it meanwhile"
        )],
        ChannelState::Stopped {
            failure: Some(failure),
        } => vec![format!("{name} stopped: {}", failure.reason)],
        ChannelState::Duplicate { served_by } => vec![format!(
            "{name} does not run: channel {} is for the same account",
            code(served_by)
        )],
        ChannelState::AwaitingSecret { secret } => vec![format!(
            "{name} opens once the secret {} has a value on this node",
            code(secret)
        )],
        ChannelState::Elsewhere { nodes } => vec![format!(
            "{name} runs only on {}; the status there says which has it now",
            name_list(nodes.iter())
        )],
        ChannelState::Opening { retrying: None }
        | ChannelState::Running
        | ChannelState::Stopped { failure: None } => Vec::new(),
    }
}
