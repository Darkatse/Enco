//! Aligning: a reference that runs another host's factory code moves to this host's.
//!
//! It is a step of settling, after what runs is loaded. It reads this node's references and
//! health, never the intent, moves only the bytes a reference runs, and produces no registration.
use super::*;
use crate::ActivationWrite;

/// Plugins that keep running another host's factory code because admission declined to align
/// them, and why.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DeclinedAlignment {
    /// The plugins aligning would move, by the names they run under.
    pub plugins: Vec<PluginName>,
    /// Why admission declined them, together.
    pub causes: Vec<Cause>,
}

/// The code that runs under each name.
pub(super) type Composition = BTreeMap<PluginName, CodeRef>;

impl State {
    /// The reference each stale reference among `plugins` moves to, by plugin.
    ///
    /// An active reference is stale when it runs factory bytes other than the ones this host
    /// ships for its plugin. It moves to the same reference on this host's bytes, unless that
    /// failed here before. Rollback targets are left alone.
    pub fn stale(
        &self,
        plugins: &BTreeMap<PluginId, PluginRecord>,
    ) -> BTreeMap<PluginId, PluginActivation> {
        plugins
            .values()
            .filter_map(|plugin| {
                let active = plugin.active?;
                let shipped = *self.factory.get(&plugin.id)?;
                if active.code().factory()? == shipped {
                    return None;
                }
                let target = active.on_factory(shipped)?;
                let code = CodeRef {
                    plugin: plugin.id,
                    code: target.code(),
                };
                let failed = matches!(self.health(code), Some(Health::Failed { .. }));
                (!failed).then_some((plugin.id, target))
            })
            .collect()
    }

    /// The code that runs under each name on this node.
    pub fn composition(&self) -> Composition {
        self.running_names()
            .into_iter()
            .filter_map(|(name, plugin)| Some((name, self.active(plugin)?)))
            .collect()
    }
}

/// `composition` with each plugin of `targets` moved to its target, when admission takes it.
///
/// Admission is a registration's with the moved plugins as its candidates: each target that
/// brings settings to this host's bytes must have been prepared, in `prepared`, and the
/// composition must pass [`admission::Admission::accept_change`] against the one without them,
/// under `uses`, which do not change. Other code is looked up in `loaded`, this host's factory
/// code run as itself included.
pub(super) fn admit(
    composition: &Composition,
    targets: &BTreeMap<PluginId, PluginActivation>,
    prepared: &BTreeMap<CodeRef, Result<Loaded, Cause>>,
    loaded: impl Fn(&CodeRef) -> Option<Loaded>,
    uses: &[Use],
    host_tool_names: &[String],
) -> Result<Composition, DeclinedAlignment> {
    let mut aligned = composition.clone();
    let mut plugins = Vec::new();
    let mut causes = Vec::new();
    for (name, code) in &mut aligned {
        let Some(target) = targets.get(&code.plugin) else {
            continue;
        };
        code.code = target.code();
        plugins.push(name.clone());
        if let Some(Err(cause)) = prepared.get(code) {
            causes.push(cause.clone());
        }
    }
    if !causes.is_empty() {
        return Err(DeclinedAlignment { plugins, causes });
    }
    let before = admission::evaluate(contents(composition, prepared, &loaded), host_tool_names);
    let after = admission::evaluate(contents(&aligned, prepared, &loaded), host_tool_names);
    match after.accept_change(&before, &plugins, uses, uses) {
        Ok(()) => Ok(aligned),
        Err(causes) => Err(DeclinedAlignment { plugins, causes }),
    }
}

/// What each name of `composition` loaded: a prepared candidate's code, else what `loaded` holds.
pub(super) fn contents(
    composition: &Composition,
    prepared: &BTreeMap<CodeRef, Result<Loaded, Cause>>,
    loaded: impl Fn(&CodeRef) -> Option<Loaded>,
) -> BTreeMap<PluginName, Option<Loaded>> {
    composition
        .iter()
        .map(|(name, code)| {
            let code_loaded = match prepared.get(code) {
                Some(prepared) => prepared.as_ref().ok().cloned(),
                None => loaded(code),
            };
            (name.clone(), code_loaded)
        })
        .collect()
}

/// Align this node's stale references under the configuration that runs; whether anything was
/// written.
///
/// What a reference moves to passes the check a registration makes of the same code, and the
/// references move together or not at all. They follow the rules following writes by: the code
/// replaced becomes the rollback target when it may serve as one, and a generation goes on
/// trial unless it already has a standing here on this host's bytes. A decline is kept in the
/// state until the next alignment evaluates it again.
pub(super) async fn align(deps: &RegistryDeps, state: &mut State) -> Result<bool, RegistryError> {
    let recorded = prepare(deps, state).await?;
    let targets = state.stale(&state.node.plugins);
    if targets.is_empty() {
        state.declined = None;
        return Ok(recorded);
    }
    let config = configuration::active(deps, state)?
        .ok_or_else(|| RegistryError::Intent("no configuration runs on this node".into()))?;
    let decision = admit(
        &state.composition(),
        &targets,
        &state.aligning,
        |code| state.loaded.get(code).cloned(),
        &config.uses,
        &deps.host_tool_names,
    );
    if let Err(declined) = decision {
        state.declined = Some(declined);
        return Ok(recorded);
    }
    state.declined = None;
    let mut change = ActivationWrite::default();
    for (plugin, target) in &targets {
        let mut record = state.node.plugins[plugin].clone();
        record.rollback_target = state.next_rollback(&record);
        record.active = Some(*target);
        change.trials.extend(
            target
                .code()
                .generation(*plugin)
                .filter(|code| !state.node.health.contains_key(code)),
        );
        change.plugins.push(record);
    }
    activation::commit(deps, state, &change).await?;
    for (plugin, target) in targets {
        let code = CodeRef {
            plugin,
            code: target.code(),
        };
        if let Some(Ok(loaded)) = state.aligning.remove(&code) {
            state.loaded.insert(code, loaded);
        }
    }
    Ok(true)
}

/// Prepare the targets that bring settings to this host's bytes, once; whether any was
/// recorded as failed.
///
/// The settings meet these bytes for the first time, as in a registration that brings them,
/// and the pair is checked the same way. A target that is this host's factory code run as
/// itself needs none: it passed the check when the host started.
///
/// A target that fails the check declines the alignment while its plugin runs what it ran: the
/// cause is reported for as long as it does. A plugin whose own code is not loaded is about to
/// recover, and nothing would then say why its registered settings do not run. So its target
/// is recorded as tried and failed here, as code followed here that cannot load is, and stops
/// being a target.
async fn prepare(deps: &RegistryDeps, state: &mut State) -> Result<bool, RegistryError> {
    let targets: BTreeMap<CodeRef, GenerationCode> = state
        .stale(&state.node.plugins)
        .into_iter()
        .filter_map(|(plugin, target)| {
            let code = CodeRef {
                plugin,
                code: target.code(),
            };
            Some((code, code.generation()?))
        })
        .collect();
    state.aligning.retain(|code, _| targets.contains_key(code));
    let mut failed = Vec::new();
    for (code, generation) in targets {
        if state.aligning.contains_key(&code) {
            continue;
        }
        let (artifact, settings) = state.history.content(code)?;
        let bytes = registration::artifact(deps, &artifact).await?;
        let unfit = match registration::fit(deps.runtime.as_ref(), &bytes, &settings).await {
            Ok(loaded) => {
                state.aligning.insert(code, Ok(loaded));
                continue;
            }
            Err(unfit) => unfit,
        };
        if state.runs_loaded(code.plugin) {
            let name = state.running_name(code.plugin).ok_or_else(|| {
                RegistryError::Intent(format!("active plugin {} has no running name", code.plugin))
            })?;
            let declines = unfit.cause(name, Proposed::Factory);
            state.aligning.insert(code, Err(declines));
        } else {
            failed.push((generation, unfit.failure()));
        }
    }
    if failed.is_empty() {
        return Ok(false);
    }
    let change = ActivationWrite {
        trials: failed
            .iter()
            .map(|(code, _)| *code)
            .filter(|code| !state.node.health.contains_key(code))
            .collect(),
        failed,
        ..ActivationWrite::default()
    };
    activation::commit(deps, state, &change).await?;
    Ok(true)
}
