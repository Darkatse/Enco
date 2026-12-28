//! Converts the history a composer is given, what each item of it says included.
//!
//! Records are destructured in full, so a field added on the host's side fails to compile until
//! someone decides how it crosses.
use crate::{
    bindings::composers as wire, composer_events as event, composer_node as nodes, convert,
};
use enco_core::*;
use enco_kernel::{Transcript, TranscriptFact, TranscriptItem};
use std::collections::{BTreeMap, HashMap};

/// `names_nodes` says whether the composer may be told of nodes by name, as only a Session with the
/// owner's context is.
pub(super) fn record(
    transcript: &Transcript,
    paths: &HashMap<ContentHash, String>,
    factory: &BTreeMap<PluginId, ContentHash>,
    names_nodes: bool,
) -> Result<wire::Transcript, Failure> {
    let Transcript {
        summary,
        items,
        round_ends,
        run_ends,
    } = transcript;
    Ok(wire::Transcript {
        summary: summary.clone(),
        items: items
            .iter()
            .map(|item| self::item(item, paths, factory, names_nodes))
            .filter_map(Result::transpose)
            .collect::<Result<_, _>>()?,
        round_ends: round_ends.iter().copied().map(event::pos).collect(),
        run_ends: run_ends
            .iter()
            .map(|(pos, end)| wire::RunEnded {
                pos: event::pos(*pos),
                end: convert::run_end(end),
            })
            .collect(),
    })
}

/// The record of `item`; none for one that says nothing without the names of nodes.
fn item(
    item: &TranscriptItem,
    paths: &HashMap<ContentHash, String>,
    factory: &BTreeMap<PluginId, ContentHash>,
    names_nodes: bool,
) -> Result<Option<wire::TranscriptItem>, Failure> {
    let TranscriptItem {
        pos,
        message: recorded,
        fact,
    } = item;
    let fact = match fact {
        // The producing Provider code only decides which plugin its extensions replay to.
        TranscriptFact::Reply(_) | TranscriptFact::CallResult => wire::TranscriptFact::Agent,
        TranscriptFact::Input(value) => {
            wire::TranscriptFact::Input(event::event(value, paths, factory, names_nodes)?)
        }
        TranscriptFact::HolderChanged { from, to, cause } => {
            wire::TranscriptFact::HolderChanged(match cause {
                ArrivalCause::Roam { by } => {
                    wire::HolderChange::Roam(names_nodes.then(|| wire::Roam {
                        from: from.to_string(),
                        to: to.to_string(),
                        by: by.as_ref().map(|by| by.name.to_string()),
                    }))
                }
                // The node the Log was last written at may be one before the holder.
                ArrivalCause::Takeover {
                    holder,
                    removed,
                    absent_since,
                } => {
                    let absent_since = absent_since.map(event::datetime).transpose()?;
                    wire::HolderChange::Takeover(names_nodes.then(|| wire::Takeover {
                        from: holder.name.to_string(),
                        removed: *removed,
                        to: to.to_string(),
                        absent_since,
                    }))
                }
            })
        }
        TranscriptFact::RoamFailed { .. } | TranscriptFact::NodeIntroduced(_) if !names_nodes => {
            return Ok(None);
        }
        TranscriptFact::RoamFailed {
            from,
            to,
            by,
            failure,
        } => wire::TranscriptFact::RoamFailed(wire::RoamFailed {
            from: from.to_string(),
            to: to.to_string(),
            by: by.as_ref().map(|by| by.name.to_string()),
            failure: roam_failure(failure),
        }),
        TranscriptFact::NodeIntroduced(introduction) => {
            wire::TranscriptFact::NodeIntroduced(nodes::introduction(introduction))
        }
    };
    Ok(Some(wire::TranscriptItem {
        pos: event::pos(*pos),
        fact,
        message: message(recorded, paths)?,
    }))
}

fn roam_failure(failure: &RoamFailure) -> wire::RoamFailure {
    match failure {
        RoamFailure::NotRecorded => wire::RoamFailure::NotRecorded,
        RoamFailure::CopyIncomplete => wire::RoamFailure::CopyIncomplete,
        RoamFailure::Restarted => wire::RoamFailure::Restarted,
        RoamFailure::Obstacle(obstacle) => match obstacle {
            RoamObstacle::NotMember => wire::RoamFailure::NotMember,
            RoamObstacle::NotConnected => wire::RoamFailure::NotConnected,
            RoamObstacle::OutOfContact => wire::RoamFailure::OutOfContact,
            RoamObstacle::ControlPlaneOutOfReach { nodes } => {
                let nodes = nodes.iter().map(ToString::to_string);
                wire::RoamFailure::ControlPlaneOutOfReach(nodes.collect())
            }
            RoamObstacle::ControlPlaneStopped => wire::RoamFailure::ControlPlaneStopped,
            RoamObstacle::CannotHold(HoldObstacle::NoReplyModel { session, profile }) => {
                wire::RoamFailure::NoReplyModel(wire::UnusableProfile {
                    session: session.to_string(),
                    profile: profile.to_string(),
                })
            }
            RoamObstacle::CannotHold(HoldObstacle::CopyStopped) => wire::RoamFailure::CopyStopped,
        },
    }
}

fn message(
    message: &Message,
    paths: &HashMap<ContentHash, String>,
) -> Result<wire::Message, Failure> {
    let Message { role, parts } = message;
    Ok(wire::Message {
        role: (*role).into(),
        parts: parts
            .iter()
            .map(|value| part(value, paths))
            .collect::<Result<_, _>>()?,
    })
}

fn part(part: &Part, paths: &HashMap<ContentHash, String>) -> Result<wire::Part, Failure> {
    Ok(match part {
        Part::Text { text } => wire::Part::Text(text.clone()),
        // The service's call IDs matter only to the Provider that replays them.
        Part::ToolCall(ToolCall {
            id,
            provider_id: _,
            name,
            arguments,
        }) => wire::Part::ToolCall(wire::Call {
            id: id.to_string(),
            name: name.clone(),
            arguments: arguments.clone(),
        }),
        Part::ToolResult(ToolResult {
            call,
            provider_id: _,
            content,
            is_error,
        }) => wire::Part::ToolResult(wire::CallResult {
            call_id: call.to_string(),
            content: content.clone(),
            is_error: *is_error,
        }),
        // Adapter fields belong to the plugin that wrote them; the composer sees only their size.
        Part::Extension(Extension { data }) => wire::Part::Extension(data.to_string().len() as u64),
        Part::Image(image) => wire::Part::Image(event::image_ref(image, paths)?),
    })
}

#[cfg(test)]
#[path = "composer_transcript_tests.rs"]
mod tests;
