//! Enco's state as `self_status` and `enco status` report it, what in it needs attention, what
//! to do next, and the operational documents rendered from those facts.
mod attention;
mod next;
mod render;
mod report;
mod secrets;
mod situation;
mod tool;
use crate::{
    SqliteStore,
    channel::{ChannelStatus, ChannelSupervisor},
    development::{Development, DevelopmentStatus, Failed},
    link::{RelayState, Unserved},
};
pub(crate) use attention::Runs;
use enco_core::NodeId;
use enco_kernel::{Kernel, KernelError, StoreError, Unavailable};
pub use next::{CallStep, FixTarget, Invocation, OwnerAction, Step, Steps, SuggestedArguments};
pub(crate) use next::{Repair, control_plane_action, repair};
pub(crate) use render::interrupted_document;
pub use render::{Waiting, registration_document, removal_document};
pub(crate) use report::own_report;
pub use report::{Asked, OtherNodes, REPORT_WAIT, Report, StaysBehind};
pub use secrets::{KeptSecret, MissingSecret, SecretUser, Secrets};
use serde::{Serialize, Serializer};
pub use situation::{Attention, AttentionKind, Divergence, GenerationFailure, Said, StopCause};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};
pub use tool::{StatusArguments, StatusBinder, StatusTool, self_status_spec};

/// Enco's state now, as `self_status` and `enco status` report it.
///
/// [`Status::read`] assembles this value, for the tool and the CLI alike. In JSON, the
/// development facts sit at the top level, beside `node` and the derived `needs_attention`.
pub struct Status {
    /// The three layers of every plugin, of `config.toml` and of each file of standing
    /// instructions, and recent registrations.
    ///
    /// A unit of the node's own intent has two layers: what is registered is what is read.
    pub development: DevelopmentStatus,
    /// This host and what it executes.
    pub node: Node,
}

/// This host: its build, its home, and what it executes.
#[derive(Serialize)]
pub struct Node {
    /// The build running; in JSON its fields sit directly in `node`.
    #[serde(flatten)]
    pub build: HostBuild,
    /// The Enco home directory this host runs from.
    pub home: PathBuf,
    /// Execution state from the kernel, such as safe mode, Sessions and the Scheduler; in JSON
    /// its fields sit directly in `node`.
    #[serde(flatten)]
    pub execution: enco_kernel::Status,
    /// How this node's link stands with each other member of the Space right now, and what
    /// each one it is connected with said of itself.
    ///
    /// In JSON, `links` and `reports` sit directly in `node`.
    #[serde(flatten)]
    pub others: OtherNodes,
    /// How this node stands with the relay each member's record declares, by the member that
    /// runs it.
    pub relays: BTreeMap<NodeId, RelayState>,
    /// What this node's record declares that it does not serve now; absent in JSON when it
    /// serves everything.
    #[serde(skip_serializing_if = "Unserved::is_empty")]
    pub unserved: Unserved,
    /// Configured channels, such as Telegram, with their health and recent delivery failures.
    pub channels: Vec<ChannelStatus>,
    /// The secrets this node keeps and reads; never their values.
    pub secrets: Secrets,
    /// The variables registered for the processes Enco starts, each as a process is given it,
    /// in name order; never a secret's value.
    pub environment: Vec<enco_kernel::Variable>,
    /// Why the control plane takes no command from this node now, read against `others.links()`.
    #[serde(skip)]
    unavailable: Option<Unavailable>,
}

/// The host's build: its release version and the commit it was built from.
#[derive(Debug, Clone, Serialize)]
pub struct HostBuild {
    /// Release version of the host, such as `0.1.0`.
    pub version: String,
    /// Git commit the host was built from; a build with uncommitted edits shows the same commit.
    pub revision: String,
}

impl Node {
    /// Why the control plane takes no command from this node now, when it does not.
    ///
    /// Read from the store's control plane against the link states in `others`, so it agrees
    /// with how the status lists each node.
    pub fn unavailable(&self) -> Option<&Unavailable> {
        self.unavailable.as_ref()
    }
}

/// Why reading [`Status`] failed; each source keeps its own error code.
#[derive(Debug, thiserror::Error)]
pub enum StatusError {
    /// Reading the home or the registry failed.
    #[error(transparent)]
    Development(#[from] Box<Failed>),
    /// Reading the kernel's execution facts or a channel's state failed.
    #[error(transparent)]
    Kernel(#[from] KernelError),
}

impl StatusError {
    /// Stable error code for tool and protocol responses.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Development(failed) => failed.code(),
            Self::Kernel(_) => enco_core::code::TOOL_FAILED,
        }
    }
}

/// This node in a few lines, as a channel's `/status` shows it in a private conversation.
///
/// The lines are its build, then each situation in what it executes and in whether the control
/// plane takes its commands. It holds the build and the store, and takes the kernel's execution
/// facts when the lines are written. No other node is asked, so the lines say nothing of what
/// the others run.
///
/// It also says where a Session is that another node holds, and why an input for it waits here, in
/// every conversation and on the command line.
#[derive(Clone)]
pub struct NodeOverview {
    build: HostBuild,
    store: Arc<SqliteStore>,
}

impl NodeOverview {
    /// The overview of the host built as `build`, whose store is `store`.
    pub fn new(build: HostBuild, store: Arc<SqliteStore>) -> Self {
        Self { build, store }
    }
}

impl Status {
    /// Read this node's complete state: what each connected node says of itself, then the home
    /// against the registry, what the kernel executes, relays and channels.
    ///
    /// The relays are how this node stands with each relay the members' records declare, and
    /// what of its own record it does not serve.
    ///
    /// Every connected node is asked first, and each has [`REPORT_WAIT`] to answer. Without
    /// `channels` the status lists none.
    pub async fn read(
        build: &HostBuild,
        home: &Path,
        development: &Development,
        kernel: &Kernel,
        store: &SqliteStore,
        channels: Option<&ChannelSupervisor>,
    ) -> Result<Self, StatusError> {
        // The other nodes are asked first, which may take a while: this node reads its own facts
        // after they answered, so a registration accepted meanwhile is in what the page shows of
        // this node too. A node may still be ahead of this one when this one has applied less.
        let others = OtherNodes::observe(store).await;
        let (development, view) = development.status(kernel.registry()).await?;
        let execution = kernel.status().await?;
        let unavailable = store
            .unavailable_with(others.links())
            .map_err(KernelError::from)?;
        let own = execution
            .control_plane
            .members
            .iter()
            .find(|member| member.node == execution.node)
            .ok_or_else(|| StoreError::backend("this node is not among the members of its Space"))
            .map_err(KernelError::from)?;
        let unserved = store.unserved(own);
        let channels = match channels {
            Some(channels) => channels.status().await?,
            None => Vec::new(),
        };
        Ok(Self {
            development,
            node: Node {
                build: build.clone(),
                home: home.to_path_buf(),
                execution,
                others,
                relays: store.relays(),
                unserved,
                channels,
                secrets: Secrets::read(&view),
                environment: view.variables(),
                unavailable,
            },
        })
    }

    /// Every situation that needs attention now, each with its next steps.
    ///
    /// Situations are derived from the complete value, never cached or appended by callers.
    pub fn attention(&self) -> Vec<Attention<'_>> {
        attention::attention(self)
    }
}

impl Serialize for Status {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            #[serde(flatten)]
            development: &'a DevelopmentStatus,
            node: &'a Node,
            needs_attention: Vec<Attention<'a>>,
        }
        View {
            development: &self.development,
            node: &self.node,
            needs_attention: self.attention(),
        }
        .serialize(serializer)
    }
}
