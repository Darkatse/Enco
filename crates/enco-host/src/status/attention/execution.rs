//! The situations of the node's execution: safe mode, a control plane that takes no command here,
//! and what a failure stopped.
use super::member;
use crate::status::{Attention, AttentionKind, FixTarget, OwnerAction, Step, Steps};
use enco_core::{HoldObstacle, NodeName, SessionName};
use enco_kernel::{ActorState, HeldUp, HeldUpCause, Place, SessionStatus, Unavailable};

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
    InputsHeldUp {
        root: &'a SessionName,
        holder: &'a NodeName,
        held_up: &'a HeldUp,
        holder_absent: bool,
    },
    CannotGoOn {
        root: &'a SessionName,
        holder: &'a NodeName,
        obstacle: &'a HoldObstacle,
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
    for SessionStatus {
        session,
        place,
        holder_absence,
    } in &node.sessions
    {
        match place {
            Place::Here(ActorState::Stopped { reason }) => {
                out.push(ExecutionSituation::SessionStopped {
                    name: &session.name,
                    reason,
                });
            }
            // What goes wrong with a tree is every Session's of it, so the root speaks for the
            // tree.
            Place::Elsewhere(elsewhere) if session.parent.is_none() => {
                let (root, holder) = (&session.name, &elsewhere.holder.name);
                if let Some(reason) = &elsewhere.copy.stopped {
                    out.push(ExecutionSituation::CopyStopped {
                        root,
                        holder,
                        reason,
                    });
                }
                let gone = holder_absence
                    .as_ref()
                    .filter(|absence| absence.holder.gone);
                let obstacle = gone.and_then(|absence| absence.obstacle.as_ref());
                match (obstacle, &elsewhere.held_up) {
                    (Some(obstacle), _) => out.push(ExecutionSituation::CannotGoOn {
                        root,
                        holder,
                        obstacle,
                    }),
                    // Nothing answers an input for an archived tree any more.
                    (None, Some(held_up)) if session.archived_at.is_none() => {
                        out.push(ExecutionSituation::InputsHeldUp {
                            root,
                            holder,
                            held_up,
                            holder_absent: holder_absence.is_some(),
                        });
                    }
                    (None, _) => {}
                }
            }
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
            ExecutionSituation::ControlPlaneUnavailable { unavailable } => {
                member::unavailable(unavailable)
            }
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
            ExecutionSituation::InputsHeldUp {
                root,
                holder,
                held_up,
                holder_absent,
            } => Attention {
                next: match held_up.cause {
                    HeldUpCause::NotConnected => {
                        let node = holder.clone();
                        Steps::sequence(vec![Step::AskOwner(OwnerAction::Reconnect { node })])
                    }
                    // It answers, so if it goes on doing nothing in the tree, it says why itself.
                    HeldUpCause::Unheard => Steps::status_of(holder),
                    HeldUpCause::Failed { .. } => {
                        Steps::sequence(vec![Step::AskOwner(OwnerAction::HostFault)])
                    }
                },
                kind: AttentionKind::InputsHeldUp {
                    root,
                    holder,
                    held_up,
                    holder_absent,
                },
            },
            ExecutionSituation::CannotGoOn {
                root,
                holder,
                obstacle,
            } => Attention {
                next: Steps::sequence(vec![Step::AskOwner(match obstacle {
                    HoldObstacle::CopyStopped => OwnerAction::Restart,
                    HoldObstacle::NoReplyModel { .. } => {
                        OwnerAction::TakeOverElsewhere { root: root.clone() }
                    }
                })]),
                kind: AttentionKind::CannotGoOn {
                    root,
                    holder,
                    obstacle,
                },
            },
        };
        out.push(attention);
    }
}
