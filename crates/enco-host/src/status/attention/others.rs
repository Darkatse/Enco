//! The situations in what the other nodes of the Space said of themselves.
//!
//! The Agent acts on this node alone, and what a node says is its own words, which decide no
//! step here. A registration reaches every node, and each moves to it by itself: a fault in
//! `config.toml` or a plugin directory is repaired from here. Anything else is the owner's to
//! do on that node, whose own status says what.
use crate::status::{
    Asked, Attention, AttentionKind, CallStep, FixTarget, Node, OwnerAction, Said, Step, Steps,
};
use enco_core::NodeName;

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
            says(behind, from_here(name));
        }
        if !report.not_as_registered.is_empty() {
            let lines = &report.not_as_registered;
            says(Said::NotAsRegistered { lines }, from_here(name));
        }
    }
}

/// What the Agent does on this node about what `node` says of what it runs.
///
/// It fixes and registers what that node's status names in `config.toml` or a plugin
/// directory, or has the owner look there.
fn from_here(node: &NodeName) -> Steps {
    Steps {
        first: vec![
            Step::Fix(FixTarget::ReportedBy { node: node.clone() }),
            CallStep::Register.into(),
        ],
        alternative: Some(vec![Step::AskOwner(OwnerAction::NodeStatus {
            node: node.clone(),
        })]),
    }
}
