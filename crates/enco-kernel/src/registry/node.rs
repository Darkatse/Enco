//! This node's own intent: the registrations the node commits by itself, and what they leave
//! registered.
//!
//! The control plane neither holds nor orders them. So the node registers them while the
//! control plane is stopped, and without first catching up with the Space's registrations.
use super::*;
use crate::NodeSettings;

/// One unit of this node's own intent as registered: its content, and the registration that
/// left it so.
#[derive(Debug, Clone, PartialEq)]
pub struct RegisteredNodeUnit<T> {
    /// The registration that last changed the unit.
    pub registration: NodeRegistrationRef,
    /// What the unit holds.
    pub content: T,
}

/// What this node's own registrations leave registered at one point of their history.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RegisteredNodeIntent {
    /// The latest of the node's own registrations included; none before its first.
    pub registration: Option<NodeRegistrationRef>,
    /// `node/config.toml`, when the node registers one.
    pub configuration: Option<RegisteredNodeUnit<NodeConfiguration>>,
    /// `node/AGENTS.md`, when the node registers one.
    pub instructions: Option<RegisteredNodeUnit<Instructions>>,
}

/// One intentional change to this node's own intent; its parts are accepted or rejected
/// together.
pub struct NodeRegistrationRequest {
    /// Caller responsible for this change.
    pub initiator: Initiator,
    /// The node's latest own registration when the request was prepared; none before its first.
    pub base: Option<NodeRegistrationRef>,
    /// What to do to `node/config.toml`.
    pub configuration: NodeChange<NodeConfiguration>,
    /// What to do to `node/AGENTS.md`.
    pub instructions: NodeChange<Instructions>,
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

/// What a registration did to `node/config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "change", content = "sections", rename_all = "snake_case")]
pub enum NodeConfigurationChange {
    /// It registered a configuration in which these sections differ from the one before.
    Sections(Vec<String>),
    /// It removed the node's registered configuration.
    Removed,
}

impl State {
    /// How one of this node's own registrations is named.
    pub(super) fn node_reference(&self, id: NodeRegistrationId) -> NodeRegistrationRef {
        NodeRegistrationRef {
            node: self.node_name.clone(),
            number: id.number,
        }
    }

    /// The latest of this node's own registrations; none before its first.
    pub(super) fn latest_node_registration(&self) -> Option<NodeRegistrationId> {
        self.node_intent.registrations.keys().next_back().copied()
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
        self.node_intent.registrations.get(&id).ok_or_else(|| {
            RegistryError::UnknownNodeRegistration {
                registration: named.clone(),
                latest: self
                    .latest_node_registration()
                    .map(|latest| self.node_reference(latest)),
            }
        })
    }

    /// This node's own registrations up to `at`, or all of them, latest first.
    fn node_registrations_through(
        &self,
        at: Option<NodeRegistrationId>,
    ) -> impl Iterator<Item = &NodeRegistration> {
        let through = at.map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        self.node_intent
            .registrations
            .range((std::ops::Bound::Unbounded, through))
            .rev()
            .map(|(_, registration)| registration)
    }

    /// What this node's own registrations leave registered as of `at`, or of the latest.
    pub(super) fn node_intent_at(&self, at: Option<NodeRegistrationId>) -> RegisteredNodeIntent {
        let through = || self.node_registrations_through(at);
        RegisteredNodeIntent {
            registration: through()
                .next()
                .map(|registration| self.node_reference(registration.id)),
            configuration: held(through(), |registration| &registration.configuration)
                .map(|held| self.registered(held)),
            instructions: held(through(), |registration| &registration.instructions)
                .map(|held| self.registered(held)),
        }
    }

    fn registered<T>(&self, (id, content): (NodeRegistrationId, T)) -> RegisteredNodeUnit<T> {
        RegisteredNodeUnit {
            registration: self.node_reference(id),
            content,
        }
    }

    /// This node's own registered intent as it runs once `admitted` stands.
    ///
    /// `admitted` is not among the registrations yet. Fails when this host cannot interpret the
    /// configuration the node then holds.
    pub(super) fn active_node(
        &self,
        admitted: Option<&NodeRegistration>,
    ) -> Result<ActiveNode, RegistryError> {
        let latest = || {
            admitted
                .into_iter()
                .chain(self.node_registrations_through(None))
        };
        let configuration = held(latest(), |registration| &registration.configuration);
        let settings = match &configuration {
            Some((_, configuration)) => NodeSettings::from_document(&configuration.document)
                .map_err(RegistryError::NodeConfig)?,
            None => NodeSettings::default(),
        };
        Ok(ActiveNode {
            configuration: configuration.map(|(id, _)| id),
            settings,
            instructions: held(latest(), |registration| &registration.instructions)
                .map(|(_, text)| text),
        })
    }

    /// The typed changes one of this node's own registrations makes, read beside the
    /// registrations before it; a candidate is not among the registrations yet.
    pub(super) fn node_changes(&self, registration: &NodeRegistration) -> Vec<UnitChange> {
        let configuration = registration.configuration.left().map(|left| match left {
            Some(configuration) => {
                let earlier = self
                    .node_intent
                    .registrations
                    .range(..registration.id)
                    .rev()
                    .map(|(_, earlier)| earlier);
                let before = held(earlier, |earlier| &earlier.configuration)
                    .map(|(_, before)| before.document);
                NodeConfigurationChange::Sections(configuration::changed_sections(
                    before.as_ref(),
                    &configuration.document,
                    &NodeSettings::TABLES,
                ))
            }
            None => NodeConfigurationChange::Removed,
        });
        let instructions = registration.instructions.left().map(|left| match left {
            Some(_) => InstructionsChangeKind::Text,
            None => InstructionsChangeKind::Removed,
        });
        configuration
            .map(|change| UnitChange::NodeConfiguration { change })
            .into_iter()
            .chain(instructions.map(|change| UnitChange::NodeInstructions { change }))
            .collect()
    }
}

/// What one unit holds after `registrations`, given latest first and read from each by `change`.
///
/// It is the content the latest of them that changed the unit left, with that registration;
/// none when that one removed the unit, or when none changed it.
fn held<'a, T: Clone + 'a>(
    mut registrations: impl Iterator<Item = &'a NodeRegistration>,
    change: impl Fn(&'a NodeRegistration) -> &'a NodeChange<T>,
) -> Option<(NodeRegistrationId, T)> {
    let (id, left) = registrations
        .find_map(|registration| Some((registration.id, change(registration).left()?)))?;
    Some((id, left?.clone()))
}

/// Check one change to this node's own intent, and give the registration that commits it;
/// nothing is written.
///
/// A node's own configuration is admitted by itself: it holds only tables that concern the
/// node alone, so nothing in the Space's intent depends on it. A secret one of its variables
/// names need not be open, as for the Space's.
pub(super) fn admit(
    deps: &RegistryDeps,
    state: &State,
    request: NodeRegistrationRequest,
) -> Result<NodeRegistration, RegistryError> {
    let latest = state.latest_node_registration();
    if request.base != latest.map(|latest| state.node_reference(latest)) {
        return Err(RegistryError::Conflict("node registration".into()));
    }
    if request.configuration.is_unchanged() && request.instructions.is_unchanged() {
        return Err(RegistryError::EmptyRequest);
    }
    if let NodeChange::Content(configuration) = &request.configuration {
        NodeSettings::from_document(&configuration.document)
            .map_err(|error| rejected(Cause::NodeTable(error)))?;
    }
    Ok(NodeRegistration {
        id: NodeRegistrationId {
            node: state.node_id,
            number: latest.map_or(1, |latest| latest.number + 1),
        },
        initiator: request.initiator,
        followed: state.followed_through(),
        configuration: request.configuration,
        instructions: request.instructions,
        created_at: deps.clock.now(),
    })
}

/// Commit a registration admitted on this state; the caller publishes what the node then runs.
pub(super) async fn commit(
    deps: &RegistryDeps,
    state: &mut State,
    registration: NodeRegistration,
) -> Result<NodeRegistered, RegistryError> {
    let registered = NodeRegistered {
        registration: state.node_reference(registration.id),
        initiator: registration.initiator.clone(),
        changes: state.node_changes(&registration),
        unpublished: None,
    };
    deps.store.record_node_registration(&registration).await?;
    state
        .node_intent
        .registrations
        .insert(registration.id, registration);
    Ok(registered)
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
        let at = at
            .map(|named| state.node_registration(named).map(|found| found.id))
            .transpose()?;
        Ok(state.node_intent_at(at))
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
        let registration = admit(&self.deps, &state, request)?;
        let mut registered = commit(&self.deps, &mut state, registration).await?;
        registered.unpublished = self.publish(&mut state).err().map(|error| {
            let registration = &registered.registration;
            tracing::error!(%error, %registration, "node registration committed and not run");
            error.to_string()
        });
        Ok(registered)
    }
}
