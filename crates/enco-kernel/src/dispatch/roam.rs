//! `self_roam`: a root's decision to go to another node, which it does once its Round has ended.
use super::*;
use crate::{builtin::RoamArguments, phrase::names};

/// Where a call decided to go, and what it answers.
pub(super) struct Decided {
    pub to: NodeRef,
    pub text: String,
}

/// Decide that the root `session` goes to the node the arguments name, or say why it cannot now.
pub(super) async fn decide(
    deps: &SessionDeps,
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
    let others = deps.other_nodes().await.map_err(unread)?;
    let unknown = || {
        let known = names(others.iter().map(|other| other.name.as_str()));
        let known = match others.len() {
            0 => "It has no other node now.".into(),
            1 => format!("Its other node is {known}."),
            _ => format!("Its other nodes are {known}."),
        };
        failed(format!("Your Space has no node named `{node}`. {known}"))
    };
    let to = others.iter().find(|other| other.name.as_str() == node);
    let to = to.cloned().ok_or_else(unknown)?;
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
        Some(RoamObstacle::NotMember) => return Err(unknown()),
        Some(RoamObstacle::NotConnected) => {
            format!("You cannot get to `{there}` now: `{here}` is not connected with it.")
        }
        Some(RoamObstacle::NoReplyModel {
            session: unable,
            profile,
        }) => {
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
        Some(RoamObstacle::CopyStopped) => format!(
            "You cannot go to `{there}` now: its copy of your history has stopped, and goes on only after Enco restarts there."
        ),
        Some(RoamObstacle::LeaderNotConnected { leader }) => format!(
            "You cannot leave `{here}` now: it is not connected with `{leader}`, which keeps track of where you are."
        ),
        Some(RoamObstacle::ControlPlaneStopped) => format!(
            "You cannot leave `{here}` now: Enco here has stopped keeping track of where you are, and goes on only after a restart."
        ),
    }))
}
