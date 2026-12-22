//! Registration rows are interpreted once, beside the facts that give them meaning.
//!
//! The history holds the registrations of both scopes in one order: the Space's by their
//! numbers, and each of the node's own after the Space registration the node had followed
//! through when it committed it.
use super::*;

/// A bounded description of one accepted registration, without unrelated history.
///
/// `N` is how it names the node that offered it: by the name the Space gives the node, once
/// the member records were read.
#[derive(serde::Serialize)]
pub struct RegistrationDetails<N = NodeName> {
    /// The registration, as it is named.
    pub id: RegistrationRef,
    /// The registration before it in its own scope, absent for the scope's first.
    pub previous: Option<RegistrationRef>,
    /// The node that offered it; one of a node's own registrations is that node's.
    pub node: N,
    /// Caller and their explanation.
    pub initiator: Initiator,
    /// Observation time, used only for presentation.
    pub created_at: DateTime<Utc>,
    /// Typed changes derived from the accepted rows.
    pub changes: Vec<UnitChange>,
}

/// Where a registration stands in the one order of both scopes.
///
/// A Space registration stands by its number, whether or not this node has followed through
/// it. One of the node's own stands after the Space registration the node had followed
/// through when it committed it, by its own number.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Position {
    followed: Option<RegistrationId>,
    own: u64,
}

impl Position {
    fn of_space(registration: RegistrationId) -> Self {
        Self {
            followed: Some(registration),
            own: 0,
        }
    }

    fn of_node(registration: &NodeRegistration) -> Self {
        Self {
            followed: registration.followed,
            own: registration.id.number,
        }
    }
}

impl Registry {
    /// Read the accepted changes of both scopes newest first, stopping before the supplied
    /// cursor.
    pub async fn history(
        &self,
        before: Option<&RegistrationRef>,
        limit: usize,
    ) -> Result<Vec<RegistrationDetails>, RegistryError> {
        let entries = self
            .read()
            .await?
            .history(before, limit, &self.deps.owners)?;
        self.named(entries).await
    }

    /// Read one accepted registration of either scope.
    pub async fn registration(
        &self,
        id: &RegistrationRef,
    ) -> Result<RegistrationDetails, RegistryError> {
        let state = self.read().await?;
        let entry = match id {
            RegistrationRef::Space(id) => {
                let record = state
                    .intent
                    .registrations
                    .get(id)
                    .ok_or_else(|| state.unknown_registration(*id))?;
                state.registration_details(record, &self.deps.owners)?
            }
            RegistrationRef::Node(named) => {
                state.node_registration_details(state.node_registration(named)?)
            }
        };
        drop(state);
        entry.named(&self.node_names().await?)
    }

    /// `entries` with each node named as the Space names it.
    pub(super) async fn named(
        &self,
        entries: Vec<RegistrationDetails<NodeId>>,
    ) -> Result<Vec<RegistrationDetails>, RegistryError> {
        let names = self.node_names().await?;
        entries
            .into_iter()
            .map(|entry| entry.named(&names))
            .collect()
    }

    /// The name the Space's records give each node, as [`node_names`] reads them.
    pub(super) async fn node_names(&self) -> Result<BTreeMap<NodeId, NodeName>, RegistryError> {
        Ok(node_names(self.deps.store.control_plane().await?))
    }
}

/// The name the records of `control` give each node that is or was a member.
pub(super) fn node_names(control: ControlPlane) -> BTreeMap<NodeId, NodeName> {
    let members = control.members.into_iter();
    let removed = control.removed.into_iter();
    members
        .map(|member| (member.node, member.name))
        .chain(removed.map(|removed| (removed.node, removed.name)))
        .collect()
}

impl RegistrationDetails<NodeId> {
    /// The description with its node named as `names` name it.
    ///
    /// Only a member offers a registration, and the Space keeps its record also once it was
    /// removed, so a node without a name is a fault of the store.
    pub(super) fn named(
        self,
        names: &BTreeMap<NodeId, NodeName>,
    ) -> Result<RegistrationDetails, RegistryError> {
        let node = names.get(&self.node).cloned().ok_or_else(|| {
            RegistryError::Intent(format!(
                "registration {} was offered by node {}, which the Space has no record of",
                self.id, self.node
            ))
        })?;
        Ok(RegistrationDetails {
            id: self.id,
            previous: self.previous,
            node,
            initiator: self.initiator,
            created_at: self.created_at,
            changes: self.changes,
        })
    }
}

impl State {
    /// At most `limit` registrations of both scopes, newest first as this node committed them,
    /// stopping before `before`.
    pub(super) fn history(
        &self,
        before: Option<&RegistrationRef>,
        limit: usize,
        owners: &[TableOwner],
    ) -> Result<Vec<RegistrationDetails<NodeId>>, RegistryError> {
        let before = match before {
            Some(RegistrationRef::Space(id)) => Some(Position::of_space(*id)),
            Some(RegistrationRef::Node(named)) => {
                Some(Position::of_node(self.node_registration(named)?))
            }
            None => None,
        };
        let earlier = |position: &Position| before.is_none_or(|before| *position < before);
        let mut space = self
            .intent
            .registrations
            .values()
            .rev()
            .map(|record| (Position::of_space(record.id), record))
            .filter(|(position, _)| earlier(position))
            .peekable();
        let mut node = self
            .node_intent
            .registrations
            .values()
            .rev()
            .map(|registration| (Position::of_node(registration), registration))
            .filter(|(position, _)| earlier(position))
            .peekable();
        let mut entries = Vec::new();
        while entries.len() < limit {
            let own_is_later = match (space.peek(), node.peek()) {
                (Some((space, _)), Some((node, _))) => node > space,
                (None, Some(_)) => true,
                (Some(_), None) => false,
                (None, None) => break,
            };
            let entry = if own_is_later {
                node.next()
                    .map(|(_, registration)| self.node_registration_details(registration))
            } else {
                space
                    .next()
                    .map(|(_, record)| self.registration_details(record, owners))
                    .transpose()?
            };
            entries.extend(entry);
        }
        Ok(entries)
    }

    /// One of this node's own registrations, described as the history shows it.
    fn node_registration_details(
        &self,
        registration: &NodeRegistration,
    ) -> RegistrationDetails<NodeId> {
        let previous = self
            .node_intent
            .registrations
            .range(..registration.id)
            .next_back()
            .map(|(id, _)| self.node_reference(*id).into());
        RegistrationDetails {
            id: self.node_reference(registration.id).into(),
            previous,
            node: registration.id.node,
            initiator: registration.initiator.clone(),
            created_at: registration.created_at,
            changes: self.node_changes(registration),
        }
    }

    pub(super) fn unknown_registration(&self, registration: RegistrationId) -> RegistryError {
        match self.intent.registrations.last_key_value() {
            Some((latest, _)) => RegistryError::UnknownRegistration {
                registration,
                latest: *latest,
            },
            None => RegistryError::NoRegistrations,
        }
    }

    fn registration_details(
        &self,
        record: &RegistrationRecord,
        owners: &[TableOwner],
    ) -> Result<RegistrationDetails<NodeId>, RegistryError> {
        let configuration = self.intent.configurations.get(&record.id);
        let instructions = self.intent.instructions.get(&record.id);
        Ok(RegistrationDetails {
            id: record.id.into(),
            previous: self.previous_registration(record.id).map(Into::into),
            node: record.node,
            initiator: record.initiator.clone(),
            created_at: record.created_at,
            changes: self.registration_changes(record, &[], configuration, instructions, owners)?,
        })
    }

    fn previous_registration(&self, id: RegistrationId) -> Option<RegistrationId> {
        self.intent
            .registrations
            .range(..id)
            .next_back()
            .map(|(id, _)| *id)
    }

    /// Used before committing a candidate and when reading it later; no summary is persisted.
    ///
    /// `configuration` and `instructions` are those the registration brought, if any.
    pub(super) fn registration_changes(
        &self,
        record: &RegistrationRecord,
        pending: &[GenerationRecord],
        configuration: Option<&ConfigGeneration>,
        instructions: Option<&InstructionsChanges>,
        owners: &[TableOwner],
    ) -> Result<Vec<UnitChange>, RegistryError> {
        let previous = self.previous_registration(record.id);
        let before = previous
            .map(|id| self.registered_names_at(Some(id)))
            .unwrap_or_default();
        let name_before = |id| {
            before
                .iter()
                .find(|(_, existing)| **existing == id)
                .map(|(name, _)| name.clone())
        };
        // A candidate is not in the history yet, and everything it selects becomes active.
        let candidate = !self.intent.registrations.contains_key(&record.id);
        let mut changes = Vec::new();
        for (id, row) in &record.names {
            match (&row.name, name_before(*id)) {
                (Some(name), None) => changes.push(UnitChange::Plugin {
                    name: name.clone(),
                    change: PluginChangeKind::Created,
                }),
                (Some(name), Some(from)) if *name != from => changes.push(UnitChange::Plugin {
                    name: name.clone(),
                    change: PluginChangeKind::Renamed { from },
                }),
                (None, Some(name)) => changes.push(UnitChange::Plugin {
                    name,
                    change: PluginChangeKind::Removed,
                }),
                (Some(_), Some(_)) => {
                    return Err(RegistryError::Intent(format!(
                        "registration {} names identity {id} as it was named",
                        record.id
                    )));
                }
                (None, None) => {
                    return Err(RegistryError::Intent(format!(
                        "registration {} removes unnamed identity {id}",
                        record.id
                    )));
                }
            }
        }
        for (id, registered) in &record.code {
            let name = record
                .names
                .get(id)
                .and_then(|row| row.name.clone())
                .or_else(|| name_before(*id))
                .ok_or_else(|| {
                    RegistryError::Intent(format!(
                        "registration {} selects code for unnamed identity {id}",
                        record.id
                    ))
                })?;
            let change = self.code_change(record, *id, *registered, pending, candidate)?;
            changes.push(UnitChange::Plugin { name, change });
        }
        if let Some(configuration) = configuration {
            let before = previous
                .and_then(|id| self.registered_config_at(Some(id)))
                .map(|config| &config.document);
            let tables: Vec<_> = configuration::tables(owners).collect();
            changes.push(UnitChange::Configuration {
                sections: configuration::changed_sections(before, &configuration.document, &tables),
            });
        }
        let instructions = instructions.into_iter().flatten();
        changes.extend(instructions.map(|(file, text)| UnitChange::Instructions {
            file: file.clone(),
            change: match text {
                Some(_) => InstructionsChangeKind::Text,
                None => InstructionsChangeKind::Removed,
            },
        }));
        Ok(changes)
    }

    /// The code a registration that gave `plugin` code selected, as it stands now on this node.
    ///
    /// It is the reference the registration wrote while the plugin still runs it, which may be
    /// on another host's factory code, else the one following it writes here.
    ///
    /// `brought` is as for [`State::resolve`]. The result is absent when the code follows the
    /// host, this host ships no factory code for the plugin, and the plugin does not run it.
    fn selected_here(
        &self,
        plugin: PluginId,
        registration: RegistrationId,
        code: RegisteredCode,
        brought: Option<&GenerationRecord>,
    ) -> Option<PluginActivation> {
        self.node
            .plugins
            .get(&plugin)
            .and_then(|record| record.active)
            .filter(|active| active.registration() == Some(registration))
            .or_else(|| self.resolve(plugin, registration, code, brought))
    }

    /// The change a registration made to the code of `plugin`, with the code as it stands now.
    ///
    /// `pending` holds the generations of a candidate, which is not in the history yet; all it
    /// selects becomes active, and its generations start on trial.
    fn code_change(
        &self,
        record: &RegistrationRecord,
        plugin: PluginId,
        registered: RegisteredCode,
        pending: &[GenerationRecord],
        candidate: bool,
    ) -> Result<PluginChangeKind, RegistryError> {
        let brought = match registered {
            RegisteredCode::Generation => {
                let generation = GenerationId {
                    registration: record.id,
                    plugin,
                };
                Some(
                    pending
                        .iter()
                        .find(|pending| pending.id == generation)
                        .or_else(|| self.intent.generations.get(&generation))
                        .ok_or(RegistryError::UnknownGeneration(generation))?,
                )
            }
            RegisteredCode::Factory => None,
        };
        let here = self
            .selected_here(plugin, record.id, registered, brought)
            .map(|here| CodeRef {
                plugin,
                code: here.code(),
            });
        let active = candidate
            || self
                .node
                .plugins
                .get(&plugin)
                .and_then(|plugin| plugin.active)
                .is_some_and(|active| active.registration() == Some(record.id));
        let health = match (brought, candidate) {
            (Some(_), true) => Some(Health::Trial),
            _ => here.and_then(|here| self.health(here).cloned()),
        };
        let selected = Box::new(SelectedCode { health, active });
        Ok(match RegisteredSource::chosen(record.id, brought) {
            Some(RegisteredSource::Directory { .. }) => PluginChangeKind::Code { selected },
            Some(RegisteredSource::Factory { .. }) => PluginChangeKind::Factory { selected },
            None => PluginChangeKind::Settings { selected },
        })
    }
}
