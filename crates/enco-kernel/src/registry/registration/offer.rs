//! A planned registration becomes an offer to the control plane.
//!
//! It is admitted on this node as the end of the target the node would then move to, by the
//! admission a node that only follows it makes.
use super::*;
use crate::registry::follow::Target;
use admission::Admission;

/// A target with what this node would run once it moved to it.
///
/// Moving to a target follows through it and then aligns, so the probes of its new uses and
/// its admission both read the node as it would be after both.
pub(in crate::registry) struct Candidate {
    /// The target, put together on this node.
    target: Target,
    /// This node's name, which tells whether an endpoint limited to some nodes is in effect here.
    node: NodeName,
    /// The configuration that runs once this node has moved to the target: the one the target
    /// brings, else the one that runs now.
    configuration: ActiveConfig,
    /// The uses of the configuration that runs now; none before the node's first follow.
    previous: Vec<Use>,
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
    fn changes_configuration(&self) -> bool {
        self.target.write.configuration.is_some()
    }

    /// The uses whose calls to a model service this node makes once it moved to the target and
    /// does not make now, one for each call.
    ///
    /// An endpoint limited to other nodes is not called from here, so one that comes into effect
    /// on this node makes a new call, though the configuration that runs now holds it too.
    pub fn new_calls(&self) -> Vec<(&Use, &Endpoint, &Need)> {
        let mut new: Vec<(&Use, &Endpoint, &Need)> = Vec::new();
        for call in self.calls(&self.configuration.uses) {
            let mut made = self.calls(&self.previous).chain(new.iter().copied());
            if !made.any(|(earlier, ..)| earlier.same_call(call.0)) {
                new.push(call);
            }
        }
        new
    }

    /// The calls to a model service that `uses` make from this node.
    fn calls<'a>(
        &'a self,
        uses: &'a [Use],
    ) -> impl Iterator<Item = (&'a Use, &'a Endpoint, &'a Need)> {
        uses.iter().filter_map(|usage| match &usage.target {
            UseTarget::Endpoint { endpoint, need } if endpoint.in_effect_on(&self.node) => {
                Some((usage, endpoint, need))
            }
            UseTarget::Endpoint { .. } | UseTarget::Channel { .. } | UseTarget::Composer { .. } => {
                None
            }
        })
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

/// What this node would run once it moved to `target`, as it is now.
///
/// `history` is the one the target ends: the accepted one, or that with the registration this
/// node offers. Fails as well when this host does not take the configuration the target brings.
pub(in crate::registry) fn candidate(
    deps: &RegistryDeps,
    state: &State,
    history: &History,
    target: Target,
) -> Result<Candidate, Untaken> {
    if !target.expected.matches(state) {
        return Err(Untaken::Stale);
    }
    let running = configuration::active(deps, state)?;
    let previous = running
        .as_ref()
        .map_or_else(Vec::new, |running| running.uses.clone());
    let brought = history.configuration(target.write.configuration);
    let brought = brought.map(|brought| configuration::admitted(deps, brought));
    let configuration = brought.transpose()?.or(running).ok_or_else(|| {
        RegistryError::Bootstrap("the registrations bring no configuration".into())
    })?;
    let mut plugins = state.node.plugins.clone();
    plugins.extend(
        target
            .write
            .plugins
            .iter()
            .cloned()
            .map(|plugin| (plugin.id, plugin)),
    );
    let followed = composition(history, &plugins)?;
    let loaded = &target.loaded;
    let lookup = |code: &CodeRef| loaded.get(code).or(state.loaded.get(code)).cloned();
    let composition = align::admit(
        &followed,
        &state.stale(&plugins),
        &state.aligning,
        lookup,
        &configuration.uses,
        &deps.host_tool_names,
    )
    .unwrap_or(followed);
    let admission = admission::evaluate(
        align::contents(&composition, &state.aligning, lookup),
        &deps.host_tool_names,
    );
    Ok(Candidate {
        target,
        node: state.node_name.clone(),
        configuration,
        previous,
        composition,
        admission,
    })
}

/// Admit `candidate` on this node, the one check of a target whether this node offers its last
/// registration or only follows it.
///
/// It compares this node as it is now with what it would run in the target: the plugins the
/// target moves and every new or changed use must work, and nothing that worked may stop. A
/// target that brings a configuration must leave every profile a Session on this node may still
/// read.
pub(in crate::registry) async fn admit(
    deps: &RegistryDeps,
    state: &State,
    candidate: &Candidate,
) -> Result<(), Untaken> {
    if !candidate.target.expected.matches(state) {
        return Err(Untaken::Stale);
    }
    if candidate.changes_configuration() {
        configuration::check_profiles(deps, &candidate.configuration.kernel).await?;
    }
    let before = admission::evaluate(state.contents(), &deps.host_tool_names);
    let Candidate {
        configuration,
        previous,
        admission,
        ..
    } = candidate;
    admission
        .accept_change(&before, &candidate.moved(), &configuration.uses, previous)
        .map_err(|causes| RegistryError::Rejected(causes).into())
}

/// Admit `candidate`, the target the registration of `plan` ends, and stage what the
/// registration brings; the command to offer it by.
///
/// The command is derived from the tool call of an Agent that offers it, so the call's Session
/// finds the decision after a crash; otherwise it is taken once.
///
/// Between the admission and the moment the node follows through the accepted registration
/// the node may change; it then admits the target again from what it finds.
pub(in crate::registry) async fn offer(
    deps: &RegistryDeps,
    state: &mut State,
    plan: &Plan,
    candidate: Candidate,
) -> Result<CommandId, RegistryError> {
    admit(deps, state, &candidate)
        .await
        .map_err(Untaken::of_registration)?;
    let command = match &plan.registration.initiator {
        Initiator::Agent { call, .. } => CommandId::tool_call(*call),
        Initiator::Owner { .. } | Initiator::Host => CommandId::new(),
    };
    stage(deps, state, command, plan, candidate).await?;
    Ok(command)
}

/// The code under each name among `plugins`, this node's references in a target.
///
/// A plugin the target removes has none, and one it renames has its new name.
fn composition(
    history: &History,
    plugins: &BTreeMap<PluginId, PluginRecord>,
) -> Result<align::Composition, RegistryError> {
    let mut composition = BTreeMap::new();
    for plugin in plugins.values() {
        let Some(active) = &plugin.active else {
            continue;
        };
        let Some(name) = history.name_here(plugin) else {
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
    plan: &Plan,
    candidate: Candidate,
) -> Result<(), RegistryError> {
    let admitted = Admitted {
        registration: plan.registration.clone(),
        target: candidate.into_target(),
    };
    state.offers.insert(command, admitted);
    for bytes in plan.brought.values() {
        if let Err(error) = deps.store.put_artifact(bytes).await {
            state.offers.remove(&command);
            return Err(cleanup_failed_write(deps, state, error.into()).await);
        }
    }
    Ok(())
}
