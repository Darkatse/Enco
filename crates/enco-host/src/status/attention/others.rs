//! The situations in what the other nodes of the Space said of themselves.
//!
//! What a node says is its own words, which decide no step here: its own status lists what to do
//! there. Only a node whose control plane has stopped needs the owner, who restarts it.
use crate::status::{Asked, Attention, AttentionKind, Node, OwnerAction, Said, Step, Steps};

/// The situations in the reports `node` holds, in the order the control plane lists the nodes.
pub(super) fn said<'a>(node: &'a Node, out: &mut Vec<Attention<'a>>) {
    for member in &node.execution.control_plane.members {
        let Some(Asked::Reported(report)) = node.others.report(member.node) else {
            continue;
        };
        let name = &member.name;
        let mut says = |says, next| {
            out.push(Attention {
                kind: AttentionKind::OtherNode { node: name, says },
                next,
            });
        };
        if let Some(reason) = &report.control_plane_stopped {
            says(
                Said::ControlPlaneStopped { reason },
                Steps::sequence(vec![Step::AskOwner(OwnerAction::RestartNode {
                    node: name.clone(),
                })]),
            );
        }
        if let Some(stays) = &report.behind {
            let behind = Said::Behind {
                registration: report.followed,
                latest: stays.latest,
                reason: &stays.reason,
            };
            says(behind, Steps::status_of(name));
        }
        if !report.not_as_registered.is_empty() {
            let lines = &report.not_as_registered;
            says(Said::NotAsRegistered { lines }, Steps::status_of(name));
        }
    }
}
