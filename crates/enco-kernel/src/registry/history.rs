//! Registration rows are interpreted once, beside the facts that give them meaning.
use super::*;

/// One path's accepted change, named at the registration where it happened.
#[derive(Clone)]
pub enum UnitChange {
    /// An accepted plugin change under its name at this registration.
    Plugin {
        /// Name at the time of the change.
        name: PluginName,
        /// What changed for this plugin.
        change: PluginChangeKind,
    },
    /// Configuration sections changed under their declared ownership; the registration that
    /// changes them is the configuration's identity.
    Configuration {
        /// Changed sections at the granularity declared by their owners.
        sections: Vec<String>,
    },
    /// A file of standing instructions was given a text, or removed.
    Instructions {
        /// Which file changed: the owner's, or a profile's.
        file: InstructionsFile,
        /// What the registration did to it.
        change: InstructionsChangeKind,
    },
}

/// What a registration did to one file of standing instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstructionsChangeKind {
    /// It registered a text for the file, the first or in place of another.
    Text,
    /// It removed the file's registered text.
    Removed,
}

/// Accepted changes to one plugin; each variant carries only its own facts.
#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PluginChangeKind {
    /// A previously unnamed plugin acquired a name.
    Created,
    /// The accepted name changed while retaining the plugin.
    Renamed {
        /// Name before this registration.
        from: PluginName,
    },
    /// The accepted name was removed.
    Removed,
    /// Source selected new code.
    Code {
        /// Selected code and how it stands now.
        selected: Box<SelectedCode>,
    },
    /// The host's factory code was selected.
    Factory {
        /// Selected code and how it stands now.
        selected: Box<SelectedCode>,
    },
    /// New settings were paired with existing code.
    Settings {
        /// Selected code and how it stands now.
        selected: Box<SelectedCode>,
    },
}

/// Code a registration selected, as it stands now on this node.
///
/// It stands as the reference the registration wrote while its plugin runs it, else as
/// following it writes on this host.
#[derive(Clone, serde::Serialize)]
pub struct SelectedCode {
    /// Its standing on this node, absent for factory code, which is never on trial.
    pub health: Option<Health>,
    /// Whether its plugin still runs it; a trial generation that does not was never promoted.
    pub active: bool,
}

impl UnitChange {
    /// The public path used by history, status and rewind.
    pub fn path(&self) -> IntentPath {
        match self {
            Self::Plugin { name, .. } => IntentPath::Plugin(name.clone()),
            Self::Configuration { .. } => IntentPath::Configuration,
            Self::Instructions { file, .. } => IntentPath::Instructions(file.clone()),
        }
    }
}

impl PluginChangeKind {
    /// Code selected by this change, including factory code it followed.
    pub fn selected(&self) -> Option<&SelectedCode> {
        match self {
            Self::Code { selected } | Self::Factory { selected } | Self::Settings { selected } => {
                Some(selected)
            }
            Self::Created | Self::Renamed { .. } | Self::Removed => None,
        }
    }
}

impl serde::Serialize for UnitChange {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(serde::Serialize)]
        #[serde(untagged)]
        enum View<'a> {
            Plugin {
                name: &'a PluginName,
                #[serde(flatten)]
                change: &'a PluginChangeKind,
            },
            Configuration {
                kind: &'static str,
                sections: &'a [String],
            },
            Instructions {
                kind: &'static str,
                file: &'a InstructionsFile,
                change: InstructionsChangeKind,
            },
        }
        match self {
            Self::Plugin { name, change } => View::Plugin { name, change },
            Self::Configuration { sections } => View::Configuration {
                kind: "configuration",
                sections,
            },
            Self::Instructions { file, change } => View::Instructions {
                kind: "instructions",
                file,
                change: *change,
            },
        }
        .serialize(serializer)
    }
}

/// The Session an Agent registered from, as this node knows it.
///
/// A registration records the Session's identity, which is a fact of the node the Session runs
/// on: a node that has no such Session knows no name for it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct InitiatingSession {
    /// The Session's identity, as the registration records it.
    pub id: SessionId,
    /// Its name on this node; absent when this node has no such Session.
    pub name: Option<SessionName>,
}

/// A bounded description of one accepted registration, without unrelated history.
#[derive(serde::Serialize)]
pub struct RegistrationDetails<S = InitiatingSession> {
    /// Accepted position in the registration history.
    pub id: RegistrationId,
    /// Preceding position, absent for the first registration.
    pub previous: Option<RegistrationId>,
    /// Caller and their explanation.
    pub initiator: Initiator<S>,
    /// Observation time, used only for presentation.
    pub created_at: DateTime<Utc>,
    /// Typed changes derived from the accepted rows.
    pub changes: Vec<UnitChange>,
}

impl Registry {
    /// Read accepted changes newest first, stopping before the supplied cursor.
    pub async fn history(
        &self,
        before: Option<RegistrationId>,
        limit: usize,
    ) -> Result<Vec<RegistrationDetails>, RegistryError> {
        let entries =
            self.state
                .lock()
                .await
                .registration_history(before, limit, &self.deps.owners)?;
        self.resolve_history(entries).await
    }

    /// Read one accepted registration by identity.
    pub async fn registration(
        &self,
        id: RegistrationId,
    ) -> Result<RegistrationDetails, RegistryError> {
        let state = self.state.lock().await;
        let record = state
            .intent
            .registrations
            .get(&id)
            .ok_or_else(|| state.unknown_registration(id))?;
        let entry = state.registration_details(record, &self.deps.owners)?;
        drop(state);
        entry.resolve(self.deps.store.as_ref()).await
    }

    pub(super) async fn resolve_history(
        &self,
        entries: Vec<RegistrationDetails<SessionId>>,
    ) -> Result<Vec<RegistrationDetails>, RegistryError> {
        let mut resolved = Vec::with_capacity(entries.len());
        for entry in entries {
            resolved.push(entry.resolve(self.deps.store.as_ref()).await?);
        }
        Ok(resolved)
    }
}

impl RegistrationDetails<SessionId> {
    async fn resolve(self, store: &dyn Store) -> Result<RegistrationDetails, RegistryError> {
        let initiator = match self.initiator {
            Initiator::Owner { reason } => Initiator::Owner { reason },
            Initiator::Host => Initiator::Host,
            Initiator::Agent {
                session,
                call,
                reason,
            } => Initiator::Agent {
                session: InitiatingSession {
                    id: session,
                    name: store.session(session).await?.map(|record| record.name),
                },
                call,
                reason,
            },
        };
        Ok(RegistrationDetails {
            id: self.id,
            previous: self.previous,
            initiator,
            created_at: self.created_at,
            changes: self.changes,
        })
    }
}

impl State {
    pub(super) fn registration_history(
        &self,
        before: Option<RegistrationId>,
        limit: usize,
        owners: &[TableOwner],
    ) -> Result<Vec<RegistrationDetails<SessionId>>, RegistryError> {
        self.intent
            .registrations
            .range((
                std::ops::Bound::Unbounded,
                before.map_or(std::ops::Bound::Unbounded, std::ops::Bound::Excluded),
            ))
            .rev()
            .take(limit)
            .map(|(_, record)| self.registration_details(record, owners))
            .collect()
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
    ) -> Result<RegistrationDetails<SessionId>, RegistryError> {
        let configuration = self.intent.configurations.get(&record.id);
        let instructions = self.intent.instructions.get(&record.id);
        Ok(RegistrationDetails {
            id: record.id,
            previous: self.previous_registration(record.id),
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
            changes.push(UnitChange::Configuration {
                sections: configuration::changed_sections(before, &configuration.document, owners),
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
        Ok(
            match CodeIntent::chosen(brought.map(|record| &record.origin)) {
                Some(CodeIntent::Directory { .. }) => PluginChangeKind::Code { selected },
                Some(CodeIntent::Factory) => PluginChangeKind::Factory { selected },
                None => PluginChangeKind::Settings { selected },
            },
        )
    }
}
