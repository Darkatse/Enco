//! Node-local baselines of the Space units in this node's home.
//!
//! Each row records the content address this node last took from or gave to the Space's
//! registrations for one Space unit path; an absent row means the unit was not in the baseline.
//! Plugin directory rows also carry their immutable plugin identity so a rename registered
//! elsewhere moves an unedited directory directly.
use super::{SqliteStore, backend};
use crate::sqlite::{optional_text, text};
use enco_core::{ContentHash, IntentPath, PluginId, PluginName};
use enco_kernel::StoreError;
use rusqlite::params;
use std::collections::BTreeMap;

/// One unit's entry in this node's home baseline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BaselineEntry {
    /// Address of the unit's content: manifest hash for a plugin directory, byte hash for a file.
    pub content: ContentHash,
    /// Immutable plugin identity when the unit is a plugin source directory.
    pub plugin: Option<PluginId>,
}

/// Every Space unit currently recorded in this node's home baseline.
pub(crate) type HomeBaselines = BTreeMap<IntentPath, BaselineEntry>;

impl SqliteStore {
    /// Every Space unit currently recorded in this node's home baseline.
    pub(crate) async fn home_baselines(&self) -> Result<HomeBaselines, StoreError> {
        self.read(|tx| {
            let mut statement = tx
                .prepare("SELECT path, content, plugin_id FROM home_baselines")
                .map_err(backend)?;
            let mut entries = statement.query([]).map_err(backend)?;
            let mut baselines = BTreeMap::new();
            while let Some(row) = entries.next().map_err(backend)? {
                let path: IntentPath = text(row, 0).map_err(backend)?;
                let content: ContentHash = text(row, 1).map_err(backend)?;
                let plugin: Option<PluginId> = optional_text(row, 2).map_err(backend)?;
                baselines.insert(path, BaselineEntry { content, plugin });
            }
            Ok(baselines)
        })
        .await
    }

    /// Update the baseline of each listed Space unit in one transaction: `Some` writes or
    /// replaces its row, and `None` removes it.
    pub(crate) async fn set_home_baselines(
        &self,
        updates: Vec<(IntentPath, Option<BaselineEntry>)>,
    ) -> Result<(), StoreError> {
        if updates.is_empty() {
            return Ok(());
        }
        self.run(move |connection| {
            let tx = connection.transaction().map_err(backend)?;
            for (path, entry) in updates {
                let path = path.to_string();
                match entry {
                    Some(entry) => {
                        let plugin = entry.plugin.map(|id| id.to_string());
                        tx.execute(
                            "INSERT OR REPLACE INTO home_baselines(path, content, plugin_id) VALUES (?, ?, ?)",
                            params![path, entry.content.to_string(), plugin],
                        )
                        .map_err(backend)?;
                    }
                    None => {
                        tx.execute("DELETE FROM home_baselines WHERE path = ?", [path])
                            .map_err(backend)?;
                    }
                }
            }
            tx.commit().map_err(backend)?;
            Ok(())
        })
        .await
    }

    /// Move a plugin directory's baseline row from `from` to `to`, keeping its content address
    /// and plugin identity.
    pub(crate) async fn rename_home_baseline(
        &self,
        from: PluginName,
        to: PluginName,
    ) -> Result<(), StoreError> {
        self.run(move |connection| {
            let tx = connection.transaction().map_err(backend)?;
            let from = IntentPath::Plugin(from).to_string();
            let to = IntentPath::Plugin(to).to_string();
            tx.execute("DELETE FROM home_baselines WHERE path = ?", [&to])
                .map_err(backend)?;
            tx.execute(
                "UPDATE home_baselines SET path = ? WHERE path = ?",
                params![to, from],
            )
            .map_err(backend)?;
            tx.commit().map_err(backend)?;
            Ok(())
        })
        .await
    }
}
