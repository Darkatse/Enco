//! The situations of the node's execution: safe mode, a control plane that takes no command here,
//! and what a failure stopped.
use crate::status::{
    Attention, AttentionKind, FixTarget, OwnerAction, Step, Steps, control_plane_action,
};
use enco_core::SessionName;
use enco_kernel::{Located, Unavailable};

/// A situation in the kernel's execution facts or in how this node's link stands.
///
/// Both the status and a private channel's `/status` read these, so neither drifts or needs a
/// catch-all branch.
pub(in crate::status) enum ExecutionSituation<'a> {
    SafeMode,
    ControlPlaneUnavailable {
        applied: u64,
        unavailable: Unavailable,
    },
    SchedulerStopped {
        reason: &'a str,
    },
    SessionStopped {
        name: &'a SessionName,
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
            applied: node.control_plane.applied,
            unavailable: unavailable.clone(),
        });
    }
    if let Some(reason) = &node.scheduler_stopped {
        out.push(ExecutionSituation::SchedulerStopped { reason });
    }
    for session in &node.sessions {
        if let Located::Here(here) = session
            && let Some(reason) = &here.stopped
        {
            out.push(ExecutionSituation::SessionStopped {
                name: &here.session.name,
                reason,
            });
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
            ExecutionSituation::ControlPlaneUnavailable {
                applied,
                unavailable,
            } => Attention {
                next: Steps::sequence(vec![Step::AskOwner(control_plane_action(&unavailable))]),
                kind: AttentionKind::ControlPlaneUnavailable {
                    applied,
                    unavailable,
                },
            },
            ExecutionSituation::SchedulerStopped { reason } => Attention {
                kind: AttentionKind::SchedulerStopped { reason },
                next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]),
            },
            ExecutionSituation::SessionStopped { name, reason } => Attention {
                kind: AttentionKind::SessionStopped { name, reason },
                next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]),
            },
        };
        out.push(attention);
    }
}
