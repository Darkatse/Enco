//! The control plane as the voter's state machine.
//!
//! Applying a batch of entries, or installing a snapshot, is one transaction: the control
//! plane's rows, this node's Session rows that follow them, the position applied and the
//! membership in force commit together, so a crash leaves the database before a batch or after
//! it. What the database then holds is told to those that follow the control plane, in the order
//! of the transactions.
use super::{Entry, LogId, Proposal, Published, Storage, StoredMembership, TypeConfig, tables};
use crate::store::{backend, control, sessions};
use enco_core::NodeId;
use enco_kernel::StoreError;
use futures_util::{Stream, TryStreamExt};
use openraft::{
    EntryPayload, OptionalSend, RaftSnapshotBuilder, Snapshot, SnapshotMeta,
    storage::{EntryResponder, RaftStateMachine},
    type_config::alias::{SnapshotMetaOf, SnapshotOf},
};
use rusqlite::{Connection, TransactionBehavior};
use std::{
    io,
    sync::{Arc, Mutex, PoisonError},
};

/// A snapshot of the control plane with the position it reflects.
type Taken = SnapshotOf<TypeConfig, control::Snapshot>;

/// The snapshot this voter last built or installed, which it would send to a voter that
/// needs one; none until it does either after starting.
///
/// It is set inside the queued operation that builds or installs, so it is always that of the
/// last of them to finish.
#[derive(Clone, Default)]
struct Latest(Arc<Mutex<Option<Taken>>>);

impl Latest {
    fn set(&self, snapshot: Taken) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(snapshot);
    }

    fn get(&self) -> Option<Taken> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[derive(Clone)]
pub(super) struct Machine {
    storage: Storage,
    /// The node whose rows follow the control plane here.
    node: NodeId,
    published: Published,
    latest: Latest,
}

impl Machine {
    pub(super) fn new(storage: Storage, node: NodeId, published: Published) -> Self {
        Self {
            storage,
            node,
            published,
            latest: Latest::default(),
        }
    }
}

/// Apply `entries`, which follow the position applied so far, in one transaction.
pub(super) fn apply(
    connection: &mut Connection,
    node: NodeId,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let Some(last) = entries.last() else {
        return Ok(());
    };
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(backend)?;
    let commands: Vec<_> = entries
        .iter()
        .filter_map(|entry| match &entry.payload {
            EntryPayload::Normal(Proposal(command)) => Some(command),
            EntryPayload::Blank | EntryPayload::Membership(_) => None,
        })
        .collect();
    // Entries that carry no command change neither the control plane nor what follows it.
    if !commands.is_empty() {
        let control = control::apply(&tx, &commands)?;
        sessions::align(&tx, node, &control)?;
    }
    let membership = entries.iter().rev().find_map(|entry| match &entry.payload {
        EntryPayload::Membership(membership) => Some(StoredMembership::new(
            Some(entry.log_id.clone()),
            membership.clone(),
        )),
        EntryPayload::Blank | EntryPayload::Normal(_) => None,
    });
    if let Some(membership) = membership {
        tables::set_membership(&tx, &membership)?;
    }
    tables::set_applied(&tx, Some(&last.log_id))?;
    tx.commit().map_err(backend)
}

/// Replace the control plane with `snapshot`, taken at the position `meta` names.
pub(super) fn install(
    connection: &mut Connection,
    node: NodeId,
    meta: &SnapshotMetaOf<TypeConfig>,
    snapshot: &control::Snapshot,
) -> Result<(), StoreError> {
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(backend)?;
    let control = control::install(&tx, snapshot)?;
    sessions::align(&tx, node, &control)?;
    tables::set_membership(&tx, &meta.last_membership)?;
    tables::set_applied(&tx, meta.last_log_id.as_ref())?;
    tx.commit().map_err(backend)
}

/// The control plane as it is now, with the position it reflects.
pub(super) fn snapshot(connection: &mut Connection) -> Result<Taken, StoreError> {
    let tx = connection.transaction().map_err(backend)?;
    Ok(Snapshot {
        meta: SnapshotMeta {
            last_log_id: tables::applied(&tx)?,
            last_membership: tables::membership(&tx)?,
        },
        snapshot: control::snapshot(&tx)?,
    })
}

impl RaftStateMachine<TypeConfig> for Machine {
    type SnapshotData = control::Snapshot;
    type SnapshotBuilder = Self;

    async fn applied_state(&mut self) -> io::Result<(Option<LogId>, StoredMembership)> {
        self.storage
            .run(|connection| {
                let tx = connection.transaction().map_err(backend)?;
                Ok((tables::applied(&tx)?, tables::membership(&tx)?))
            })
            .await
    }

    async fn apply<S>(&mut self, mut entries: S) -> io::Result<()>
    where
        S: Stream<Item = io::Result<EntryResponder<TypeConfig>>> + Unpin + OptionalSend,
    {
        let (mut batch, mut responders) = (Vec::new(), Vec::new());
        while let Some((entry, responder)) = entries.try_next().await? {
            batch.push(entry);
            responders.extend(responder);
        }
        let (node, published) = (self.node, self.published.clone());
        self.storage
            .run(move |connection| {
                apply(connection, node, &batch)?;
                published.publish(connection)
            })
            .await?;
        // A command's sender is answered only after its decision is in the database.
        for responder in responders {
            responder.send(());
        }
        Ok(())
    }

    async fn get_snapshot_builder(&mut self) -> Self {
        self.clone()
    }

    async fn install_snapshot(
        &mut self,
        meta: &SnapshotMetaOf<TypeConfig>,
        snapshot: control::Snapshot,
    ) -> io::Result<()> {
        let (node, meta, latest) = (self.node, meta.clone(), self.latest.clone());
        let published = self.published.clone();
        self.storage
            .run(move |connection| {
                install(connection, node, &meta, &snapshot)?;
                latest.set(Snapshot { meta, snapshot });
                published.publish(connection)
            })
            .await
    }

    async fn get_current_snapshot(&mut self) -> io::Result<Option<Taken>> {
        Ok(self.latest.get())
    }
}

impl RaftSnapshotBuilder<TypeConfig> for Machine {
    type SnapshotData = control::Snapshot;

    async fn build_snapshot(&mut self) -> io::Result<Taken> {
        let latest = self.latest.clone();
        self.storage
            .run(move |connection| {
                let built = snapshot(connection)?;
                latest.set(built.clone());
                Ok(built)
            })
            .await
    }
}
