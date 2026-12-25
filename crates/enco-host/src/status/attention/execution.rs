//! The situations of the node's execution: safe mode, a control plane that takes no command here,
//! and what a failure stopped.
use crate::status::{
    Attention, AttentionKind, FixTarget, OwnerAction, Step, Steps, control_plane_action,
};
use enco_core::{NodeName, SessionName};
use enco_kernel::{ActorState, Elsewhere, Place, SessionStatus, TreeCopy, Unavailable};

/// A situation in the kernel's execution facts or in how this node's link stands.
///
/// Both the status and a private channel's `/status` read these, so neither drifts or needs a
/// catch-all branch.
pub(in crate::status) enum ExecutionSituation<'a> {
    SafeMode,
    ControlPlaneUnavailable {
        unavailable: Unavailable,
    },
    SchedulerStopped {
        reason: &'a str,
    },
    SessionStopped {
        name: &'a SessionName,
        reason: &'a str,
    },
    CopyStopped {
        root: &'a SessionName,
        holder: &'a NodeName,
        reason: &'a str,
    },
}

/// The situations in `node` and its control-plane availability that need attention now.
pub(in crate::status) fn execution_situations<'a>(
    node: &'a enco_kernel::Status,
    unavailable: Option<&Unavailable>,
) -> Vec<ExecutionSituation<'a>> {
    let mut out = Vec::new();
    if node.safe_mode {
        out.push(ExecutionSituation::SafeMode);
    }
    if let Some(unavailable) = unavailable {
        out.push(ExecutionSituation::ControlPlaneUnavailable {
            unavailable: unavailable.clone(),
        });
    }
    if let Some(reason) = &node.scheduler_stopped {
        out.push(ExecutionSituation::SchedulerStopped { reason });
    }
    for SessionStatus { session, place } in &node.sessions {
        match place {
            Place::Here(ActorState {
                stopped: Some(reason),
                ..
            }) => out.push(ExecutionSituation::SessionStopped {
                name: &session.name,
                reason,
            }),
            // Every Session of a tree shares its copy, so the root speaks for the tree.
            Place::Elsewhere(Elsewhere {
                holder,
                copy:
                    TreeCopy {
                        stopped: Some(reason),
                        ..
                    },
            }) if session.parent.is_none() => out.push(ExecutionSituation::CopyStopped {
                root: &session.name,
                holder: &holder.name,
                reason,
            }),
            Place::Here(_) | Place::Elsewhere(_) => {}
        }
    }
    out
}

/// Those situations with the next steps for each.
pub(super) fn attention<'a>(
    node: &'a enco_kernel::Status,
    unavailable: Option<&Unavailable>,
    out: &mut Vec<Attention<'a>>,
) {
    for situation in execution_situations(node, unavailable) {
        let attention = match situation {
            ExecutionSituation::SafeMode => Attention {
                kind: AttentionKind::SafeMode,
                next: Steps::sequence(vec![
                    Step::Fix(FixTarget::RecoveryTools),
                    Step::AskOwner(OwnerAction::DisableSafeMode),
                ]),
            },
            ExecutionSituation::ControlPlaneUnavailable { unavailable } => Attention {
                next: Steps::sequence(vec![Step::AskOwner(control_plane_action(&unavailable))]),
                kind: AttentionKind::ControlPlaneUnavailable { unavailable },
            },
            ExecutionSituation::SchedulerStopped { reason } => Attention {
                kind: AttentionKind::SchedulerStopped { reason },
                next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]),
            },
            ExecutionSituation::SessionStopped { name, reason } => Attention {
                kind: AttentionKind::SessionStopped { name, reason },
                next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]),
            },
            ExecutionSituation::CopyStopped {
                root,
                holder,
                reason,
            } => Attention {
                kind: AttentionKind::CopyStopped {
                    root,
                    holder,
                    reason,
                },
                next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]),
            },
        };
        out.push(attention);
    }
}
