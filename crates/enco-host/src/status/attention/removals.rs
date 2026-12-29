//! The situations that removing a node leaves in the Space: values the node can still use, and
//! entries of the configuration that name it.
//!
//! They are the Space's rather than one node's: they are read from the control plane and the
//! registered configuration, whatever this node runs. So every member that has applied as far, and
//! can interpret that configuration, lists the same ones, and none is said to another node.
use crate::status::{
    Attention, AttentionKind, CallStep, FixTarget, OwnerAction, Status, Step, Steps,
};
use enco_core::Scope;

/// What the removed nodes left, as `status` holds the control plane and the registered
/// configuration.
pub(super) fn left<'a>(status: &'a Status, out: &mut Vec<Attention<'a>>) {
    let space = &status.node.member.space;
    let removed = space.control_plane.removed.iter();
    for removed in removed.filter(|removed| !removed.knows.is_empty()) {
        let mut members = space.members.iter();
        out.push(Attention {
            kind: AttentionKind::SecretsKnownToRemovedNode {
                removed,
                name_taken: members.any(|member| member.name == removed.name),
            },
            next: Steps::sequence(vec![Step::AskOwner(OwnerAction::ReplaceSecrets {
                names: removed.knows.clone(),
            })]),
        });
    }
    for entry in &status.development.configuration.registry.misnamed_nodes {
        out.push(Attention {
            kind: AttentionKind::MisnamedNodes { entry },
            next: Steps::sequence(vec![
                Step::Fix(FixTarget::Table {
                    scope: Scope::Space,
                    name: entry.table.clone(),
                }),
                CallStep::Register.into(),
            ]),
        });
    }
}
