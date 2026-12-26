//! Keeping the Space's Raft group in step with its members, on the node that leads.
//!
//! The Raft group follows the members by state: only the leader changes it, and every member but
//! the voter learns the log. The leader brings it into step right after deciding a command that
//! changes the members, so a node that joined takes the log at once and one that was removed is
//! sent no more of it, and once more as it starts, before it answers anyone, for a change that a
//! stop cut short. The founder alone votes and leads from its start, so these two moments are
//! all there are.
use super::{KnownNodes, Machine, ReplicaId, TypeConfig};
use enco_kernel::StoreError;
use enco_space::{Command, CommandBody};
use openraft::{ChangeMembers, EmptyNode, Raft, errors::RaftError};
use std::{collections::BTreeSet, sync::Arc};
use tokio::sync::{Mutex, watch};

/// Whether deciding `command` can change the members the Raft group has to follow.
///
/// A founding cannot: the founder is in the group from its first entry, as its voter.
pub(super) fn changes_members(command: &Command) -> bool {
    match command.body {
        CommandBody::Join { .. } | CommandBody::RemoveMember { .. } => true,
        CommandBody::Found { .. }
        | CommandBody::CreateRoot { .. }
        | CommandBody::ArchiveRoot { .. }
        | CommandBody::ChangeHolder { .. }
        | CommandBody::Withdraw
        | CommandBody::Register(_)
        | CommandBody::SetSecret { .. }
        | CommandBody::RemoveSecret { .. }
        | CommandBody::SaveMemory { .. }
        | CommandBody::UpdateMemory { .. }
        | CommandBody::ForgetMemory { .. }
        | CommandBody::SetReachability { .. } => false,
    }
}

/// Why the Raft group was not brought into step with the members.
enum Unaligned {
    /// The replica stopped, for this reason.
    Stopped(String),
    /// openraft refused the change while the replica ran, for this reason: a defect of this
    /// library.
    Refused(String),
}

/// How this node's replica keeps the Raft group in step with the Space's members.
pub(super) struct Alignment {
    raft: Raft<TypeConfig, Machine>,
    nodes: watch::Receiver<Arc<KnownNodes>>,
    /// Held across each change: openraft refuses one while the one before it is uncommitted.
    changing: Mutex<()>,
}

impl Alignment {
    /// Keep the group of `raft` in step with the members among `nodes`, as the store publishes
    /// them.
    pub(super) fn new(
        raft: Raft<TypeConfig, Machine>,
        nodes: watch::Receiver<Arc<KnownNodes>>,
    ) -> Self {
        Self {
            raft,
            nodes,
            changing: Mutex::new(()),
        }
    }

    /// Bring the Raft group into step with the members right after this node, as the leader,
    /// decided a command that changes them.
    ///
    /// The command is decided whatever happens here, so nothing is returned. A replica that
    /// stops first leaves the change to its next start, and the stop is what this node reports.
    /// A change that openraft refuses while the replica runs is a defect of this library: it is
    /// logged, and the next start makes the change or refuses to open the store.
    pub(super) async fn after_decision(&self) {
        if let Err(Unaligned::Refused(reason)) = self.align().await {
            tracing::error!(
                %reason,
                "the Raft group was not brought into step with the Space's members; the next start does it"
            );
        }
    }

    /// Bring the Raft group into step with the members once this replica leads at its start,
    /// before it answers anyone.
    ///
    /// Fails when it cannot, a replica that stops included.
    pub(super) async fn at_start(&self) -> Result<(), StoreError> {
        self.align().await.map_err(|unaligned| {
            let (Unaligned::Stopped(reason) | Unaligned::Refused(reason)) = unaligned;
            StoreError::backend(format!(
                "the Raft group was not brought into step with the Space's members: {reason}"
            ))
        })
    }

    /// Make the Raft group's nodes the members, keeping its voter; nothing when they are already.
    ///
    /// The nodes are read from the replica itself, which has taken every change made before.
    async fn align(&self) -> Result<(), Unaligned> {
        let _changing = self.changing.lock().await;
        let members: BTreeSet<ReplicaId> = self
            .nodes
            .borrow()
            .members
            .iter()
            .map(|member| ReplicaId::of(member.node))
            .collect();
        // A database created to found a Space has applied no members before the founding.
        if members.is_empty() {
            return Ok(());
        }
        let nodes = self
            .raft
            .with_raft_state(|state| {
                let group = state.membership_state.effective().membership();
                group
                    .nodes()
                    .map(|(replica, _)| replica.clone())
                    .collect::<BTreeSet<_>>()
            })
            .await
            .map_err(|stopped| Unaligned::Stopped(stopped.to_string()))?;
        if nodes == members {
            return Ok(());
        }
        let nodes = members
            .into_iter()
            .map(|replica| (replica, EmptyNode {}))
            .collect();
        match self
            .raft
            .change_membership(ChangeMembers::ReplaceAllNodes(nodes), true)
            .await
        {
            Ok(_) => Ok(()),
            Err(RaftError::Fatal(stopped)) => Err(Unaligned::Stopped(stopped.to_string())),
            Err(RaftError::APIError(refused)) => Err(Unaligned::Refused(refused.to_string())),
        }
    }
}
