//! The `self_status` tool: its declaration, its handler, and the one-shot binder that connects it
//! to the running kernel and channels after construction.
use super::{Host, Status};
use crate::{
    BackgroundCommands, FullNodeStore,
    channel::ChannelSupervisor,
    development::{Development, STATUS},
};
use async_trait::async_trait;
use enco_core::{Effect, Failure, InputSchema, NativeCode, Outcome, ToolSpec, code};
use enco_kernel::{CallContext, Kernel, RECENT_REGISTRATIONS, Tool};
use serde::Serialize;
use serde_json::{Map, Value};
use std::sync::{Arc, OnceLock, Weak};

/// The declaration of `self_status`, available before its handler is bound.
pub fn self_status_spec() -> ToolSpec {
    ToolSpec {
        name: STATUS.into(),
        description: format!(
            r#"Show Enco's state now. First comes what needs attention, each item with what to do next. A table then shows config.toml, every plugin, every file of standing instructions and the paths under node/ in three layers: running (what runs now), registered (what was last registered for it) and home (its files in the Enco home). The paths under node/, which are this node's own, are always read as registered. The standing instructions in effect are those of the registration this node has caught up with, so their running layer differs from the registered one only while the node stays behind the latest registration. Running and registered name the registration that last changed the code, settings or text, or say factory code, which ships with a host, and whether it is this host's; after the owner changes hosts, a plugin keeps running another host's factory code until it can move to this host's. The latest {RECENT_REGISTRATIONS} registrations, the control plane, the secrets, the environment, Sessions, the commands that go on in the background, each with its id and the file its output goes to, and channels follow. A registration is one accepted change. The control plane accepts registrations and gives root Sessions their names; its section shows whether it runs, the latest registration, the registration this node has caught up with, and the Space's nodes. Each node's line gives its name, which is what `nodes` in config.toml takes, and its machine: the system, the processor architecture, the cores and the memory; another node's line also gives how this node is connected with it and the registration it says it is at. A line says when a node is often offline, and when it only votes: such a node runs nothing, and `nodes` does not take its name. After the lines comes who votes: more than half of those have to be in contact for the control plane to decide anything. Each node moves to a new registration by itself. Every status asks each connected node about itself. If one says that its control plane stopped, that it could not move to the latest registration, or that something there does not run as registered, that is among what needs attention. Lines quoted there from that node's own status keep its words: in them "this node" and "this host" mean that node. For a node that is not connected, or that gives no answer, its machine and what it runs are not known: its line says so, and what needs attention there is not listed. Commands in the background on this node are running now. Those on another node are listed until this node hears that they ended, so one there may have ended already. Configuration names secrets, never their values: the secrets section lists each secret's name, whether it is kept for the whole Space or this node only, its version, the nodes that can open it and what here reads it, and each secret something here reads that is not open on this node. Only the owner sets secrets, with `enco secret set`; what reads one works once it is set, without a registration. The environment section lists the variables registered under [env], in config.toml for every node and in node/config.toml for this node alone, whose entries win, each with the file that registers it; the shell's commands and plugin builds get them on top of what Enco itself runs with and of ENCO_HOME, which is the Enco home. Reading status builds and changes nothing."#
        ),
        input_schema: InputSchema::empty(),
        effect: Effect::ReadOnly,
    }
}

/// The arguments of `self_status`, which takes none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StatusArguments {}

/// What the tool reads that starts after it: the kernel owns its tools, and the channels hold
/// the kernel, so the tool holds both weakly.
struct Bound {
    kernel: Weak<Kernel>,
    channels: Weak<ChannelSupervisor>,
}

impl Bound {
    /// The kernel and the channels, while both still run.
    fn running(&self) -> Option<(Arc<Kernel>, Arc<ChannelSupervisor>)> {
        Some((self.kernel.upgrade()?, self.channels.upgrade()?))
    }
}

/// The `self_status` tool handler, sharing [`Status::read`] with the CLI daemon.
pub struct StatusTool {
    host: Host,
    development: Arc<Development>,
    store: Arc<FullNodeStore>,
    background: Arc<BackgroundCommands>,
    bound: OnceLock<Bound>,
}

/// One-shot token that binds a [`StatusTool`] to the started kernel and its channels.
#[must_use]
pub struct StatusBinder(Arc<StatusTool>);

impl StatusTool {
    /// Construct the tool handler before the kernel starts, returning its one-shot binder.
    pub fn new(
        host: Host,
        development: Arc<Development>,
        store: Arc<FullNodeStore>,
        background: Arc<BackgroundCommands>,
    ) -> (Arc<Self>, StatusBinder) {
        let tool = Arc::new(Self {
            host,
            development,
            store,
            background,
            bound: OnceLock::new(),
        });
        let binder = StatusBinder(tool.clone());
        (tool, binder)
    }
}

impl StatusBinder {
    /// Connect the tool to the started `kernel` and to the `channels` that run on it.
    pub fn bind(self, kernel: &Arc<Kernel>, channels: &Arc<ChannelSupervisor>) {
        let bound = Bound {
            kernel: Arc::downgrade(kernel),
            channels: Arc::downgrade(channels),
        };
        // Nothing else sets it, and binding consumes the only token.
        let _ = self.0.bound.set(bound);
    }
}

#[async_trait]
impl Tool for StatusTool {
    fn code(&self) -> NativeCode {
        crate::tools::code()
    }

    fn spec(&self) -> ToolSpec {
        self_status_spec()
    }

    fn uses_machine(&self) -> bool {
        true
    }

    async fn call(&self, ctx: CallContext, _arguments: Map<String, Value>) -> Outcome {
        let Some((kernel, channels)) = self.bound.get().and_then(Bound::running) else {
            return Outcome::Failed {
                failure: Failure {
                    code: code::TOOL_FAILED.into(),
                    message: "Enco is not running".into(),
                    retryable: false,
                },
            };
        };
        match Status::read(
            &self.host,
            &self.development,
            &kernel,
            &self.store,
            &self.background,
            Some(&channels),
        )
        .await
        {
            Ok(status) => Outcome::ok(status.document(ctx.node.as_ref())),
            Err(error) => Outcome::Failed {
                failure: Failure {
                    code: error.code().into(),
                    message: error.to_string(),
                    retryable: false,
                },
            },
        }
    }
}
