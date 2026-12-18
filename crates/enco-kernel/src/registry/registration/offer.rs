//! A prepared registration becomes an offer to the control plane: the record every node holds.
//!
//! It is admitted against what this node would run once it caught up with it.
use super::prepare::{Action, Prepared};
use super::*;
use admission::Admission;

/// A registration ready for the control plane, with what this node gathered preparing it.
pub(in crate::registry) struct Offer {
    /// The command that carries it.
    ///
    /// It is derived from the tool call of an Agent that offers it, so the call's Session finds
    /// the decision after a crash; otherwise it is taken once.
    pub command: CommandId,
    /// What the control plane records when it accepts.
    pub registration: Registration,
    /// The code it activates, loaded while it was prepared.
    pub loaded: BTreeMap<CodeRef, Loaded>,
    /// The typed description registration history gives of it.
    pub changes: Vec<UnitChange>,
    /// Calls which verified its new endpoint uses.
    pub probes: Vec<Probe>,
    /// Configured users of the plugins it changes.
    pub users: Vec<String>,
}

/// A prepared registration as the record every node would hold, with what this node would run
/// once it caught up with it.
///
/// Catching up follows the registration and then aligns, so the probes of its new uses and its
/// admission both read the node as it would be after both.
pub(in crate::registry) struct Candidate {
    /// What the control plane records when it accepts.
    registration: Registration,
    /// The code the registration activates, loaded while it was prepared.
    loaded: BTreeMap<CodeRef, Loaded>,
    /// The code under each name once this node has caught up.
    composition: align::Composition,
    /// Whether each can run then.
    admission: Admission,
}

impl Candidate {
    /// The code that would serve `plugin` once this node has caught up, or why it could not;
    /// absent when nothing would run under the name.
    pub fn serving(&self, plugin: &PluginName) -> Option<Result<(CodeRef, &Loaded), &[Cause]>> {
        let code = *self.composition.get(plugin)?;
        Some(self.admission.get(plugin)?.map(|loaded| (code, loaded)))
    }
}

/// The candidate `prepared` makes on this node as it is now.
///
/// It is offered only while the node's references stay as they are; [`offer()`] checks that.
pub(in crate::registry) fn candidate(
    deps: &RegistryDeps,
    state: &State,
    prepared: &Prepared,
) -> Result<Candidate, RegistryError> {
    if !prepared.plan.expected.matches(state) {
        return Err(RegistryError::Conflict("registration".into()));
    }
    let (registration, loaded) = record(state, prepared, deps.clock.now())?;
    let write = state.follow(&registration)?;
    let mut plugins = state.node.plugins.clone();
    plugins.extend(write.plugins.into_iter().map(|plugin| (plugin.id, plugin)));
    let followed = composition(state, registration.record(), &plugins)?;
    let lookup = |code: &CodeRef| loaded.get(code).or(state.loaded.get(code)).cloned();
    // The declaration is that of the configuration which runs once this is followed: the one
    // it brings, else the one that runs now.
    let composition = align::admit(
        &followed,
        &state.stale(&plugins),
        &state.aligning,
        lookup,
        &prepared.plan.declaration.uses,
        &deps.host_tool_names,
    )
    .unwrap_or(followed);
    let admission = admission::evaluate(
        align::contents(&composition, &state.aligning, lookup),
        &deps.host_tool_names,
    );
    Ok(Candidate {
        registration,
        loaded,
        composition,
        admission,
    })
}

/// Admit `candidate` on this node and stage what it brings.
///
/// The admission compares this node as it is now with what it would run once it caught up.
/// Between it and the moment the node follows the accepted registration the node may change;
/// catching up then writes from what it finds.
pub(in crate::registry) async fn offer(
    deps: &RegistryDeps,
    state: &mut State,
    prepared: Prepared,
    candidate: Candidate,
) -> Result<Offer, RegistryError> {
    if !prepared.plan.expected.matches(state) {
        return Err(RegistryError::Conflict("registration".into()));
    }
    if prepared.plan.configuration.is_some() {
        configuration::check_profiles(deps, &prepared.plan.declaration.kernel).await?;
    }
    let Candidate {
        registration,
        loaded,
        admission,
        ..
    } = candidate;
    let uses = &prepared.plan.declaration.uses;
    let before = admission::evaluate(state.contents(), &deps.host_tool_names);
    let names: Vec<_> = prepared
        .plan
        .plugins
        .values()
        .filter_map(|action| action.name().cloned())
        .collect();
    admission
        .accept_change(&before, &names, uses, &prepared.plan.previous_uses)
        .map_err(RegistryError::Rejected)?;
    let changes = state.registration_changes(
        registration.record(),
        registration.generations(),
        registration.configuration(),
        Some(registration.instructions()),
        &deps.owners,
    )?;
    let users = uses
        .iter()
        .filter(|usage| names.contains(usage.plugin()))
        .map(|usage| usage.user.clone())
        .collect();
    let command = match &registration.record().initiator {
        Initiator::Agent { call, .. } => CommandId::tool_call(*call),
        Initiator::Owner { .. } | Initiator::Host => CommandId::new(),
    };
    stage(deps, state, command, &registration, &prepared).await?;
    Ok(Offer {
        command,
        registration,
        loaded,
        changes,
        probes: prepared.probes,
        users,
    })
}

/// The registration every node records for this change, and the code loaded for it.
///
/// What it registers is a function of the registered intent the change was planned on and of
/// the plan: it says nothing of what runs on this node, which it names only as the one that
/// offers the change. A name is written when the registered one changes.
fn record(
    state: &State,
    prepared: &Prepared,
    created_at: DateTime<Utc>,
) -> Result<(Registration, BTreeMap<CodeRef, Loaded>), RegistryError> {
    let id = prepared.plan.expected.next;
    let mut record = RegistrationRecord {
        id,
        node: state.node_id,
        initiator: prepared.plan.initiator.clone(),
        names: BTreeMap::new(),
        code: BTreeMap::new(),
        created_at,
    };
    let mut generations = Vec::new();
    let mut loaded = BTreeMap::new();
    for (plugin, action) in &prepared.plan.plugins {
        let registered = state
            .registered_name(*plugin, None)
            .and_then(|(_, name)| name.name.as_ref());
        if action.name() != registered {
            let name = action.name().cloned();
            record.names.insert(*plugin, RegisteredName { name });
        }
        let (code, compiled, name) = match action {
            Action::Code {
                name,
                content,
                loaded: compiled,
            } => {
                generations.push(GenerationRecord {
                    id: GenerationId {
                        registration: id,
                        plugin: *plugin,
                    },
                    settings: content.settings.clone(),
                    origin: content.origin.clone(),
                });
                (RegisteredCode::Generation, compiled, name)
            }
            Action::Factory {
                name,
                loaded: compiled,
                ..
            } => (RegisteredCode::Factory, compiled, name),
            Action::Remove | Action::Rename { .. } => continue,
        };
        record.code.insert(*plugin, code);
        let brought = generations
            .last()
            .filter(|generation| generation.id.plugin == *plugin);
        let reference = state
            .resolve(*plugin, id, code, brought)
            .ok_or_else(|| RegistryError::FactoryNotShipped(name.clone()))?;
        loaded.insert(
            CodeRef {
                plugin: *plugin,
                code: reference.code(),
            },
            compiled.as_ref().clone(),
        );
    }
    let configuration = prepared
        .plan
        .configuration
        .as_ref()
        .map(|config| ConfigGeneration {
            registration: id,
            document: config.document.clone(),
            source: config.source,
        });
    let instructions = prepared.plan.instructions.clone();
    // A plugin renamed to the name it has changes nothing, and nothing else may be asked.
    if record.names.is_empty()
        && record.code.is_empty()
        && configuration.is_none()
        && instructions.is_empty()
    {
        return Err(RegistryError::EmptyRequest);
    }
    let registration = Registration::new(record, generations, configuration, instructions)
        .map_err(|error| RegistryError::Intent(error.to_string()))?;
    Ok((registration, loaded))
}

/// The code under each name among `plugins`, this node's references once it has followed the
/// candidate, including removals and renames.
fn composition(
    state: &State,
    record: &RegistrationRecord,
    plugins: &BTreeMap<PluginId, PluginRecord>,
) -> Result<align::Composition, RegistryError> {
    let mut composition = BTreeMap::new();
    for plugin in plugins.values() {
        let Some(active) = &plugin.active else {
            continue;
        };
        let name = if plugin.named_by == Some(record.id) {
            record.names.get(&plugin.id)
        } else {
            state.name_at(plugin.id, plugin.named_by)
        }
        .and_then(|row| row.name.as_ref());
        let Some(name) = name else {
            return Err(RegistryError::Intent(format!(
                "active plugin {} has no routing name",
                plugin.id
            )));
        };
        let code = CodeRef {
            plugin: plugin.id,
            code: active.code(),
        };
        if composition.insert(name.clone(), code).is_some() {
            return Err(rejected(Cause::NameTaken { name: name.clone() }));
        }
    }
    Ok(composition)
}

/// Write the bytes the candidate brings, and keep them from cleanup while it is undecided.
///
/// No registration names them before the control plane accepts the candidate.
async fn stage(
    deps: &RegistryDeps,
    state: &mut State,
    command: CommandId,
    registration: &Registration,
    prepared: &Prepared,
) -> Result<(), RegistryError> {
    let artifacts = registration
        .generations()
        .iter()
        .filter_map(GenerationRecord::artifact)
        .collect();
    state.staged.insert(command, artifacts);
    for action in prepared.plan.plugins.values() {
        // A generation that follows the host brings no bytes; each node runs its own host's.
        if let Action::Code { content, .. } = action
            && content.origin.artifact().is_some()
            && let Err(error) = deps.store.put_artifact(&content.bytes).await
        {
            state.staged.remove(&command);
            return Err(cleanup_failed_write(deps, state, error.into()).await);
        }
    }
    Ok(())
}
