//! `self_roam`: a root's decision to go to another node, which it does once its Round has ended.
use super::*;
use crate::{builtin::RoamArguments, nodes::OtherNodes, phrase::name_list};

/// Where a call decided to go, and what it answers.
pub(super) struct Decided {
    pub to: NodeRef,
    pub text: String,
}

/// Decide that the root `session` goes to the one of `others` that the arguments name, or say why
/// it cannot now.
pub(super) async fn decide(
    deps: &SessionDeps,
    others: &OtherNodes,
    session: &SessionRef,
    args: serde_json::Map<String, serde_json::Value>,
) -> Result<Decided, Failure> {
    let RoamArguments { node } = parse_arguments(args)?;
    let failed = |message: String| Failure {
        code: code::TOOL_FAILED.into(),
        message,
        retryable: false,
    };
    let unread = |error: StoreError| failed(error.to_string());
    let here = deps.store.node().name;
    if node == here.as_str() {
        return Err(failed(format!("You are already on `{here}`.")));
    }
    let to = others.named(&node).map_err(failed)?.clone();
    let obstacle = deps.store.roam_obstacle(session.id, to.id).await;
    let there = &to.name;
    Err(failed(match obstacle.map_err(unread)? {
        None => {
            let children = deps
                .descendants_running(session.id)
                .then_some(" and your child Sessions have finished the step they are in");
            let children = children.unwrap_or_default();
            let text = format!("You leave for `{there}` once this turn ends{children}.");
            return Ok(Decided { to, text });
        }
        Some(RoamObstacle::NotMember) => {
            format!("You cannot go to `{there}`: it is no longer in your Space.")
        }
        Some(RoamObstacle::NotConnected) => {
            format!("You cannot get to `{there}` now: `{here}` is not connected with it.")
        }
        Some(RoamObstacle::OutOfContact) => format!(
            "You cannot go to `{there}` now: it is itself out of contact with the rest of your Space."
        ),
        Some(RoamObstacle::CannotHold(HoldObstacle::NoReplyModel {
            session: unable,
            profile,
        })) => {
            let who = match unable.strip_prefix(session.name.as_str()) {
                Some(below) if !below.is_empty() => {
                    format!("Your child Session `{}`", below.trim_start_matches('/'))
                }
                _ => "You".into(),
            };
            format!(
                "{who} could not work on `{there}`: none of the reply models of profile `{profile}` is available there."
            )
        }
        Some(RoamObstacle::CannotHold(HoldObstacle::CopyStopped)) => format!(
            "You cannot go to `{there}` now: its copy of your history has stopped, and goes on only after Enco restarts there."
        ),
        Some(RoamObstacle::ControlPlaneOutOfReach { nodes }) => format!(
            "You cannot leave `{here}` now: it is not connected with {}, which {} keep track of where you are.",
            name_list(&nodes),
            if nodes.len() == 1 { "helps" } else { "help" },
        ),
        Some(RoamObstacle::ControlPlaneStopped) => format!(
            "You cannot leave `{here}` now: Enco here has stopped keeping track of where you are, and goes on only after a restart."
        ),
    }))
}
