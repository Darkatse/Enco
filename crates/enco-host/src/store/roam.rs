//! A tree going from one node to another, as the stores carry it out.
//!
//! The one that holds it asks whether it can go, brings the other node all there is of it, and has
//! the control plane change its holder. The other then reads where it came from.
use super::{
    SqliteStore, StoreError, control,
    exchange::{ASK_AGAIN_PAUSE, HoldQuestion, TreeProfiles},
    sessions, tree_commits,
};
use crate::link::LinkState;
use enco_core::{
    CommandId, Epoch, HolderChangeCause, NodeId, RoamFailure, RoamObstacle, SessionId,
};
use enco_kernel::{Arrival, ControlError, HolderChangeOutcome, SubmitError, Unavailable};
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
    if written_in == row.binding.epoch {
        return Ok(None);
    }
    let record = control::root(connection, row.root)?;
    let came = record.and_then(|record| {
        let from = record.holder_in(written_in)?;
        Some((from, record.holder_changes.last()?.cause.clone()))
    });
    let (from, cause) = came.ok_or_else(|| {
        StoreError::backend(format!(
            "session {session} was written in hold {written_in:?} of its tree, which it never had"
        ))
    })?;
    Ok(Some(Arrival {
        from: control::node_ref(connection, from)?,
        cause,
    }))
}

/// Have `to` ready to hold the paused tree of `root`; why it is not.
///
/// Its copy gets some time to be complete, and then it says whether it can hold the tree. The node
/// that has all there is of the tree says which profiles that takes: `to` itself once its copy is
/// complete, and this one as long as it is not, for a copy that is behind may name profiles the
/// tree no longer uses.
pub(super) async fn prepare_holder(
    store: &SqliteStore,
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
async fn complete_copy(store: &SqliteStore, root: SessionId, to: NodeId) -> Result<(), StoreError> {
    let last = move |connection: &_| tree_commits::last(connection, root);
    if let Some(end) = store.database.read(last).await? {
        store.exchange.until_copied(to, root, end).await;
    }
    store.forwarding.bring_inputs(to, root).await
}

/// What stands in the way now of the tree of `root`, which uses `profiles`, going to `to`; none
/// when it can go.
pub(super) async fn obstacle(
    store: &SqliteStore,
    root: SessionId,
    to: NodeId,
    profiles: TreeProfiles,
) -> Result<Option<RoamObstacle>, StoreError> {
    let links = store.links();
    if let Some(unavailable) = store.unavailable_with(&links)? {
        return Ok(Some(obstacle_of(unavailable)));
    }
    if store.exchange.member_name(to).is_none() {
        return Ok(Some(RoamObstacle::NotMember));
    }
    if links.get(&to) != Some(&LinkState::Connected) {
        return Ok(Some(RoamObstacle::NotConnected));
    }
    let question = HoldQuestion { root, profiles };
    let asked = store.exchange.ask_if_it_can_hold(to, &question);
    Ok(match tokio::time::timeout(HOLD_ANSWER_WAIT, asked).await {
        Ok(Ok(obstacle)) => obstacle,
        // One that gives no answer is as good as not connected.
        Ok(Err(_)) | Err(_) => Some(RoamObstacle::NotConnected),
    })
}

/// Have the control plane give the tree of `root` to `to`, as `command`, unless the hold `held`
/// has ended; what became of the tree, once that is certain.
pub(super) async fn change_holder(
    store: &SqliteStore,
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
    let decided = store.decide_as(command, body, control::change_holder_decision);
    match decided.await {
        Ok(decision) => outcome(store, decision),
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
    store: &SqliteStore,
    command: CommandId,
) -> Result<HolderChangeOutcome, StoreError> {
    loop {
        let body = CommandBody::Withdraw;
        let decided = store.decide_as(command, body, control::change_holder_decision);
        match decided.await {
            Ok(decision) => return outcome(store, decision),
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
    store: &SqliteStore,
    decision: Option<Result<(), ChangeHolderRejection>>,
) -> Result<HolderChangeOutcome, StoreError> {
    let failure = match decision {
        Some(Ok(())) => return Ok(HolderChangeOutcome::Changed),
        Some(Err(ChangeHolderRejection::Archived)) => {
            return Ok(HolderChangeOutcome::RootArchived);
        }
        Some(Err(ChangeHolderRejection::NotMember)) => RoamObstacle::NotMember.into(),
        Some(Err(
            rejected @ (ChangeHolderRejection::UnknownRoot
            | ChangeHolderRejection::AnotherHold
            | ChangeHolderRejection::HoldsAlready),
        )) => {
            return Err(StoreError::backend(format!(
                "the tree this node holds was not given to another: {rejected:?}"
            )));
        }
        // It was withdrawn because no decision came from the node that leads.
        None => match store.leader()? {
            Some(leader) => RoamObstacle::LeaderNotConnected { leader }.into(),
            None => RoamFailure::NotRecorded {
                leader: store.member.name.clone(),
            },
        },
    };
    Ok(HolderChangeOutcome::Unchanged(failure))
}

/// What kept the control plane from a command that it certainly did not take; none when it may
/// have.
fn certainly_undecided(error: ControlError) -> Option<RoamFailure> {
    Some(match error {
        ControlError::Unavailable(unavailable) => obstacle_of(unavailable).into(),
        ControlError::LeaderTookNothing { leader, .. } => RoamFailure::NotRecorded { leader },
        ControlError::DecisionUnknown { .. } => return None,
    })
}

/// Why no tree leaves a node whose commands the control plane does not take.
fn obstacle_of(unavailable: Unavailable) -> RoamObstacle {
    match unavailable {
        Unavailable::Stopped { .. } => RoamObstacle::ControlPlaneStopped,
        Unavailable::Unreached { leader } | Unavailable::SpaceVersion { leader, .. } => {
            RoamObstacle::LeaderNotConnected { leader }
        }
    }
}
