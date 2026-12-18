//! A prepared registration becomes an offer to the control plane: the record every node holds.
//!
//! It is admitted on this node as the end of the target the node would then move to, by the
//! admission a node that only follows it makes.
use super::prepare::{Action, Bytes, Prepared};
use super::*;
use crate::registry::catch_up::Draft;
use crate::registry::follow::Target;
use admission::Admission;

/// What offering a registration gives the one that registers it.
pub(in crate::registry) struct Offer {
    /// The command that carries it.
    ///
    /// It is derived from the tool call of an Agent that offers it, so the call's Session finds
    /// the decision after a crash; otherwise it is taken once.
    pub command: CommandId,
    /// The typed description registration history gives of it.
    pub changes: Vec<UnitChange>,
    /// Configured users of the plugins it changes.
    pub users: Vec<String>,
}

/// A target with what this node would run once it moved to it.
///
/// Moving to a target follows through it and then aligns, so the probes of its new uses and
/// its admission both read the node as it would be after both.
pub(in crate::registry) struct Candidate {
    /// The target, put together on this node.
    target: Target,
    /// The code under each name once this node has moved to the target.
    composition: align::Composition,
    /// Whether each can run then.
    admission: Admission,
}

impl Candidate {
    /// The code that would serve `plugin` once this node has moved to the target, or why it
    /// could not; absent when nothing would run under the name.
    pub fn serving(&self, plugin: &PluginName) -> Option<Result<(CodeRef, &Loaded), &[Cause]>> {
        let code = *self.composition.get(plugin)?;
        Some(self.admission.get(plugin)?.map(|loaded| (code, loaded)))
    }

    /// Whether the target brings a configuration this node does not run.
    pub fn changes_configuration(&self) -> bool {
        self.target.write.configuration.is_some()
    }

    /// The names, in the target, of the plugins whose reference it moves and that run in it.
    fn moved(&self) -> Vec<PluginName> {
        let moved = &self.target.write.plugins;
        let moves = |plugin: PluginId| moved.iter().any(|moved| moved.id == plugin);
        self.composition
            .iter()
            .filter(|(_, code)| moves(code.plugin))
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The target itself, to be written or remembered.
    pub fn into_target(self) -> Target {
        self.target
    }
}

/// The registration `prepared` makes and the target it ends: the accepted registrations this
/// node has not followed through, then this one.
///
/// It is offered only while the node stays as it is; [`candidate()`] and [`offer()`] check
/// that.
pub(in crate::registry) fn drafted(
    state: &State,
    prepared: &Prepared,
    created_at: DateTime<Utc>,
) -> Result<(Registration, Draft), RegistryError> {
    if !prepared.plan.expected.matches(state) {
        return Err(RegistryError::Conflict("registration".into()));
    }
    let (registration, held) = record(state, prepared, created_at)?;
    let draft = state.draft_offered(&registration, held)?;
    Ok((registration, draft))
}

/// What this node would run once it moved to `target`, as it is now.
///
/// `offered` is the registration this node offers at the target's end, when it offers one.
/// `uses` are those of the configuration that runs in the target: the one it brings, else the
/// one that runs now.
pub(in crate::registry) fn candidate(
    deps: &RegistryDeps,
    state: &State,
    target: Target,
    offered: Option<&RegistrationRecord>,
    uses: &[Use],
) -> Result<Candidate, Untaken> {
    if !target.expected.matches(state) {
        return Err(Untaken::Stale);
    }
    let mut plugins = state.node.plugins.clone();
    plugins.extend(
        target
            .write
            .plugins
            .iter()
            .cloned()
            .map(|plugin| (plugin.id, plugin)),
    );
    let followed = composition(state, offered, &plugins)?;
    let loaded = &target.loaded;
    let lookup = |code: &CodeRef| loaded.get(code).or(state.loaded.get(code)).cloned();
    let composition = align::admit(
        &followed,
        &state.stale(&plugins),
        &state.aligning,
        lookup,
        uses,
        &deps.host_tool_names,
    )
    .unwrap_or(followed);
    let admission = admission::evaluate(
        align::contents(&composition, &state.aligning, lookup),
        &deps.host_tool_names,
    );
    Ok(Candidate {
        target,
        composition,
        admission,
    })
}

/// Admit `candidate` on this node, the one check of a target whether this node offers its last
/// registration or only follows it.
///
/// It compares this node as it is now with what it would run in the target: the plugins the
/// target moves and every new or changed use must work, and nothing that worked may stop.
/// `uses` and `kernel` are those of the configuration that runs in the target, `previous` the
/// uses of the one that runs now. A target that brings a configuration must leave every
/// profile a Session on this node may still read.
pub(in crate::registry) async fn admit(
    deps: &RegistryDeps,
    state: &State,
    candidate: &Candidate,
    uses: &[Use],
    previous: &[Use],
    kernel: &KernelSettings,
) -> Result<(), Untaken> {
    if !candidate.target.expected.matches(state) {
        return Err(Untaken::Stale);
    }
    if candidate.changes_configuration() {
        configuration::check_profiles(deps, kernel).await?;
    }
    let before = admission::evaluate(state.contents(), &deps.host_tool_names);
    candidate
        .admission
        .accept_change(&before, &candidate.moved(), uses, previous)
        .map_err(|causes| RegistryError::Rejected(causes).into())
}

/// Admit `candidate`, the target `registration` ends, and stage what the registration brings.
///
/// Between the admission and the moment the node follows through the accepted registration
/// the node may change; it then admits the target again from what it finds.
pub(in crate::registry) async fn offer(
    deps: &RegistryDeps,
    state: &mut State,
    prepared: &Prepared,
    registration: &Registration,
    candidate: Candidate,
) -> Result<Offer, RegistryError> {
    let declaration = &prepared.plan.declaration;
    admit(
        deps,
        state,
        &candidate,
        &declaration.uses,
        &prepared.plan.previous_uses,
        &declaration.kernel,
    )
    .await
    .map_err(Untaken::of_registration)?;
    let names: Vec<_> = prepared
        .plan
        .plugins
        .values()
        .filter_map(|action| action.name().cloned())
        .collect();
    let changes = state.registration_changes(
        registration.record(),
        registration.generations(),
        registration.configuration(),
        Some(registration.instructions()),
        &deps.owners,
    )?;
    let users = declaration
        .uses
        .iter()
        .filter(|usage| names.contains(usage.plugin()))
        .map(|usage| usage.user.clone())
        .collect();
    let command = match &registration.record().initiator {
        Initiator::Agent { call, .. } => CommandId::tool_call(*call),
        Initiator::Owner { .. } | Initiator::Host => CommandId::new(),
    };
    stage(deps, state, command, registration, prepared, candidate).await?;
    Ok(Offer {
        command,
        changes,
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
    let id = prepared.plan.expected.next();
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

/// The code under each name among `plugins`, this node's references in a target.
///
/// A plugin the target removes has none, and one it renames has its new name. `offered` is the
/// registration this node offers at the target's end.
fn composition(
    state: &State,
    offered: Option<&RegistrationRecord>,
    plugins: &BTreeMap<PluginId, PluginRecord>,
) -> Result<align::Composition, RegistryError> {
    let mut composition = BTreeMap::new();
    for plugin in plugins.values() {
        let Some(active) = &plugin.active else {
            continue;
        };
        let Some(name) = state.name_by(plugin, offered) else {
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

/// Write the bytes the registration brings, and remember the target it was admitted as the end
/// of while its decision is not read.
///
/// No accepted registration names the bytes before the control plane accepts it, and cleanup
/// keeps them meanwhile.
async fn stage(
    deps: &RegistryDeps,
    state: &mut State,
    command: CommandId,
    registration: &Registration,
    prepared: &Prepared,
    candidate: Candidate,
) -> Result<(), RegistryError> {
    state.offers.insert(
        command,
        Admitted {
            registration: registration.clone(),
            target: candidate.into_target(),
        },
    );
    for action in prepared.plan.plugins.values() {
        // Bytes registered before are stored already, and a generation that follows the host
        // brings none: each node runs its own host's.
        if let Action::Code { content, .. } = action
            && let Bytes::Held(bytes) = &content.bytes
            && content.origin.artifact().is_some()
            && let Err(error) = deps.store.put_artifact(bytes).await
        {
            state.offers.remove(&command);
            return Err(cleanup_failed_write(deps, state, error.into()).await);
        }
    }
    Ok(())
}
