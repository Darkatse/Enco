//! A prepared registration becomes an offer to the control plane: the record every node will
//! hold, admitted against what this node would run once it followed it.
use super::prepare::{Action, Prepared};
use super::*;
use crate::FollowWrite;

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

/// Admit `prepared` on this node and stage what it brings.
///
/// The admission reads this node as it is now. Between it and the moment the node follows the
/// accepted registration the node may change; following then writes from what it finds.
pub(in crate::registry) async fn offer(
    deps: &RegistryDeps,
    state: &mut State,
    prepared: Prepared,
) -> Result<Offer, RegistryError> {
    if !prepared.plan.expected.matches(state) {
        return Err(RegistryError::Conflict("registration".into()));
    }
    if prepared.plan.configuration.is_some() {
        configuration::check_profiles(deps, &prepared.plan.declaration.kernel).await?;
    }
    let (registration, loaded) = candidate(state, &prepared, deps.clock.now())?;
    let write = state.follow(&registration);
    let before = admission::evaluate(state.contents(), &deps.host_tool_names);
    let after = admission::evaluate(
        contents(state, registration.record(), &write, &loaded)?,
        &deps.host_tool_names,
    );
    let names: Vec<_> = prepared
        .plan
        .plugins
        .values()
        .filter_map(|action| action.name().cloned())
        .collect();
    // The declaration is that of the configuration which runs once this is followed: the one
    // it brings, else the one that runs now.
    let uses = &prepared.plan.declaration.uses;
    after.accept_change(&before, &names, uses, &prepared.plan.previous_uses)?;
    let changes = state.registration_changes(
        registration.record(),
        registration.generations(),
        registration.configuration(),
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
/// The record is a function of the registered intent the change was planned on and of the plan:
/// it says nothing of what runs on this node. A name is written when the registered one changes.
fn candidate(
    state: &State,
    prepared: &Prepared,
    created_at: DateTime<Utc>,
) -> Result<(Registration, BTreeMap<CodeRef, Loaded>), RegistryError> {
    let id = prepared.plan.expected.next;
    let mut record = RegistrationRecord {
        id,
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
        let (code, compiled) = match action {
            Action::Code {
                content,
                loaded: compiled,
                ..
            } => {
                generations.push(GenerationRecord {
                    id: GenerationId {
                        registration: id,
                        plugin: *plugin,
                    },
                    artifact: ContentHash::of(&content.bytes),
                    settings: content.settings.clone(),
                    origin: content.origin.clone(),
                });
                (RegisteredCode::Generation, compiled)
            }
            Action::Factory {
                artifact,
                loaded: compiled,
                ..
            } => (
                RegisteredCode::Factory {
                    artifact: *artifact,
                },
                compiled,
            ),
            Action::Remove | Action::Rename { .. } => continue,
        };
        record.code.insert(*plugin, code);
        loaded.insert(
            CodeRef {
                plugin: *plugin,
                code: code.code(id),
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
    // A plugin renamed to the name it has changes nothing, and nothing else may be asked.
    if record.names.is_empty() && record.code.is_empty() && configuration.is_none() {
        return Err(RegistryError::EmptyRequest);
    }
    let registration = Registration::new(record, generations, configuration)
        .map_err(|error| RegistryError::Intent(error.to_string()))?;
    Ok((registration, loaded))
}

/// What this node runs under each name once it has followed the candidate, including removals
/// and renames, without changing live routes.
fn contents(
    state: &State,
    record: &RegistrationRecord,
    write: &FollowWrite,
    loaded: &BTreeMap<CodeRef, Loaded>,
) -> Result<BTreeMap<PluginName, Option<Loaded>>, RegistryError> {
    let mut plugins = state.node.plugins.clone();
    plugins.extend(
        write
            .plugins
            .iter()
            .cloned()
            .map(|plugin| (plugin.id, plugin)),
    );
    let mut contents = BTreeMap::new();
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
        let code_loaded = loaded.get(&code).or(state.loaded.get(&code)).cloned();
        if contents.insert(name.clone(), code_loaded).is_some() {
            return Err(rejected(Cause::NameTaken { name: name.clone() }));
        }
    }
    Ok(contents)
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
        .map(|generation| generation.artifact)
        .collect();
    state.staged.insert(command, artifacts);
    for action in prepared.plan.plugins.values() {
        if let Action::Code { content, .. } = action
            && let Err(error) = deps.store.put_artifact(&content.bytes).await
        {
            state.staged.remove(&command);
            return Err(cleanup_failed_write(deps, state, error.into()).await);
        }
    }
    Ok(())
}
