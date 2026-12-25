//! Shared tool catalogs and bounded prefix chains encode complete, content-addressed request plans.
//!
//! A plan whose items extend the Session's latest plan stores only what it adds, chained to that
//! plan; any other plan, or one whose chain has reached the limit, is stored in full. Each distinct
//! tool catalog is stored once, and restoring checks the complete content against its address.
use super::{
    BackendResult, Database,
    evidence::{compress, decompress},
    rows,
};
use crate::{limits::PLAN_CHAIN_LIMIT, sqlite::Ordered};
use enco_core::{ContentHash, ContextPlan, Omission, PlanItem, SessionId};
use enco_kernel::{PlanWrite, StoreError};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

struct Record {
    parent: Option<ContentHash>,
    catalog: ContentHash,
    body: Vec<u8>,
}

struct EncodedPlan {
    hash: ContentHash,
    records: Vec<Record>,
    catalog: Vec<u8>,
}

enum Preparation {
    Existing,
    New(Option<EncodedPlan>),
}

#[derive(Serialize, Deserialize)]
struct Payload<I, O> {
    items: I,
    max_output_tokens: std::num::NonZeroU32,
    omitted: O,
}

pub(super) struct EncodedWrite {
    hash: ContentHash,
    catalog_hash: ContentHash,
    catalog: Vec<u8>,
    parent: Option<ContentHash>,
    body: Vec<u8>,
}

/// The plan recorded at `hash`, restored and checked against its address.
pub(super) async fn recorded(
    database: &Ordered<Database>,
    hash: ContentHash,
) -> Result<ContextPlan, StoreError> {
    let encoded = database
        .read(move |connection| read(connection, hash))
        .await?;
    tokio::task::spawn_blocking(move || restore(encoded))
        .await
        .backend()?
}

/// `write` as the rows that record it, chained to the latest plan of `session` when it extends
/// that one; none when it is recorded already.
pub(super) async fn prepare(
    database: &Ordered<Database>,
    session: SessionId,
    write: Arc<PlanWrite>,
) -> Result<Option<EncodedWrite>, StoreError> {
    let hash = write.hash();
    let prepared = async {
        let input = database
            .read(move |connection| preparation(connection, session, hash))
            .await?;
        match input {
            Preparation::Existing => Ok(None),
            Preparation::New(previous) => {
                let candidate = write.clone();
                tokio::task::spawn_blocking(move || encode(&candidate, previous).map(Some))
                    .await
                    .backend()?
            }
        }
    }
    .await;
    match prepared {
        // An unreadable predecessor prevents sharing, not recording the complete new plan.
        Err(StoreError::Plan { .. }) => {
            tokio::task::spawn_blocking(move || encode(&write, None).map(Some))
                .await
                .backend()?
        }
        result => result,
    }
}

fn preparation(
    connection: &Connection,
    session: SessionId,
    hash: ContentHash,
) -> Result<Preparation, StoreError> {
    let exists = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM context_plans WHERE hash=?)",
            [hash.to_string()],
            |row| row.get(0),
        )
        .backend()?;
    if exists {
        return Ok(Preparation::Existing);
    }
    let previous = connection
        .query_row(
            "SELECT plan FROM log WHERE session_id=? AND plan IS NOT NULL
         ORDER BY epoch DESC,seq DESC LIMIT 1",
            [session.to_string()],
            |row| rows::text(row, 0),
        )
        .optional()
        .backend()?;
    Ok(Preparation::New(
        previous.map(|hash| read(connection, hash)).transpose()?,
    ))
}

fn read(connection: &Connection, hash: ContentHash) -> Result<EncodedPlan, StoreError> {
    let mut records = Vec::new();
    let mut next = Some(hash);
    while let Some(address) = next {
        if records.len() == PLAN_CHAIN_LIMIT {
            return Err(failure(hash, "parent chain exceeds the restoration limit"));
        }
        let record = connection
            .query_row(
                "SELECT parent,catalog,body FROM context_plans WHERE hash=?",
                [address.to_string()],
                |row| {
                    Ok(Record {
                        parent: crate::sqlite::optional_text(row, 0)?,
                        catalog: rows::text(row, 1)?,
                        body: row.get(2)?,
                    })
                },
            )
            .optional()
            .backend()?
            .ok_or_else(|| failure(hash, format!("missing plan record {address}")))?;
        next = record.parent;
        records.push(record);
    }
    let catalog_hash = records[0].catalog;
    let catalog = connection
        .query_row(
            "SELECT body FROM tool_catalogs WHERE hash=?",
            [catalog_hash.to_string()],
            |row| row.get(0),
        )
        .optional()
        .backend()?
        .ok_or_else(|| failure(hash, format!("missing tool catalog {catalog_hash}")))?;
    Ok(EncodedPlan {
        hash,
        records,
        catalog,
    })
}

fn restore(encoded: EncodedPlan) -> Result<ContextPlan, StoreError> {
    let hash = encoded.hash;
    let tools = decompress(&encoded.catalog)
        .and_then(|bytes| serde_json::from_slice(&bytes).backend())
        .map_err(|error| failure(hash, format!("tool catalog: {error}")))?;
    // Each record appends items to its parent's; the newest carries the limit and omissions.
    let mut items = Vec::new();
    let mut newest = None;
    for record in encoded.records.into_iter().rev() {
        let payload: Payload<Vec<PlanItem>, Vec<Omission>> = decompress(&record.body)
            .and_then(|bytes| serde_json::from_slice(&bytes).backend())
            .map_err(|error| failure(hash, format!("plan record: {error}")))?;
        items.extend(payload.items);
        newest = Some((payload.max_output_tokens, payload.omitted));
    }
    let (max_output_tokens, omitted) =
        newest.ok_or_else(|| failure(hash, "the plan has no records"))?;
    let plan = ContextPlan {
        items,
        tools,
        max_output_tokens,
        omitted,
    };
    if plan.hash().backend()? != hash {
        return Err(failure(hash, "restored content does not match its address"));
    }
    Ok(plan)
}

fn encode(write: &PlanWrite, previous: Option<EncodedPlan>) -> Result<EncodedWrite, StoreError> {
    let plan = write.plan();
    let mut parent = None;
    let mut items = plan.items.as_slice();
    if let Some(previous) = previous
        && previous.records.len() < PLAN_CHAIN_LIMIT
    {
        let hash = previous.hash;
        let previous = restore(previous)?;
        if items.starts_with(&previous.items) {
            parent = Some(hash);
            items = &items[previous.items.len()..];
        }
    }
    let catalog = serde_json::to_vec(&plan.tools).backend()?;
    Ok(EncodedWrite {
        hash: write.hash(),
        catalog_hash: ContentHash::of(&catalog),
        catalog: compress(&catalog)?,
        parent,
        body: compress(
            &serde_json::to_vec(&Payload {
                items,
                max_output_tokens: plan.max_output_tokens,
                omitted: &plan.omitted,
            })
            .backend()?,
        )?,
    })
}

impl EncodedWrite {
    pub(super) fn insert(self, tx: &Transaction<'_>) -> Result<(), StoreError> {
        tx.execute(
            "INSERT INTO tool_catalogs(hash,body) VALUES (?,?) ON CONFLICT(hash) DO NOTHING",
            params![self.catalog_hash.to_string(), self.catalog],
        )
        .backend()?;
        tx.execute(
            "INSERT INTO context_plans(hash,catalog,parent,body) VALUES (?,?,?,?)
             ON CONFLICT(hash) DO NOTHING",
            params![
                self.hash.to_string(),
                self.catalog_hash.to_string(),
                self.parent.map(|hash| hash.to_string()),
                self.body
            ],
        )
        .backend()?;
        Ok(())
    }
}

fn failure(hash: ContentHash, reason: impl Into<String>) -> StoreError {
    StoreError::Plan {
        hash,
        reason: reason.into(),
    }
}
