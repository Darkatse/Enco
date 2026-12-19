//! Turns the plugin sources, `config.toml`, standing instructions and the node's own intent in a
//! home into registrations, and registered versions back into files.
//!
//! The owner and the Agent edit those files; what is registered and what runs live in Enco's store,
//! and only the registry changes them.
mod arguments;
mod build;
pub use arguments::{
    AgentReason, ApplyArguments, RenameArguments, RewindArguments, ScaffoldArguments,
};
mod call;
pub use call::{
    APPLY, DevelopmentCall, DevelopmentTool, HISTORY, Invocation, RENAME, REWIND, SCAFFOLD, STATUS,
    StatusArguments, SuggestedArguments, self_status_spec,
};
mod cache;
mod error;
pub(crate) use error::registry_repair;
pub use error::{
    BuildFailure, DevelopmentError, EntryError, EntryProblem, Failed, Operation, ToolchainProblem,
};
mod history;
mod home;
mod instructions;
pub use instructions::InstructionsUnit;
mod intent;
mod manual;
mod navigation;
mod node;
pub use node::NodeUnitStatus;
pub mod tree;
pub use history::{
    Comparison, ComparisonMode, ContentFailure, ContentUnavailable, FileDiff, FileDifference,
    HISTORY_PAGE_SIZE, History, HistoryPoint, HistoryQuery, UnitDiff,
};
mod process;
mod readme;
mod registration;
mod rename;
mod render;
pub use render::registration_document;
mod rewind;
pub use rewind::{RewindConflict, Rewound};
mod scaffold;
mod sdk;
mod status;
mod stored;
mod toolchain;

use crate::SqliteStore;
pub use build::BuildResult;
use enco_core::{IntentPath, PLUGINS_DIRECTORY};
use enco_kernel::{NodeRegistered, Registered, RegistryError, Runtime, Secrets};
pub use home::{HomeComparison, HomePlugin, SettingsComparison};
pub use manual::{DIRECTORY as MANUAL_DIRECTORY, Manual};
pub use scaffold::{FactoryFiles, FactorySources};
pub use sdk::Sdk;
use serde::Serialize;
pub use status::{ConfigurationUnit, DevelopmentStatus, PluginUnit, RegisteredUnit};
pub(crate) use status::{PluginLayers, by_name};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

/// Entry point for the plugin development tools in one home.
///
/// Operations that write files or register run one at a time; status and history do not wait for
/// them.
pub struct Development {
    home: PathBuf,
    sdk: Sdk,
    factory: FactorySources,
    manual: Arc<Manual>,
    store: Arc<SqliteStore>,
    runtime: Arc<dyn Runtime>,
    /// The secrets a build is given through the registered variables that name them.
    secrets: Arc<dyn Secrets>,
    operation: Mutex<()>,
}

/// The result of an apply: what each scope registered, and what each build did.
///
/// The node's own intent is registered first and by itself, so the two registrations do not
/// stand or fall together.
#[derive(Serialize)]
pub struct Applied {
    /// The registration of the node's own intent; absent when its units are as registered.
    pub node: Option<NodeRegistered>,
    /// The registration of the Space's intent; absent when nothing differs from what is
    /// registered.
    pub registered: Option<Registered>,
    /// Why this node does not run the latest registration; absent when it runs it. In JSON it
    /// is the reason's message.
    ///
    /// An apply that registers nothing for the Space has the node try to move to the latest
    /// registration, and this is how that came out. It is absent as well when `registered` is
    /// present, which says the same of itself.
    pub unfollowed: Option<RegistryError>,
    /// One result for each plugin source that differs from what is registered or is built again
    /// for this host's SDK; unchanged sources are skipped.
    pub builds: Vec<BuildResult>,
    /// Plugin directories or configuration files whose bytes changed but whose meaning did not,
    /// as when only a comment was edited; they stay unregistered.
    ///
    /// Standing instructions are never among them: their bytes are their meaning.
    pub text_only: Vec<IntentPath>,
}

impl Development {
    /// Bind development to `home`; nothing is read or written until an operation runs.
    pub fn new(
        home: PathBuf,
        sdk: Sdk,
        factory: FactorySources,
        manual: Manual,
        store: Arc<SqliteStore>,
        runtime: Arc<dyn Runtime>,
        secrets: Arc<dyn Secrets>,
    ) -> Arc<Self> {
        Arc::new(Self {
            home,
            sdk,
            factory,
            manual: Arc::new(manual),
            store,
            runtime,
            secrets,
            operation: Mutex::new(()),
        })
    }

    /// The manual of this home, which every registration made here rewrites before it returns.
    pub fn manual(&self) -> &Arc<Manual> {
        &self.manual
    }

    /// Create `plugins/` in a new home; an existing directory is left as it is.
    pub async fn initialize(home: &Path) -> Result<(), EntryError> {
        let plugins = home.join(PLUGINS_DIRECTORY);
        tokio::fs::create_dir_all(&plugins)
            .await
            .map_err(|error| error::io(plugins, &error))
    }
}

/// Read the home's entry at `path` with `read`, which follows links; none when the home has no
/// entry there.
///
/// A link whose target is gone reads as not found while the entry is there, so it fails like
/// any other entry that cannot be read; only an entry that is itself missing is absent.
async fn read_entry<T>(
    path: &Path,
    read: impl AsyncFnOnce(PathBuf) -> std::io::Result<T>,
) -> Result<Option<T>, EntryError> {
    let missing = |error: &std::io::Error| error.kind() == std::io::ErrorKind::NotFound;
    match read(path.to_owned()).await {
        Ok(value) => Ok(Some(value)),
        Err(error)
            if missing(&error)
                && tokio::fs::symlink_metadata(path)
                    .await
                    .is_err_and(|error| missing(&error)) =>
        {
            Ok(None)
        }
        Err(error) => Err(error::io(path, &error)),
    }
}

/// What `reading` gives, unless `cancel` is cancelled first: the reading is then given up at
/// once, and fails with [`DevelopmentError::Cancelled`].
///
/// It is for a stretch of an operation that writes nothing in the home, such as one that waits
/// for content another node holds: given up, it leaves the home as it was. What it has taken
/// from other nodes by then stays in the store.
async fn until_cancelled<T>(
    cancel: &CancellationToken,
    reading: impl Future<Output = Result<T, DevelopmentError>>,
) -> Result<T, DevelopmentError> {
    let read = cancel.run_until_cancelled(reading).await;
    read.unwrap_or(Err(DevelopmentError::Cancelled))
}

fn check_cancelled(cancel: &CancellationToken) -> Result<(), DevelopmentError> {
    if cancel.is_cancelled() {
        Err(DevelopmentError::Cancelled)
    } else {
        Ok(())
    }
}
