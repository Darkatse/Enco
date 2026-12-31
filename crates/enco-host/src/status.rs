//! Enco's state as `self_status` and `enco status` report it, what in it needs attention, what
//! to do next, and the operational documents rendered from those facts.
mod attention;
mod member;
mod next;
mod render;
mod report;
mod secrets;
mod situation;
mod tool;
mod witness;
use crate::{
    BackgroundCommands, FullNodeStore, OngoingBackgroundCommand,
    channel::{ChannelStatus, ChannelSupervisor},
    development::{Development, DevelopmentStatus, Failed},
};
pub(crate) use attention::Runs;
use enco_kernel::{Kernel, KernelError};
pub use member::{ControlPlaneView, Host, MemberStatus, SpaceView};
pub use next::{CallStep, FixTarget, Invocation, OwnerAction, Step, Steps, SuggestedArguments};
pub(crate) use next::{Repair, control_plane_steps, repair};
pub(crate) use render::interrupted_document;
pub use render::{OwnerAt, Waiting, registration_document, removal_document};
pub use report::{Asked, REPORT_WAIT, Report, RunsReport, StaysBehind, give_reports};
pub use secrets::{KeptSecret, MissingSecret, SecretUser, Secrets};
use serde::{Serialize, Serializer};
pub use situation::{Attention, AttentionKind, Divergence, GenerationFailure, Said, StopCause};
use std::sync::Arc;
pub use tool::{StatusArguments, StatusBinder, StatusTool, self_status_spec};
pub use witness::WitnessStatus;

/// The state of a full node now, as `self_status` and `enco status` report it.
///
/// [`Status::read`] assembles this value, for the tool and the CLI alike. In JSON, the
/// development facts sit at the top level, beside `node` and the derived `needs_attention`.
pub struct Status {
    /// The three layers of every plugin, of `config.toml` and of each file of standing
    /// instructions, and recent registrations.
    ///
    /// A unit of the node's own intent has two layers: what is registered is what is read.
    pub development: DevelopmentStatus,
    /// This node: what every member's status says, and what runs here.
    pub node: Node,
}

/// This node: what every member's status says, and what runs here.
#[derive(Serialize)]
pub struct Node {
    /// This host, the Space as this node sees it, and what the other members said of themselves; in
    /// JSON its fields sit directly in `node`.
    #[serde(flatten)]
    pub member: MemberStatus,
    /// Execution state from the kernel, such as safe mode, Sessions and the Scheduler; in JSON
    /// its fields sit directly in `node`.
    #[serde(flatten)]
    pub execution: enco_kernel::Status,
    /// The commands in the background that have not ended yet, in the order they were started.
    ///
    /// They are those that run here, and those on other nodes that this one has not heard the end
    /// of.
    pub background_commands: Vec<OngoingBackgroundCommand>,
    /// Configured channels, such as Telegram, with their health and recent delivery failures.
    pub channels: Vec<ChannelStatus>,
    /// The secrets this node keeps and reads; never their values.
    pub secrets: Secrets,
    /// The variables registered for the processes Enco starts, each as a process is given it,
    /// in name order; never a secret's value.
    pub environment: Vec<enco_core::Variable>,
}

/// The host's build: its release version and the commit it was built from.
#[derive(Debug, Clone, Serialize)]
pub struct HostBuild {
    /// Release version of the host, such as `0.1.0`.
    pub version: String,
    /// Git commit the host was built from; a build with uncommitted edits shows the same commit.
    pub revision: String,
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

/// What a channel and the command line show of this node beside a Session.
///
/// In a private conversation, `/status` shows the node in a few lines: its build, then each
/// situation in what it executes and in whether the control plane takes its commands. No other node
/// is asked, so the lines say nothing of what the others run.
///
/// Everywhere it says where a Session is that another node holds, which of its commands go on in the
/// background, and why an input or a halt waits here. To the owner it also says which Sessions this
/// node can take over, and what came of that.
#[derive(Clone)]
pub struct NodeOverview {
    build: HostBuild,
    kernel: Arc<Kernel>,
    store: Arc<FullNodeStore>,
    background: Arc<BackgroundCommands>,
}

impl NodeOverview {
    /// The overview of the host built as `build`, where `kernel` runs over `store` and `background`
    /// has the commands that go on.
    pub fn new(
        build: HostBuild,
        kernel: Arc<Kernel>,
        store: Arc<FullNodeStore>,
        background: Arc<BackgroundCommands>,
    ) -> Self {
        Self {
            build,
            kernel,
            store,
            background,
        }
    }
}

impl Status {
    /// Read this node's complete state, and what each connected node says of itself.
    ///
    /// The relays are how this node stands with each relay the members' records declare, and
    /// what of its own record it does not serve.
    ///
    /// Every connected node is asked first, and each has [`REPORT_WAIT`] to answer. Without
    /// `channels` the status lists none.
    pub async fn read(
        host: &Host,
        development: &Development,
        kernel: &Kernel,
        store: &FullNodeStore,
        background: &BackgroundCommands,
        channels: Option<&ChannelSupervisor>,
    ) -> Result<Self, StatusError> {
        // The other nodes are asked first, which may take a while: this node reads its own facts
        // after they answered, so a registration accepted meanwhile is in what the page shows of
        // this node too. A node may still be ahead of this one when this one has applied less.
        let (links, reports) = report::ask_all(store.space()).await;
        let (development, view) = development.status(kernel.registry()).await?;
        let execution = kernel.status().await?;
        let background_commands = background.ongoing(None).await?;
        let space = SpaceView::with_links(store.space(), links)
            .await
            .map_err(KernelError::from)?;
        let channels = match channels {
            Some(channels) => channels.status().await?,
            None => Vec::new(),
        };
        Ok(Self {
            development,
            node: Node {
                member: MemberStatus {
                    host: host.clone(),
                    space,
                    reports,
                },
                execution,
                background_commands,
                channels,
                secrets: Secrets::read(&view),
                environment: view.variables(),
            },
        })
    }

    /// Every situation that needs attention now, each with its next steps.
    ///
    /// Situations are derived from the complete value, never cached or appended by callers.
    pub fn attention(&self) -> Vec<Attention<'_>> {
        attention::of_full_node(self)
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
