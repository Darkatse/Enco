use super::*;
use crate::{
    CallId, Epoch, Event, EventId, EventSource, Halt, RoundId, RunId, Seq, SessionId, Settlement,
    StoredOutcome, Utc, WorkingDir,
};

fn node(name: &str) -> NodeRef {
    NodeRef {
        id: NodeId::new(),
        name: name.parse().unwrap(),
    }
}

fn root() -> SessionRef {
    SessionRef {
        id: SessionId::new(),
        name: "main".parse().unwrap(),
    }
}

fn log(bodies: &[EntryBody]) -> Vec<Entry> {
    let mut seq = 0;
    let entries = bodies.iter().map(|body| {
        seq += 1;
        Entry {
            pos: LogPos {
                epoch: Epoch(1),
                seq: Seq(seq),
            },
            at: Utc::now(),
            body: body.clone(),
        }
    });
    entries.collect()
}

fn consumed(session: &SessionRef, body: EventBody) -> EntryBody {
    EntryBody::EventConsumed {
        event: Event {
            id: EventId::new(),
            session: session.id,
            source: EventSource::Cli,
            body,
            received_at: Utc::now(),
        },
    }
}

/// The settlement of a call that decided to go to `to`.
fn decided(to: &NodeRef) -> EntryBody {
    EntryBody::ToolCallSettled {
        call: CallId::new(),
        result: StoredOutcome {
            outcome: Settlement::Ok,
            content: String::new(),
            full: None,
            images: Vec::new(),
            outgoing: None,
            background: None,
        },
        action: Some(CallAction::Roam { to: to.clone() }),
    }
}

/// Where the root of `bodies` is to go, who asked, and whether the change may be handed over.
fn unsettled(
    root: &SessionRef,
    here: &NodeRef,
    bodies: &[EntryBody],
) -> Option<(NodeRef, Option<SessionRef>, bool)> {
    let entries = log(bodies);
    let roam = unsettled_roam(&entries, root, here.id)?;
    Some((roam.to, roam.by, roam.command.is_some()))
}

/// A roam is unsettled from its request until the root got there or did not, or a halt or a
/// backtrack supersedes the request; the latest request counts.
#[test]
fn a_roam_is_unsettled_until_its_end_or_what_supersedes_it() {
    let (root, here, mac, homelab) = (root(), node("vps"), node("mac"), node("homelab"));
    let owner = |to: &NodeRef| consumed(&root, EventBody::Roam { to: to.clone() });
    let started = |to: &NodeRef| EntryBody::RoamStarted {
        to: to.clone(),
        by: None,
        command: CommandId::new(),
    };
    let halted = || {
        let halt = Halt {
            root: root.clone(),
            by: None,
        };
        consumed(&root, EventBody::Halt(halt))
    };
    let profile = || {
        let profile = "default".parse().unwrap();
        consumed(&root, EventBody::SetProfile { profile })
    };
    let failed = |to: &NodeRef| EntryBody::RoamFailed {
        from: here.clone(),
        to: to.clone(),
        by: None,
        failure: RoamFailure::CopyIncomplete,
    };
    let changed = |to: &NodeRef| EntryBody::HolderChanged {
        from: here.clone(),
        to: to.clone(),
        cause: ArrivalCause::Roam { by: None },
        working_dir: WorkingDir::new(to.id, "/work".into()).unwrap(),
    };
    let to_mac =
        |by: Option<&SessionRef>, handed_over| Some((mac.clone(), by.cloned(), handed_over));
    for (bodies, expected) in [
        (vec![], None),
        (vec![decided(&mac)], to_mac(Some(&root), false)),
        (vec![owner(&mac)], to_mac(None, false)),
        (vec![decided(&mac), profile()], to_mac(Some(&root), false)),
        (vec![decided(&homelab), owner(&mac)], to_mac(None, false)),
        (vec![decided(&mac), owner(&here)], None),
        (vec![owner(&mac), halted()], None),
        (vec![owner(&mac), started(&mac)], to_mac(None, true)),
        (vec![owner(&mac), started(&mac), halted()], None),
        (vec![owner(&mac), started(&mac), failed(&mac)], None),
        (vec![owner(&mac), started(&mac), changed(&mac)], None),
    ] {
        assert_eq!(unsettled(&root, &here, &bodies), expected, "{bodies:?}");
    }
    let round = EntryBody::RoundStarted {
        run: RunId::new(),
        round: RoundId::new(),
        safe_mode: false,
        working_dir: WorkingDir::new(here.id, "/work".into()).unwrap(),
    };
    let entries = log(&[round, decided(&mac), profile()]);
    assert_eq!(unsettled_roam_reach(&entries), Some(entries[1].pos));
}

/// What kept a tree is recorded as one kind of failure, whether it stood in the way beforehand or
/// came up later.
#[test]
fn a_failure_reads_back_as_it_was_recorded() {
    let no_reply_model = HoldObstacle::NoReplyModel {
        session: "main/research".parse().unwrap(),
        profile: "default".parse().unwrap(),
    };
    for (failure, kind) in [
        (RoamFailure::CopyIncomplete, "copy_incomplete"),
        (RoamFailure::NotRecorded, "not_recorded"),
        (RoamObstacle::from(no_reply_model).into(), "no_reply_model"),
        (
            RoamObstacle::ControlPlaneOutOfReach {
                nodes: vec!["vps".parse().unwrap(), "homelab".parse().unwrap()],
            }
            .into(),
            "control_plane_out_of_reach",
        ),
    ] {
        let recorded = serde_json::to_value(&failure).unwrap();
        assert_eq!(recorded["kind"], kind);
        assert_eq!(
            serde_json::from_value::<RoamFailure>(recorded).unwrap(),
            failure
        );
    }
}
