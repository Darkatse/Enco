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
pub(crate) mod causes;
mod directories;
mod error;
pub use error::{
    BuildFailure, DevelopmentError, EntryError, EntryProblem, Failed, Operation, ToolchainProblem,
    UnitConflict,
};
mod follow;
pub use follow::FollowFailure;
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
mod rewind;
pub use rewind::{RewindConflict, Rewound};
mod scaffold;
mod scope;
mod sdk;
mod status;
mod stored;
mod toolchain;

use crate::SqliteStore;
pub use build::BuildResult;
pub(crate) use build::TARGET;
use enco_core::{IntentPath, PLUGINS_DIRECTORY, RegistrationId};
use enco_kernel::{NodeRegistered, Registered, RegistryError, Runtime, Secrets};
pub use home::{HomePlugin, HomeState, Meaning, SettingsComparison};
pub use manual::{DIRECTORY as MANUAL_DIRECTORY, Manual};
pub use scaffold::{FactoryFiles, FactorySources};
pub use sdk::Sdk;
use serde::Serialize;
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
