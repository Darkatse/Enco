//! Aligning: a reference that runs another host's factory code moves to this host's.
//!
//! A follow takes along what its admission lets align. By itself, aligning is a step of settling,
//! after what runs is loaded. It reads this node's references and health, never the intent, moves
//! only the bytes a reference runs, and produces no registration.
use super::moves::Moves;
use super::references::{self, Change};
use super::*;
use admission::Composition;

/// Plugins that keep running another host's factory code because admission declined to align
/// them, and why.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DeclinedAlignment {
    /// The plugins aligning would move, by the names they run under.
    pub plugins: Vec<PluginName>,
    /// Why admission declined them, together.
    pub causes: Vec<Cause>,
}

impl State {
    /// The stale plugins among `plugins`, each on the code aligning moves it to.
    ///
    /// A plugin is stale when it runs factory bytes other than the ones this host ships for it.
    /// It moves to the same reference on this host's bytes, unless that failed here before. A
    /// rollback target is not aligned.
    pub fn to_align(
        &self,
        plugins: &BTreeMap<PluginId, PluginRecord>,
    ) -> BTreeMap<PluginId, PluginRecord> {
        plugins
            .values()
            .filter_map(|plugin| {
                let active = plugin.active?;
                let shipped = *self.factory.get(&plugin.id)?;
                if active.code().factory()? == shipped {
                    return None;
                }
                let aligned = PluginRecord {
                    active: Some(active.on_factory(shipped)?),
                    ..plugin.clone()
                };
                let failed = matches!(
                    self.health(aligned.active_code()?),
                    Some(Health::Failed { .. })
                );
                (!failed).then_some((plugin.id, aligned))
            })
            .collect()
    }
}

/// `composition` with each plugin of `to_align` on the code it moves to, when admission takes it.
///
/// Admission is a registration's with the moved plugins as its candidates: none of that code may
/// be `unfit`, and the composition must pass [`admission::Admission::accept_change`] against the
/// one without the moves, under `uses`, which do not change. `loaded` looks up the code either
/// names.
pub(super) fn aligned<'a>(
    composition: &Composition,
    to_align: &BTreeMap<PluginId, PluginRecord>,
    unfit: &BTreeMap<CodeRef, Cause>,
    loaded: impl Fn(&CodeRef) -> Option<&'a Loaded>,
    uses: &[Use],
    host_tool_names: &[String],
) -> Result<Composition, DeclinedAlignment> {
    let mut aligned = composition.clone();
    let mut plugins = Vec::new();
    let mut causes = Vec::new();
    for (name, plugin) in &mut aligned {
        let moved = to_align.get(&plugin.code.plugin);
        let Some(moved) = moved.and_then(PluginRecord::active_code) else {
            continue;
        };
        plugin.code = moved;
        plugins.push(name.clone());
        causes.extend(unfit.get(&moved).cloned());
    }
    if !causes.is_empty() {
        return Err(DeclinedAlignment { plugins, causes });
    }
    let before = admission::evaluate(composition, &loaded, host_tool_names);
    let after = admission::evaluate(&aligned, &loaded, host_tool_names);
    match after.accept_change(&before, &plugins, uses, uses) {
        Ok(()) => Ok(aligned),
        Err(causes) => Err(DeclinedAlignment { plugins, causes }),
    }
}

/// Align this node's stale references under the configuration that runs.
///
/// What a reference moves to passes the check a registration makes of the same code, and the
/// references move together or not at all, written as a follow writes them. A decline is kept in
/// the state until the next alignment evaluates it again.
pub(super) async fn align(deps: &RegistryDeps, state: &mut State) -> Result<(), RegistryError> {
    state.declined = None;
    load_aligned(deps, state).await?;
    let to_align = state.to_align(&state.node.plugins);
    if to_align.is_empty() {
        return Ok(());
    }
    let running = state.running_config(deps)?;
    let uses = running.map_or_else(Vec::new, |running| running.uses);
    let decision = aligned(
        &state.composition(),
        &to_align,
        &state.unfit,
        |code| state.loaded.get(code),
        &uses,
        &deps.host_tool_names,
    );
    if let Err(declined) = decision {
        state.declined = Some(declined);
        return Ok(());
    }
    let mut change = Change::default();
    change.write.references = state.reference_write(Moves {
        plugins: to_align,
        configuration: None,
    });
    references::activate(deps, state, change).await
}

/// Load the code aligning moves plugins to, each once: it stays loaded while the alignment is
/// declined.
///
/// A plugin's settings meet this host's bytes for the first time, as in a registration that
/// brings them, and the pair is checked the same way. Factory code run as itself needs none: it
/// passed the check when the host started.
///
/// Code that fails the check declines the alignment while its plugin runs what it ran: the
/// cause is reported for as long as it does. A plugin whose own code is not loaded is about to
/// recover, and nothing would then say why its registered settings do not run. So the code it
/// would move to is recorded as tried and failed here, as code followed here that cannot load
/// is, and the plugin no longer aligns to it.
async fn load_aligned(deps: &RegistryDeps, state: &mut State) -> Result<(), RegistryError> {
    let aligned: BTreeMap<CodeRef, GenerationCode> = state
        .to_align(&state.node.plugins)
        .values()
        .filter_map(|plugin| {
            let code = plugin.active_code()?;
            Some((code, code.generation()?))
        })
        .collect();
    state.unfit.retain(|code, _| aligned.contains_key(code));
    let mut failed = Vec::new();
    for (code, generation) in aligned {
        if state.loaded.contains_key(&code) || state.unfit.contains_key(&code) {
            continue;
        }
        let (artifact, settings) = state.history.content(code)?;
        let bytes = fit::artifact(deps, &artifact).await?;
        let unfit = match fit::fit(deps.runtime.as_ref(), &bytes, &settings).await {
            Ok(loaded) => {
                state.loaded.insert(code, loaded);
                continue;
            }
            Err(unfit) => unfit,
        };
        if state.runs_loaded(code.plugin) {
            let name = state.running_name(code.plugin).ok_or_else(|| {
                RegistryFault::Inconsistent(format!(
                    "active plugin {} has no running name",
                    code.plugin
                ))
            })?;
            let cause = unfit.cause(name, Proposed::Factory);
            state.unfit.insert(code, cause);
        } else {
            failed.push((generation, unfit.failure()));
        }
    }
    if failed.is_empty() {
        return Ok(());
    }
    let mut change = Change::default();
    let tried = failed.iter().map(|(code, _)| *code);
    change.write.references.trials = tried
        .filter(|code| !state.node.health.contains_key(code))
        .collect();
    change.write.failed = failed;
    references::activate(deps, state, change).await
}
