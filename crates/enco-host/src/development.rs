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
    APPLY, DevelopmentCall, DevelopmentTool, HISTORY, RENAME, REWIND, SCAFFOLD, STATUS,
};
mod cache;
mod directories;
mod error;
pub use error::{CommonError, EntryError, EntryProblem, Failed, HostFault};
mod follow;
pub use follow::FollowFailure;
mod history;
mod home;
mod instructions;
pub use instructions::InstructionsUnit;
mod intent;
mod manual;
mod names;
mod navigation;
mod node;
pub use node::NodeUnitStatus;
pub mod tree;
pub use history::{
    Comparison, ContentFailure, ContentUnavailable, FileDiff, FileDifference, HISTORY_PAGE_SIZE,
    History, HistoryFailure, HistoryPoint, HistoryQuery, UnitDiff, UnitDifference,
};
mod process;
mod readme;
mod registration;
pub use registration::{Applied, ApplyFailure, SpaceResult, UnitConflict};
mod rename;
pub use rename::RenameFailure;
mod rewind;
pub use rewind::{RewindConflict, RewindFailure, Rewound};
mod scaffold;
mod scope;
mod sdk;
mod status;
mod stored;
mod toolchain;
pub use toolchain::ToolchainProblem;

use crate::SqliteStore;
use build::BuildError;
pub(crate) use build::TARGET;
pub use build::{BuildFailure, BuildResult};
use enco_core::{IntentPath, PLUGINS_DIRECTORY, RegistrationId};
use enco_kernel::{Runtime, Secrets};
pub use home::{HomePlugin, HomeState, Meaning, SettingsComparison};
pub use manual::{DIRECTORY as MANUAL_DIRECTORY, Manual};
pub use scaffold::{FactoryFiles, FactorySources, ScaffoldFailure};
pub use sdk::Sdk;
pub use status::{ConfigurationUnit, DevelopmentStatus, PluginUnit, RegisteredPluginUnit};
pub(crate) use status::{PluginLayers, by_name};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::{Mutex, watch};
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
    /// Why the last pass of home following could not write each unit it left behind.
    follow_failures: std::sync::Mutex<BTreeMap<IntentPath, FollowFailure>>,
    /// The latest registration a pass of home following ended for.
    tried: watch::Sender<Option<RegistrationId>>,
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
        let (tried, _) = watch::channel(None);
        Arc::new(Self {
            home,
            sdk,
            factory,
            manual: Arc::new(manual),
            store,
            runtime,
            secrets,
            operation: Mutex::new(()),
            follow_failures: std::sync::Mutex::new(BTreeMap::new()),
            tried,
        })
    }

    /// The latest registration a pass of home following ended for; none before the first.
    ///
    /// Each unit of the home then holds that registration's content, holds a draft, or says in
    /// the status why it was not written.
    pub fn tried(&self) -> watch::Receiver<Option<RegistrationId>> {
        self.tried.subscribe()
    }

    /// Why the last pass of home following could not write each unit it left behind.
    fn follow_failures(&self) -> BTreeMap<IntentPath, FollowFailure> {
        self.follow_failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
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

/// What `reading` gives, unless `cancel` is cancelled first: the reading is then given up at
/// once, and fails with [`CommonError::Cancelled`].
///
/// It is for a stretch of an operation that writes nothing in the home, such as one that waits
/// for content another node holds: given up, it leaves the home as it was. What it has taken
/// from other nodes by then stays in the store.
async fn until_cancelled<T>(
    cancel: &CancellationToken,
    reading: impl Future<Output = T>,
) -> Result<T, CommonError> {
    let read = cancel.run_until_cancelled(reading).await;
    read.ok_or(CommonError::Cancelled)
}

fn check_cancelled(cancel: &CancellationToken) -> Result<(), CommonError> {
    if cancel.is_cancelled() {
        Err(CommonError::Cancelled)
    } else {
        Ok(())
    }
}
