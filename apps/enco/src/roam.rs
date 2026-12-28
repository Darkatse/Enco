//! `enco roam`: asking a root to go to another node, and what came of it, read from the root's Log.
use crate::{
    client::Client,
    output::show_note,
    paths::Paths,
    protocol::{FullNodeCommand, ServerMessage},
};
use anyhow::{Context, Result, bail};
use enco_core::*;
use serde::Deserialize;
use std::time::Duration;
use tokio::time::Instant;

/// How long the owner waits without a word before the command says what the root waits for.
const PATIENCE: Duration = Duration::from_secs(3);

/// Ask the root `session` to go to `node`, and wait for what comes of it; the answer says that it
/// is there.
///
/// Fails when it did not get there, or something came first, such as a takeover by another node,
/// and says what. It fails at once when the node that holds the root was removed from the Space: no
/// node takes the request then, for as long as the owner leaves it so.
pub(crate) async fn roam(paths: &Paths, session: String, node: NodeName) -> Result<String> {
    let mut client = Client::connect(&paths.socket()).await?;
    let event_id = EventId::new();
    let asked = client
        .request(FullNodeCommand::Roam {
            session,
            node,
            event_id,
        })
        .await?;
    show_note(&asked);
    if asked["holder"]["removed"] == true {
        bail!("no node carries this out");
    }
    let mut request = Request::new(event_id, serde_json::from_value(asked)?);
    let mut say_at = Instant::now() + PATIENCE;
    let mut said = None;
    loop {
        let line = tokio::select! {
            line = client.reader.next_line() => line?,
            () = tokio::time::sleep_until(say_at), if said != Some(request.stage) => {
                say(&request.waiting());
                said = Some(request.stage);
                continue;
            }
        };
        let line = line.context("daemon closed the connection before it was known")?;
        let entry = match serde_json::from_str::<ServerMessage>(&line)? {
            ServerMessage::Entry { entry } => entry,
            ServerMessage::Ok { id, .. } => bail!("unexpected reply to request {id}"),
            ServerMessage::Error { code, message, .. } => bail!("{code}: {message}"),
        };
        let stage = request.stage;
        if let Some(outcome) = request.step(&entry.body) {
            return outcome.map_err(anyhow::Error::msg);
        }
        if request.stage != stage {
            say_at = Instant::now() + PATIENCE;
        }
    }
}

#[expect(
    clippy::print_stderr,
    reason = "what the root waits for is for the owner, kept off standard output"
)]
fn say(waiting: &str) {
    eprintln!("{waiting}");
}

/// What the daemon answers to the request.
#[derive(Deserialize)]
struct Asked {
    /// The root, by name.
    session: SessionName,
    /// The node it was on.
    from: NodeRef,
    /// The node it was asked to go to.
    to: NodeRef,
}

/// How far a request has come.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// It waits in the root's Inbox.
    Sent,
    /// The root took it, and leaves once its tree has paused.
    Taken,
    /// The root is leaving, and what came of it may not be known.
    Leaving,
}

/// A request that a root go to another node, followed through the root's Log.
struct Request {
    event: EventId,
    root: SessionName,
    /// The node the root is on, as far as its Log was read.
    on: NodeRef,
    to: NodeRef,
    stage: Stage,
}

impl Request {
    fn new(event: EventId, Asked { session, from, to }: Asked) -> Self {
        Self {
            event,
            root: session,
            on: from,
            to,
            stage: Stage::Sent,
        }
    }

    /// What the root waits for before the request is carried out.
    fn waiting(&self) -> String {
        let (root, to) = (&self.root, &self.to.name);
        match self.stage {
            Stage::Sent | Stage::Taken => format!(
                "`{root}` leaves once it and its children have finished the step they are in."
            ),
            Stage::Leaving => format!(
                "`{root}` is leaving for `{to}`, and it is not known yet whether it got there."
            ),
        }
    }

    /// Read the next entry of the root's Log: that the root is where it was asked to go, or why it
    /// is not; none while neither is known.
    fn step(&mut self, entry: &EntryBody) -> Option<Result<String, String>> {
        let (root, on, to) = (&self.root, &self.on.name, &self.to.name);
        if entry.ends_log() {
            return Some(Err(format!("`{root}` was archived before it left.")));
        }
        if let EntryBody::HolderChanged { to: now, .. } = entry {
            // A request that still waits goes to wherever the root is by then.
            let outcome = if self.stage == Stage::Sent {
                None
            } else if now.id == self.to.id {
                Some(Ok(format!("`{root}` is on `{to}` now.")))
            } else {
                entry.taken_over_at().map(|now| {
                    Err(format!(
                        "`{root}` did not get to `{to}`: the owner took it over on `{}`.",
                        now.name
                    ))
                })
            };
            self.on = now.clone();
            return outcome;
        }
        if self.stage == Stage::Sent {
            if entry.consumed().is_some_and(|event| event.id == self.event) {
                self.stage = Stage::Taken;
                let there = self.on.id == self.to.id;
                return there.then(|| Ok(format!("`{root}` is already on `{to}`.")));
            }
            return None;
        }
        let still = format!("`{root}` is still on `{on}`");
        match entry {
            EntryBody::RoamStarted { .. } => {
                self.stage = Stage::Leaving;
                None
            }
            EntryBody::RoamFailed { failure, .. } => Some(Err(stayed(root, on, to, failure))),
            EntryBody::EventConsumed { event } => match &event.body {
                EventBody::Halt(_) => Some(Err(format!("{still}: a halt came before it left."))),
                EventBody::Backtrack { .. } => {
                    Some(Err(format!("{still}: a backtrack came before it left.")))
                }
                EventBody::Roam { to: later } if later.id != self.to.id => Some(Err(format!(
                    "`{root}` does not go to `{to}`: a later request sends it to `{}`.",
                    later.name
                ))),
                _ => None,
            },
            _ => None,
        }
    }
}

/// That `root` did not get to the node `to`, and why it is still on the node `on`.
pub(crate) fn stayed(
    root: &SessionName,
    on: &NodeName,
    to: &NodeName,
    failure: &RoamFailure,
) -> String {
    let reason = reason(failure, root, on);
    format!("`{root}` did not get to `{to}`: {reason} `{root}` is still on `{on}`.")
}

/// What kept `root` on the node `on`, as a sentence that goes on after a colon.
fn reason(failure: &RoamFailure, root: &SessionName, on: &NodeName) -> String {
    match failure {
        RoamFailure::NotRecorded => {
            format!("the Space did not record in time that `{root}` was leaving.")
        }
        RoamFailure::CopyIncomplete => format!(
            "it had not received all of `{root}` in time. It goes on receiving it, so you can try again later."
        ),
        RoamFailure::Restarted => format!("Enco restarted on `{on}` before `{root}` left."),
        RoamFailure::Obstacle(obstacle) => match obstacle {
            RoamObstacle::NotMember => "it is no longer in the Space.".into(),
            RoamObstacle::NotConnected => format!("it was not connected with `{on}`."),
            RoamObstacle::NoReplyModel { session, profile } => format!(
                "none of the reply models of profile `{profile}`, which `{session}` is set to use, is available there now."
            ),
            RoamObstacle::CopyStopped => format!(
                "its copy of `{root}` has stopped, and goes on only after Enco restarts there."
            ),
            RoamObstacle::ControlPlaneOutOfReach { nodes } => format!(
                "the control plane was out of its reach: `{on}` was not connected with {}.",
                enco_kernel::name_list(nodes)
            ),
            RoamObstacle::ControlPlaneStopped => format!(
                "the control plane has stopped on `{on}`, and goes on only after Enco restarts there."
            ),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str) -> NodeRef {
        NodeRef {
            id: NodeId::new(),
            name: name.parse().unwrap(),
        }
    }

    fn consumed(id: EventId, session: SessionId, body: EventBody) -> EntryBody {
        EntryBody::EventConsumed {
            event: Event {
                id,
                session,
                source: EventSource::Cli,
                body,
                received_at: Utc::now(),
            },
        }
    }

    /// What came of a request is the first thing after the root took it that settles it; what the
    /// Log held before that is not about it.
    #[test]
    fn the_log_tells_what_came_of_a_request_once_the_root_took_it() {
        let (vps, mac, homelab) = (node("vps"), node("mac"), node("homelab"));
        let main = SessionRef {
            id: SessionId::new(),
            name: "main".parse().unwrap(),
        };
        let event = EventId::new();
        let asked = |to: &NodeRef| consumed(event, main.id, EventBody::Roam { to: to.clone() });
        let later = EventBody::Roam {
            to: homelab.clone(),
        };
        let later = consumed(EventId::new(), main.id, later);
        let halt = |id: EventId| {
            let halt = Halt {
                root: main.clone(),
                by: None,
            };
            consumed(id, main.id, EventBody::Halt(halt))
        };
        let failed = EntryBody::RoamFailed {
            from: vps.clone(),
            to: mac.clone(),
            by: None,
            failure: RoamObstacle::NotConnected.into(),
        };
        let went = |from: &NodeRef, to: &NodeRef, cause| EntryBody::HolderChanged {
            from: from.clone(),
            to: to.clone(),
            cause,
            working_dir: WorkingDir::new(to.id, "/there".into()).unwrap(),
        };
        let changed =
            |from: &NodeRef, to: &NodeRef| went(from, to, ArrivalCause::Roam { by: None });
        let taken_over = |from: &NodeRef, to: &NodeRef| {
            let cause = ArrivalCause::Takeover {
                holder: from.clone(),
                removed: false,
            };
            went(from, to, cause)
        };
        let archived = EventId::halt_at(EventId::archive_halt(main.id), main.id, main.id);
        for (log, said) in [
            (
                vec![asked(&mac), changed(&vps, &mac)],
                Ok("`main` is on `mac` now."),
            ),
            // Another node took it over, before the root took the request and after.
            (
                vec![
                    taken_over(&vps, &homelab),
                    asked(&mac),
                    taken_over(&homelab, &vps),
                ],
                Err("`main` did not get to `mac`: the owner took it over on `vps`."),
            ),
            // An earlier request brought it there first.
            (
                vec![changed(&vps, &mac), asked(&mac)],
                Ok("`main` is already on `mac`."),
            ),
            (
                vec![failed.clone(), halt(EventId::new()), asked(&mac), failed],
                Err(
                    "`main` did not get to `mac`: it was not connected with `vps`. `main` is still on `vps`.",
                ),
            ),
            (
                vec![asked(&mac), halt(EventId::new())],
                Err("`main` is still on `vps`: a halt came before it left."),
            ),
            (
                vec![asked(&mac), later],
                Err("`main` does not go to `mac`: a later request sends it to `homelab`."),
            ),
            (
                vec![halt(archived)],
                Err("`main` was archived before it left."),
            ),
        ] {
            let asked = Asked {
                session: main.name.clone(),
                from: vps.clone(),
                to: mac.clone(),
            };
            let mut request = Request::new(event, asked);
            let mut outcomes = log.iter().map(|entry| request.step(entry));
            let outcome = outcomes.by_ref().last().unwrap();
            assert_eq!(outcome, Some(said.map(Into::into).map_err(Into::into)));
        }
    }
}
