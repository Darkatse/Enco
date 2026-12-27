//! The store's records of earlier plugin builds and of each source's navigation manual.
//!
//! A record lets a build be reused; the files it points at may be gone, which the reuse checks.
use crate::FullNodeStore;
use crate::sqlite::{text, timestamp};
use crate::store::BackendResult;
use enco_core::{ContentHash, DateTime, Utc};
use enco_kernel::StoreError;
use rusqlite::{OptionalExtension, params};

/// A successful local build; file retention is owned by the registry, independently of this record.
#[derive(Clone)]
pub(super) struct Build {
    /// Content address of the files it was built from.
    pub tree: ContentHash,
    /// Content address of the SDK it was built with.
    pub sdk: ContentHash,
    pub artifact: ContentHash,
    pub toolchain: String,
    pub created_at: DateTime<Utc>,
}

impl FullNodeStore {
    pub(super) async fn build(
        &self,
        tree: ContentHash,
        sdk: ContentHash,
    ) -> Result<Option<Build>, StoreError> {
        self.database
            .read(move |connection| {
                connection
                    .query_row(
                        "SELECT artifact,toolchain,created_at FROM builds WHERE tree=? AND sdk=?",
                        params![tree.to_string(), sdk.to_string()],
                        |row| {
                            Ok(Build {
                                tree,
                                sdk,
                                artifact: text(row, 0)?,
                                toolchain: row.get(1)?,
                                created_at: text(row, 2)?,
                            })
                        },
                    )
                    .optional()
                    .backend()
            })
            .await
    }

    /// The stored navigation manual of the plugin source at `tree`, by the address of its own
    /// files.
    pub(super) async fn manual(
        &self,
        tree: ContentHash,
    ) -> Result<Option<ContentHash>, StoreError> {
        self.database
            .read(move |connection| {
                connection
                    .query_row(
                        "SELECT manual FROM manuals WHERE tree=?",
                        params![tree.to_string()],
                        |row| text(row, 0),
                    )
                    .optional()
                    .backend()
            })
            .await
    }

    pub(super) async fn remember_manual(
        &self,
        tree: ContentHash,
        manual: ContentHash,
    ) -> Result<(), StoreError> {
        self.database
            .write(move |database| {
                database
                    .connection
                    .execute(
                        "INSERT INTO manuals(tree,manual) VALUES (?,?)
                         ON CONFLICT(tree) DO UPDATE SET manual=excluded.manual",
                        params![tree.to_string(), manual.to_string()],
                    )
                    .backend()?;
                Ok(())
            })
            .await
    }

    pub(super) async fn remember_build(&self, build: Build) -> Result<(), StoreError> {
        self.database.write(move |database| {
            database.connection.execute(
                "INSERT INTO builds(tree,sdk,artifact,toolchain,created_at) VALUES (?,?,?,?,?)
                 ON CONFLICT(tree,sdk) DO UPDATE SET
                   artifact=excluded.artifact, toolchain=excluded.toolchain, created_at=excluded.created_at",
                params![build.tree.to_string(), build.sdk.to_string(), build.artifact.to_string(),
                    build.toolchain, timestamp(build.created_at)],
            ).backend()?;
            Ok(())
        }).await
    }
}
