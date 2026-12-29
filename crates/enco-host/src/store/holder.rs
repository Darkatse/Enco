//! A tree going from one node to another, as the stores carry it out.
//!
//! The one that holds it asks whether it can go, brings the other node all there is of it, and has
//! the control plane change its holder. When that one is out of reach, the other gathers what there
//! is of the tree and takes it over. Whichever way it came, the node that holds the tree then reads
//! where it was.
use super::{
    FullNodeStore, StoreError, accept,
    control::{self, absences, members},
    exchange::ASK_AGAIN_PAUSE,
    session_exchange::{HoldQuestion, TreeProfiles},
    sessions, tree_commits,
};
use crate::link::is_connected;
use enco_core::{
    ArrivalCause, CommandId, Epoch, HolderChangeCause, NodeId, RoamFailure, RoamObstacle,
    SessionId, TakeoverBy,
};
use enco_kernel::{
    Arrival, BeforeTakeover, ControlError, HolderChangeOutcome, Missing, MissingNode,
    SessionArchived, Store, SubmitError, Unavailable,
};
use enco_space::{ChangeHolderRejection, CommandBody};
use rusqlite::Connection;
use std::time::Duration;

/// How long a node that is to hold a tree may take to have all there is of it; the tree stands
/// still meanwhile.
const COPY_WAIT: Duration = Duration::from_secs(30);

/// How long a node that is to hold a tree has to say whether it can.
///
/// It reads its own registry and store, so a node that takes this long does not answer.
const HOLD_ANSWER_WAIT: Duration = Duration::from_secs(5);

/// How the tree of `session` came to the node that holds it since the Session's Log was last
/// written.
///
/// None when it was written last in the hold the tree is in now, or the Session was created in it.
pub(super) fn arrival(
    connection: &Connection,
    session: SessionId,
) -> Result<Option<Arrival>, StoreError> {
    let row = sessions::recorded(connection, session)?;
    let written = super::log::log_before(connection, session, None, 1)?;
    let written_in = written.last().map_or(row.created_in, |last| last.pos.epoch);
    let record = control::root(connection, row.root)?;
    let record = record.ok_or(StoreError::UnknownSession(row.root))?;
    let Some(change) = record.arrival(written_in) else {
        return Ok(None);
    };
    let holder_in = |hold: Epoch| {
        record.holder_in(hold).ok_or_else(|| {
            StoreError::backend(format!("the tree of session {session} never had {hold:?}"))
        })
    };
    let cause = match &change.cause {
        HolderChangeCause::Roam { by } => ArrivalCause::Roam { by: by.clone() },
        HolderChangeCause::Takeover { by } => {
            // The holder before is out of reach, whichever node the Log was last written at.
            let before = holder_in(Epoch(change.binding.epoch.0 - 1))?;
            ArrivalCause::Takeover {
                holder: members::node_ref(connection, before)?,
                removed: members::holder(connection, before)?.removed,
                absent_since: match by {
                    TakeoverBy::Owner => None,
                    TakeoverBy::Absence { absence } => Some(absences::since(connection, *absence)?),
                },
            }
        }
    };
    Ok(Some(Arrival {
        from: members::node_ref(connection, holder_in(written_in)?)?,
        cause,
    }))
}

/// How the tree of `root` stands for being taken over by this node, whose copy first takes what
/// more of it the connected members have.
///
/// It takes nothing when this node holds the tree, or the tree can come by itself. Either may come
/// to be so while it takes some, and that is the answer then.
pub(super) async fn prepare_takeover(
    store: &FullNodeStore,
    root: SessionId,
) -> Result<BeforeTakeover, StoreError> {
    let before = before_takeover(store, root).await?;
    let BeforeTakeover::Ready { held, .. } = before else {
        return Ok(before);
    };
    store.copies.gather_tree(root).await?;
    Ok(match before_takeover(store, root).await? {
        // Another hold may have begun meanwhile, and that one was not to be ended.
        BeforeTakeover::Ready {
            node,
            holder,
            until,
            ..
        } => BeforeTakeover::Ready {
            held,
            node,
            holder,
            until,
        },
        here_or_comes => here_or_comes,
    })
}

/// How the tree of `root` stands now for being taken over by this node.
///
/// A tree can come by itself from a node that is connected with this one, unless that node is
/// absent: the control plane does not confirm it, so it goes nowhere.
async fn before_takeover(
    store: &FullNodeStore,
    root: SessionId,
) -> Result<BeforeTakeover, StoreError> {
    let (node, links) = (store.member().node, store.space.links());
    let read = move |connection: &_| {
        let binding = sessions::recorded(connection, root)?.binding;
        if binding.node == node {
            return Ok(BeforeTakeover::Here);
        }
        let holder = members::holder(connection, binding.node)?;
        let is_absent = absences::of(connection, binding.node)?.is_some();
        if is_connected(&links, binding.node) && !is_absent {
            return Ok(BeforeTakeover::Connected(holder.name));
        }
        Ok(BeforeTakeover::Ready {
            held: binding.epoch,
            node: binding.node,
            holder,
            until: tree_commits::last_at(connection, root)?,
        })
    };
    store.database.read(read).await
}

/// Have the control plane, by `command`, give the tree of `root` to this node, as `by` allows.
///
/// It does not once the hold `held` has ended or the node that holds the tree is back.
pub(super) async fn take_over(
    store: &FullNodeStore,
    command: CommandId,
    root: SessionId,
    held: Epoch,
    by: TakeoverBy,
) -> Result<Result<(), SessionArchived>, SubmitError> {
    let body = CommandBody::ChangeHolder {
        root,
        held,
        to: store.member().node,
        cause: HolderChangeCause::Takeover { by },
    };
    let decided = move |connection: &Connection, command| {
        Ok(
            match control::change_holder_decision(connection, command)? {
                // That hold has ended, by this command or by one before it, or its node is back. Of
                // a command sent again, this was of the hold that it named the first time.
                Some(
                    Ok(())
                    | Err(ChangeHolderRejection::AnotherHold | ChangeHolderRejection::HolderBack),
                ) => Ok(()),
                Some(Err(ChangeHolderRejection::Archived)) => {
                    let root = sessions::recorded(connection, root)?;
                    Err(SessionArchived::here(root.reference()))
                }
                other @ (None
                | Some(Err(
                    ChangeHolderRejection::UnknownRoot
                    | ChangeHolderRejection::NotFullNode
                    | ChangeHolderRejection::HoldsAlready,
                ))) => {
                    return Err(StoreError::backend(format!(
                        "a tree that another node held was not given to this one: {other:?}"
                    )));
                }
            },
        )
    };
    store.space.decide_as(command, body, decided).await
}

/// Have `to` ready to hold the paused tree of `root`; why it is not.
///
/// Its copy gets some time to be complete, and then it says whether it can hold the tree. The node
/// that has all there is of the tree says which profiles that takes: `to` itself once its copy is
/// complete, and this one as long as it is not, for a copy that is behind may name profiles the
/// tree no longer uses.
pub(super) async fn prepare_holder(
    store: &FullNodeStore,
    root: SessionId,
    to: NodeId,
) -> Result<Option<RoamFailure>, StoreError> {
    let completed = tokio::time::timeout(COPY_WAIT, complete_copy(store, root, to)).await;
    let (profiles, incomplete) = match completed {
        Ok(completed) => {
            completed?;
            (TreeProfiles::LookUp, None)
        }
        Err(_) => (
            TreeProfiles::Told(store.profiles_in_tree(root).await?),
            Some(RoamFailure::CopyIncomplete),
        ),
    };
    let obstacle = obstacle(store, root, to, profiles).await?;
    Ok(obstacle.map(Into::into).or(incomplete))
}

/// Wait until `to` has every commit to the tree of `root`, and every input that waits here for it.
///
/// It asks for them as any node that keeps a copy does.
async fn complete_copy(
    store: &FullNodeStore,
    root: SessionId,
    to: NodeId,
) -> Result<(), StoreError> {
    let here = move |connection: &_| {
        let waiting = accept::waiting_inputs(connection, root, None, Some(to))?;
        let input = waiting.last().map(|(number, _)| *number);
        Ok((tree_commits::last(connection, root)?, input))
    };
    let (end, input) = store.database.read(here).await?;
    let telling = &store.sessions.telling;
    telling.until_tree_copied(to, root, end, input).await;
    Ok(())
}

/// What stands in the way now of the tree of `root`, which uses `profiles`, going to `to`; none
/// when it can go.
pub(super) async fn obstacle(
    store: &FullNodeStore,
    root: SessionId,
    to: NodeId,
    profiles: TreeProfiles,
) -> Result<Option<RoamObstacle>, StoreError> {
    let links = store.space.links();
    if let Some(unavailable) = store.space.unavailable_with(&links) {
        return Ok(Some(obstacle_of(&unavailable)));
    }
    if !store.space.exchange.is_full_node(to) {
        return Ok(Some(RoamObstacle::NotMember));
    }
    if !is_connected(&links, to) {
        return Ok(Some(RoamObstacle::NotConnected));
    }
    // The node itself may not know so yet.
    if store.space.applied_nodes().absent.contains_key(&to) {
        return Ok(Some(RoamObstacle::OutOfContact));
    }
    let question = HoldQuestion { root, profiles };
    let asked = store.sessions.ask_if_it_can_hold(to, &question);
    Ok(match tokio::time::timeout(HOLD_ANSWER_WAIT, asked).await {
        Ok(Ok(obstacle)) => obstacle.map(RoamObstacle::CannotHold),
        // One that gives no answer is as good as not connected.
        Ok(Err(_)) | Err(_) => Some(RoamObstacle::NotConnected),
    })
}

/// Have the control plane give the tree of `root` to `to`, as `command`, unless the hold `held`
/// has ended; what became of the tree, once that is certain.
pub(super) async fn change_holder(
    store: &FullNodeStore,
    command: CommandId,
    root: SessionId,
    held: Epoch,
    to: NodeId,
    cause: HolderChangeCause,
) -> Result<HolderChangeOutcome, StoreError> {
    let body = CommandBody::ChangeHolder {
        root,
        held,
        to,
        cause,
    };
    let space = &store.space;
    let decided = space.decide_as(command, body, control::change_holder_decision);
    match decided.await {
        Ok(decision) => outcome(decision),
        Err(SubmitError::Store(error)) => Err(error),
        Err(SubmitError::Control(error)) => match certainly_undecided(error) {
            Some(failure) => Ok(HolderChangeOutcome::Unchanged(failure)),
            None => withdraw(store, command).await,
        },
    }
}

/// Withdraw `command`, a change of a tree's holder that may have been handed over; what became
/// of the tree, once that is certain.
///
/// While the control plane is out of reach it is asked again after each pause.
pub(super) async fn withdraw(
    store: &FullNodeStore,
    command: CommandId,
) -> Result<HolderChangeOutcome, StoreError> {
    loop {
        let body = CommandBody::Withdraw;
        let space = &store.space;
        let decided = space.decide_as(command, body, control::change_holder_decision);
        match decided.await {
            Ok(decision) => return outcome(decision),
            Err(SubmitError::Store(error)) => return Err(error),
            Err(SubmitError::Control(error)) => {
                tracing::debug!(%error, "what became of a tree is not known yet");
                tokio::time::sleep(ASK_AGAIN_PAUSE).await;
            }
        }
    }
}

/// What `decision` on a change of holder made of the tree; none is one withdrawn first.
fn outcome(
    decision: Option<Result<(), ChangeHolderRejection>>,
) -> Result<HolderChangeOutcome, StoreError> {
    let failure = match decision {
        // Another node may have taken the tree over in the meantime.
        Some(Ok(()) | Err(ChangeHolderRejection::AnotherHold)) => {
            return Ok(HolderChangeOutcome::HoldEnded);
        }
        Some(Err(ChangeHolderRejection::Archived)) => {
            return Ok(HolderChangeOutcome::RootArchived);
        }
        // Only a full node is asked to hold a tree, so it was removed since.
        Some(Err(ChangeHolderRejection::NotFullNode)) => RoamObstacle::NotMember.into(),
        Some(Err(
            rejected @ (ChangeHolderRejection::UnknownRoot
            | ChangeHolderRejection::HoldsAlready
            | ChangeHolderRejection::HolderBack),
        )) => {
            return Err(StoreError::backend(format!(
                "the tree this node holds was not given to another: {rejected:?}"
            )));
        }
        // It was withdrawn because no decision on it came in time.
        None => RoamFailure::NotRecorded,
    };
    Ok(HolderChangeOutcome::Unchanged(failure))
}

/// What kept the control plane from a command that it certainly did not take; none when it may
/// have.
fn certainly_undecided(error: ControlError) -> Option<RoamFailure> {
    let has_stopped = |missing: &MissingNode| matches!(missing.why, Missing::Stopped { .. });
    Some(match error {
        // A node that answered that it has stopped is connected, so it is not out of reach.
        ControlError::Unavailable(Unavailable::OutOfReach { missing })
            if missing.iter().any(has_stopped) =>
        {
            RoamFailure::NotRecorded
        }
        ControlError::Unavailable(unavailable) => obstacle_of(&unavailable).into(),
        ControlError::TookNothing { .. } | ControlError::Unclaimed { .. } => {
            RoamFailure::NotRecorded
        }
        ControlError::DecisionUnknown { .. } => return None,
    })
}

/// Why no tree leaves a node whose commands the control plane does not take.
fn obstacle_of(unavailable: &Unavailable) -> RoamObstacle {
    match unavailable {
        Unavailable::Stopped { .. } => RoamObstacle::ControlPlaneStopped,
        Unavailable::OutOfReach { missing } => RoamObstacle::ControlPlaneOutOfReach {
            nodes: missing.iter().map(|missing| missing.node.clone()).collect(),
        },
    }
}
