//! This node's own intent: the registrations the node commits by itself, and what they leave
//! registered.
//!
//! The control plane neither holds nor orders them. So the node registers them while the
//! control plane is stopped, and without first catching up with the Space's registrations.
use super::*;
use crate::NodeSettings;

/// What this node's own registrations leave registered at one point of their history.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RegisteredNodeIntent {
    /// The latest of the node's own registrations included; none before its first.
    pub registration: Option<NodeRegistrationRef>,
    /// `node/config.toml`, when the node registers one.
    pub configuration: Option<RegisteredUnit<Configuration, NodeRegistrationRef>>,
    /// `node/AGENTS.md`, when the node registers one.
    pub instructions: Option<RegisteredUnit<Instructions, NodeRegistrationRef>>,
}

/// One intentional change to this node's own intent; its parts are accepted or rejected
/// together.
pub struct NodeRegistrationRequest {
    /// Caller responsible for this change.
    pub initiator: Initiator,
    /// The node's latest own registration when the request was prepared; none before its first.
    pub base: Option<NodeRegistrationRef>,
    /// What to do to `node/config.toml`; none leaves it as registered.
    pub configuration: Option<FileChange<Configuration>>,
    /// What to do to `node/AGENTS.md`; none leaves it as registered.
    pub instructions: Option<FileChange<Instructions>>,
}

/// A committed registration of this node's own intent.
#[derive(Debug, serde::Serialize)]
pub struct NodeRegistered {
    /// The registration, as it is named.
    pub registration: NodeRegistrationRef,
    /// Caller responsible for the change.
    pub initiator: Initiator,
    /// The same typed description registration history returns.
    pub changes: Vec<UnitChange>,
    /// Why this node does not run with the registration yet, when what it then runs could not
    /// be published.
    ///
    /// The registration stands: every view published later holds it, and so does the one a
    /// restart builds.
    pub unpublished: Option<String>,
}

/// This node's own registered intent as its Rounds and the processes it starts read it.
#[derive(Clone, Default)]
pub struct ActiveNode {
    /// The registration that left the node's configuration as it is; none while the node
    /// registers no configuration.
    pub configuration: Option<NodeRegistrationId>,
    /// The tables of that configuration; empty while the node registers none.
    pub settings: NodeSettings,
    /// The node instructions, when the node registers them.
    pub instructions: Option<Instructions>,
}

impl ActiveNode {
    /// What the node runs of its own intent once every registration of `history` stands.
    ///
    /// Fails when this host cannot interpret the configuration the node then holds.
    pub(super) fn of(history: &History<NodeRegistration>) -> Result<Self, RegistryError> {
        let latest = history.latest();
        let configuration = history.configuration(latest);
        let settings = match &configuration {
            Some(held) => settings(&held.content)?,
            None => NodeSettings::default(),
        };
        Ok(Self {
            configuration: configuration.map(|held| held.registration),
            settings,
            instructions: history.instructions(latest).map(|held| held.content),
        })
    }
}

/// The tables of a node's own `configuration`; fails when this host does not interpret one.
fn settings(configuration: &Configuration) -> Result<NodeSettings, RegistryError> {
    NodeSettings::from_document(&configuration.document).map_err(|error| {
        rejected(Cause::Table {
            scope: Scope::Node,
            error,
        })
    })
}

impl State {
    /// How one of this node's own registrations is named.
    pub(super) fn node_reference(&self, id: NodeRegistrationId) -> NodeRegistrationRef {
        NodeRegistrationRef {
            node: self.node_name.clone(),
            number: id.number,
        }
    }

    /// What whoever offered `registration`, one of this node's own, is told of it.
    pub(super) fn node_registered(&self, registration: &NodeRegistration) -> NodeRegistered {
        NodeRegistered {
            registration: self.node_reference(registration.id),
            initiator: registration.initiator.clone(),
            changes: self.node_changes(registration),
            unpublished: None,
        }
    }

    /// The registration of this node's own intent that `named` names.
    ///
    /// Fails when it names another node's, which only that node holds, or a number this node
    /// has not counted.
    pub(super) fn node_registration(
        &self,
        named: &NodeRegistrationRef,
    ) -> Result<&NodeRegistration, RegistryError> {
        if named.node != self.node_name {
            return Err(RegistryError::OtherNode {
                registration: named.clone(),
                node: self.node_name.clone(),
            });
        }
        let id = NodeRegistrationId {
            node: self.node_id,
            number: named.number,
        };
        self.node_history.get(id).ok_or_else(|| {
            let latest = self.node_history.latest();
            RegistryError::UnknownRegistration {
                registration: named.clone().into(),
                latest: latest.map(|latest| self.node_reference(latest).into()),
            }
        })
    }

    /// What this node's own registrations leave registered at `at`.
    pub(super) fn node_intent(&self, at: Option<NodeRegistrationId>) -> RegisteredNodeIntent {
        let history = &self.node_history;
        RegisteredNodeIntent {
            registration: at.map(|at| self.node_reference(at)),
            configuration: history.configuration(at).map(|held| self.named(held)),
            instructions: history.instructions(at).map(|held| self.named(held)),
        }
    }

    /// `held` with its registration as it is named.
    fn named<T>(
        &self,
        held: RegisteredUnit<T, NodeRegistrationId>,
    ) -> RegisteredUnit<T, NodeRegistrationRef> {
        RegisteredUnit {
            registration: self.node_reference(held.registration),
            content: held.content,
        }
    }
}

/// Plan the registration `request` makes of this node's own intent, and check it; nothing is
/// written.
///
/// A node's own configuration is admitted by itself: it holds only tables that concern the
/// node alone, so nothing in the Space's intent depends on it. A secret one of its variables
/// names need not be open, as for the Space's.
pub(super) fn plan(
    deps: &RegistryDeps,
    state: &State,
    request: NodeRegistrationRequest,
) -> Result<Arc<NodeRegistration>, RegistryError> {
    let latest = state.node_history.latest();
    if request.base != latest.map(|latest| state.node_reference(latest)) {
        return Err(RegistryError::NotNext);
    }
    if request.configuration.is_none() && request.instructions.is_none() {
        return Err(RegistryFault::EmptyRequest.into());
    }
    if let Some(FileChange::Content(configuration)) = &request.configuration {
        settings(configuration)?;
    }
    Ok(Arc::new(NodeRegistration {
        id: NodeRegistrationId::after(state.node_id, latest),
        initiator: request.initiator,
        followed: state.followed_through(),
        configuration: request.configuration,
        instructions: request.instructions,
        created_at: deps.clock.now(),
    }))
}

/// Commit a registration planned on this state; the caller publishes what the node then runs.
pub(super) async fn commit(
    deps: &RegistryDeps,
    state: &mut State,
    registration: Arc<NodeRegistration>,
) -> Result<NodeRegistered, RegistryError> {
    deps.store.record_node_registration(&registration).await?;
    state.node_history.add(registration.clone());
    Ok(state.node_registered(&registration))
}

impl Registry {
    /// What this node's own registrations leave registered, as of `at` or of the latest.
    ///
    /// It reads this node's facts alone, so it answers while the node has not caught up with
    /// the Space's registrations.
    pub async fn node_intent(
        &self,
        at: Option<&NodeRegistrationRef>,
    ) -> Result<RegisteredNodeIntent, RegistryError> {
        let state = self.state.lock().await;
        let at = match at {
            Some(named) => Some(state.node_registration(named)?.id),
            None => state.node_history.latest(),
        };
        Ok(state.node_intent(at))
    }

    /// The registration of this node's own intent that the tool call `call` made, if it made one.
    pub async fn node_registration_by(&self, call: CallId) -> Option<NodeRegistered> {
        let state = self.state.lock().await;
        let history = &state.node_history;
        let made = history
            .through(history.latest())
            .rev()
            .find(|registration| registration.initiator.call() == Some(call))?;
        Some(state.node_registered(made))
    }

    /// Check one change to this node's own intent, commit it on this node, and publish what
    /// the node then runs.
    ///
    /// The control plane takes no part, so this succeeds while it is stopped and while the node
    /// has not caught up. A committed registration stands: when the view cannot be published
    /// after it, the registration is returned all the same, and says so.
    pub async fn register_node_intent(
        &self,
        request: NodeRegistrationRequest,
    ) -> Result<NodeRegistered, RegistryError> {
        let mut state = self.state.lock().await;
        let registration = plan(&self.deps, &state, request)?;
        let mut registered = commit(&self.deps, &mut state, registration).await?;
        registered.unpublished = self.publish(&mut state).err().map(|error| {
            let registration = &registered.registration;
            tracing::error!(%error, %registration, "node registration committed and not run");
            error.to_string()
        });
        Ok(registered)
    }
}
