//! The tickets this node issued, which let one new node each join the Space.
//!
//! Only the hash of a ticket's secret is kept: a node that presents one proves it with the
//! secret itself, which never passes through the store.
use super::{SqliteStore, backend};
use crate::sqlite::{optional_text, text, timestamp};
use chrono::{DateTime, Utc};
use enco_core::{ContentHash, NodeId};
use enco_kernel::StoreError;
use rusqlite::{OptionalExtension, params};

/// Why a ticket could not be used.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, thiserror::Error,
)]
#[serde(rename_all = "snake_case")]
pub enum TicketRefused {
    /// No ticket was issued with this secret.
    #[error("this member issued no such ticket")]
    Unknown,
    /// The ticket's lifetime had passed when it was first used.
    #[error("the ticket has expired")]
    Expired,
    /// Another node has used the ticket.
    #[error("another node has used the ticket")]
    UsedByAnother,
}

impl SqliteStore {
    /// Record a ticket this node issues: the hash of its secret, valid until `expires_at`.
    pub(crate) async fn issue_ticket(
        &self,
        secret_hash: ContentHash,
        expires_at: DateTime<Utc>,
    ) -> Result<(), StoreError> {
        self.run(move |connection| {
            connection
                .execute(
                    "INSERT INTO tickets(secret_hash, expires_at) VALUES (?, ?)",
                    params![secret_hash.to_string(), timestamp(expires_at)],
                )
                .map_err(backend)?;
            Ok(())
        })
        .await
    }

    /// Use the ticket whose secret hashes to `secret_hash` for `node` at `now`; whether it was
    /// used, or why not.
    ///
    /// One node uses a ticket: that node may use it again at any time, since the lifetime
    /// bounds only the first use.
    pub(crate) async fn use_ticket(
        &self,
        secret_hash: ContentHash,
        node: NodeId,
        now: DateTime<Utc>,
    ) -> Result<Result<(), TicketRefused>, StoreError> {
        self.run(move |connection| {
            let tx = connection.transaction().map_err(backend)?;
            let row = tx
                .query_row(
                    "SELECT expires_at, used_by FROM tickets WHERE secret_hash = ?",
                    [secret_hash.to_string()],
                    |row| {
                        Ok((
                            text::<DateTime<Utc>>(row, 0)?,
                            optional_text::<NodeId>(row, 1)?,
                        ))
                    },
                )
                .optional()
                .map_err(backend)?;
            let used = match row {
                None => Err(TicketRefused::Unknown),
                Some((_, Some(used))) if used == node => Ok(()),
                Some((_, Some(_))) => Err(TicketRefused::UsedByAnother),
                Some((expires_at, None)) if now >= expires_at => Err(TicketRefused::Expired),
                Some((_, None)) => {
                    tx.execute(
                        "UPDATE tickets SET used_by = ? WHERE secret_hash = ?",
                        params![node.to_string(), secret_hash.to_string()],
                    )
                    .map_err(backend)?;
                    Ok(())
                }
            };
            tx.commit().map_err(backend)?;
            Ok(used)
        })
        .await
    }
}
