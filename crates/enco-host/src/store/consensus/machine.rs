//! The control plane as the replica's state machine, owning `consensus_machine_state`.
//!
//! Applying a batch of entries, or installing a snapshot, is one transaction: the control
//! plane's rows, what this node records of its own as it follows them, the position applied and
//! the membership in force commit together, so a crash leaves the database before a batch or
//! after it. What the database then holds is told to those that
//! follow the control plane, in the order of the transactions.
use super::{
    BackendResult, Entry, LogId, Proposal, Published, Storage, StoredMembership, TypeConfig,
    shapes::{Group, LogPosition},
};
use crate::sqlite::optional_document;
use crate::store::{control, database, encode, sessions};
use enco_core::NodeId;
use enco_kernel::StoreError;
use enco_space::Control;
use futures_util::{Stream, TryStreamExt};
use openraft::{
    EntryPayload, OptionalSend, RaftSnapshotBuilder, Snapshot, SnapshotMeta,
    storage::{EntryResponder, RaftStateMachine},
    type_config::alias::{SnapshotMetaOf, SnapshotOf},
};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    io,
    sync::{Arc, Mutex, PoisonError},
};

/// A snapshot of the control plane's rows with the position it reflects.
type Taken = SnapshotOf<TypeConfig, Vec<control::TableWrite>>;

/// A membership in force, and the position of the entry that set it.
#[derive(Serialize, Deserialize)]
struct GroupInForce {
    since: Option<LogPosition>,
    group: Group,
}

/// The snapshot this replica last built or installed, which it would send to a replica that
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

pub(super) struct Machine {
    storage: Storage,
    /// The node whose rows follow the control plane here.
    node: NodeId,
    published: Published,
    latest: Latest,
    /// The control plane as the database holds it after the last batch applied or snapshot
    /// installed: what the next batch is decided against.
    ///
    /// It is read from the tables when the replica starts. An operation that changes the control
    /// plane takes it along and puts back what the tables then hold; one that fails puts back
    /// none, for what it took may be ahead of the database. The replica stops on that failure,
    /// and one that starts again reads it from the tables.
    record: Option<Control>,
}

/// What builds a snapshot of the control plane: it reads the tables, and nothing the state
/// machine holds.
pub(super) struct Builder {
    storage: Storage,
    latest: Latest,
}

impl Machine {
    /// The state machine of `node` over `storage`, holding `record`, the control plane as the
    /// database holds it now.
    pub(super) fn new(
        storage: Storage,
        node: NodeId,
        published: Published,
        record: Control,
    ) -> Self {
        Self {
            storage,
            node,
            published,
            latest: Latest::default(),
            record: Some(record),
        }
    }
}

/// The last entry the state machine applied; none before the first.
pub(super) fn applied(connection: &Connection) -> Result<Option<LogId>, StoreError> {
    let position: Option<LogPosition> = connection
        .query_row("SELECT applied FROM consensus_machine_state", [], |row| {
            optional_document(row, 0)
        })
        .backend()?;
    Ok(position.map(LogId::from))
}

fn set_applied(connection: &Connection, applied: Option<&LogId>) -> Result<(), StoreError> {
    let value = applied
        .map(|id| encode(&LogPosition::from(id)))
        .transpose()?;
    connection
        .execute("UPDATE consensus_machine_state SET applied = ?", [value])
        .backend()?;
    Ok(())
}

/// The membership the state machine has applied; the empty one before the first.
fn membership(connection: &Connection) -> Result<StoredMembership, StoreError> {
    let in_force: Option<GroupInForce> = connection
        .query_row(
            "SELECT membership FROM consensus_machine_state",
            [],
            |row| optional_document(row, 0),
        )
        .backend()?;
    Ok(in_force.map_or_else(StoredMembership::default, |in_force| {
        StoredMembership::new(in_force.since.map(LogId::from), in_force.group.into())
    }))
}

fn set_membership(
    connection: &Connection,
    membership: &StoredMembership,
) -> Result<(), StoreError> {
    // No membership yet is the absent value, never a stored empty one.
    let in_force = (*membership != StoredMembership::default()).then(|| GroupInForce {
        since: membership.log_id().as_ref().map(LogPosition::from),
        group: membership.membership().into(),
    });
    let value = in_force.as_ref().map(encode).transpose()?;
    connection
        .execute("UPDATE consensus_machine_state SET membership = ?", [value])
        .backend()?;
    Ok(())
}

/// Make what `node` records of its own follow the control plane `record`: its Session rows, and
/// that the node was removed from the Space.
fn follow(tx: &Transaction<'_>, node: NodeId, record: &Control) -> Result<(), StoreError> {
    sessions::align(tx, node, record)?;
    let own = record
        .member_records()
        .find(|record| record.member.node == node);
    if own.is_some_and(|own| own.current().is_none()) {
        database::record_removal(tx)?;
    }
    Ok(())
}

/// Apply `entries`, which follow the position applied so far, in one transaction.
///
/// `record` is the control plane as the database holds it before them, and folds in what they
/// add. When this fails, `record` may be ahead of the database.
pub(super) fn apply(
    connection: &mut Connection,
    node: NodeId,
    record: &mut Control,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let Some(last) = entries.last() else {
        return Ok(());
    };
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .backend()?;
    let commands: Vec<_> = entries
        .iter()
        .filter_map(|entry| match &entry.payload {
            EntryPayload::Normal(Proposal(command)) => Some(command),
            EntryPayload::Blank | EntryPayload::Membership(_) => None,
        })
        .collect();
    // Entries that carry no command change neither the control plane nor what follows it.
    if !commands.is_empty() {
        control::apply(&tx, record, &commands)?;
        follow(&tx, node, record)?;
    }
    let membership = entries.iter().rev().find_map(|entry| match &entry.payload {
        EntryPayload::Membership(membership) => Some(StoredMembership::new(
            Some(entry.log_id.clone()),
            membership.clone(),
        )),
        EntryPayload::Blank | EntryPayload::Normal(_) => None,
    });
    if let Some(membership) = membership {
        set_membership(&tx, &membership)?;
    }
    set_applied(&tx, Some(&last.log_id))?;
    tx.commit().backend()
}

/// Replace the control plane with `rows`, taken at the position `meta` names; returns the
/// control plane as the database then holds it.
pub(super) fn install(
    connection: &mut Connection,
    node: NodeId,
    meta: &SnapshotMetaOf<TypeConfig>,
    rows: &[control::TableWrite],
) -> Result<Control, StoreError> {
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .backend()?;
    let record = control::install(&tx, rows)?;
    follow(&tx, node, &record)?;
    set_membership(&tx, &meta.last_membership)?;
    set_applied(&tx, meta.last_log_id.as_ref())?;
    tx.commit().backend()?;
    Ok(record)
}

/// The control plane as it is now, with the position it reflects.
pub(super) fn snapshot(connection: &mut Connection) -> Result<Taken, StoreError> {
    let tx = connection.transaction().backend()?;
    Ok(Snapshot {
        meta: SnapshotMeta {
            last_log_id: applied(&tx)?,
            last_membership: membership(&tx)?,
        },
        snapshot: control::snapshot(&tx)?,
    })
}

impl RaftStateMachine<TypeConfig> for Machine {
    type SnapshotData = Vec<control::TableWrite>;
    type SnapshotBuilder = Builder;

    async fn applied_state(&mut self) -> io::Result<(Option<LogId>, StoredMembership)> {
        self.storage
            .run(|connection| {
                let tx = connection.transaction().backend()?;
                Ok((applied(&tx)?, membership(&tx)?))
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
        let mut record = self.record.take().ok_or_else(|| {
            io::Error::other(StoreError::backend(
                "a batch that failed took the control plane the replica held",
            ))
        })?;
        let (node, published) = (self.node, self.published.clone());
        let record = self
            .storage
            .run(move |connection| {
                apply(connection, node, &mut record, &batch)?;
                published.publish(connection)?;
                Ok(record)
            })
            .await?;
        self.record = Some(record);
        // A command's sender is answered only after its decision is in the database.
        for responder in responders {
            responder.send(());
        }
        Ok(())
    }

    async fn get_snapshot_builder(&mut self) -> Builder {
        Builder {
            storage: self.storage.clone(),
            latest: self.latest.clone(),
        }
    }

    async fn install_snapshot(
        &mut self,
        meta: &SnapshotMetaOf<TypeConfig>,
        snapshot: Vec<control::TableWrite>,
    ) -> io::Result<()> {
        let (node, meta, latest) = (self.node, meta.clone(), self.latest.clone());
        let published = self.published.clone();
        // The snapshot replaces the tables under the record held now: a failure puts back none.
        self.record = None;
        let record = self
            .storage
            .run(move |connection| {
                let record = install(connection, node, &meta, &snapshot)?;
                latest.set(Snapshot { meta, snapshot });
                published.publish(connection)?;
                Ok(record)
            })
            .await?;
        self.record = Some(record);
        Ok(())
    }

    async fn get_current_snapshot(&mut self) -> io::Result<Option<Taken>> {
        Ok(self.latest.get())
    }
}

impl RaftSnapshotBuilder<TypeConfig> for Builder {
    type SnapshotData = Vec<control::TableWrite>;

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
