//! Node-local baselines of the Space units in this node's home.
//!
//! Each row records the content address this node last took from or gave to the Space's
//! registrations for one Space unit path; an absent row means the unit was not in the baseline.
//! Plugin directory rows also carry their immutable plugin identity, by which the directory
//! follows the plugin's name.
use super::{BackendResult, FullNodeStore};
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

impl FullNodeStore {
    /// Every Space unit currently recorded in this node's home baseline.
    pub(crate) async fn home_baselines(&self) -> Result<HomeBaselines, StoreError> {
        self.database
            .read(|tx| {
                let mut statement = tx
                    .prepare("SELECT path, content, plugin_id FROM home_baselines")
                    .backend()?;
                let mut entries = statement.query([]).backend()?;
                let mut baselines = BTreeMap::new();
                while let Some(row) = entries.next().backend()? {
                    let path: IntentPath = text(row, 0).backend()?;
                    let content: ContentHash = text(row, 1).backend()?;
                    let plugin: Option<PluginId> = optional_text(row, 2).backend()?;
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
        self.database.write(move |database| {
            let tx = database.connection.transaction().backend()?;
            for (path, entry) in updates {
                let path = path.to_string();
                match entry {
                    Some(entry) => {
                        let plugin = entry.plugin.map(|id| id.to_string());
                        tx.execute(
                            "INSERT OR REPLACE INTO home_baselines(path, content, plugin_id) VALUES (?, ?, ?)",
                            params![path, entry.content.to_string(), plugin],
                        )
                        .backend()?;
                    }
                    None => {
                        tx.execute("DELETE FROM home_baselines WHERE path = ?", [path])
                            .backend()?;
                    }
                }
            }
            tx.commit().backend()?;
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
        self.database
            .write(move |database| {
                let tx = database.connection.transaction().backend()?;
                let from = IntentPath::Plugin(from).to_string();
                let to = IntentPath::Plugin(to).to_string();
                tx.execute("DELETE FROM home_baselines WHERE path = ?", [&to])
                    .backend()?;
                tx.execute(
                    "UPDATE home_baselines SET path = ? WHERE path = ?",
                    params![to, from],
                )
                .backend()?;
                tx.commit().backend()?;
                Ok(())
            })
            .await
    }
}
