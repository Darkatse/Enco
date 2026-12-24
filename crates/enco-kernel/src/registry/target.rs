//! Targets: what this node would run once it followed the registrations of a history.
//!
//! A target is drafted from the registry's state, loaded outside its lock, and admitted on the
//! state again: a [`Draft`] becomes a [`Candidate`], and that a [`Target`]. A target is written
//! only while the node is as it was drafted from.
use super::fit::{artifact, fit};
use super::moves::Moves;
use super::*;
use admission::{Admission, Composition};
use std::borrow::Cow;

/// What a target or a rollback was read from: the latest registration accepted, the
/// one this node has followed through, and its references.
///
/// The choices made on them read them, so they are acted on only while they are unchanged. It
/// holds only references, not a second copy of immutable history.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Expected {
    latest: Option<RegistrationId>,
    followed: Option<RegistrationId>,
    config: Option<RegistrationId>,
    plugins: BTreeMap<PluginId, PluginRecord>,
}

impl Expected {
    pub fn capture(state: &State) -> Self {
        Self {
            latest: state.latest(),
            followed: state.followed_through(),
            config: state.node.configuration,
            plugins: state.node.plugins.clone(),
        }
    }

    /// Fails when anything changed since.
    fn check(&self, state: &State) -> Result<(), RegistryError> {
        if *self == Self::capture(state) {
            Ok(())
        } else {
            Err(RegistryError::Conflict("registration".into()))
        }
    }

    /// The code `plugin` ran on this node.
    fn active(&self, plugin: PluginId) -> Option<CodeRef> {
        self.plugins.get(&plugin)?.active_code()
    }

    /// Whether this node is where it was and runs what it ran, whatever was accepted since.
    pub fn references_stand(&self, state: &State) -> bool {
        self.followed == state.followed_through()
            && self.config == state.node.configuration
            && self.plugins == state.node.plugins
    }
}

/// Component bytes a registration brings, by address, which the store does not hold yet.
pub(super) type Brought = BTreeMap<ContentHash, Vec<u8>>;

/// A target read from one state, whose code is yet to be loaded.
pub(super) struct Draft {
    expected: Expected,
    through: RegistrationId,
    moves: Moves,
    /// The code under each name in the target, as the registrations leave it.
    composition: Composition,
    /// The configuration the target brings, when it is not the one that runs.
    configuration: Option<RegisteredUnit<Configuration>>,
    /// The code the target runs that the node has yet to load.
    wanted: Vec<Wanted>,
}

/// Code a target runs that is not loaded on this node.
struct Wanted {
    code: CodeRef,
    /// The registered name of the plugin, under which the owner repairs what is said of it.
    name: PluginName,
    artifact: ContentHash,
    settings: PluginSettings,
    /// What the code changes on this node, which decides the part its failure concerns.
    proposed: Proposed,
}

/// A target put together on this node, with what the node would run once it moved there.
///
/// The target takes along the plugins that align once its registrations are followed. So the
/// probes of its new uses and its admission read the node as it will run, and one write takes it
/// there.
pub(super) struct Candidate {
    target: Target,
    /// This node's name, which tells whether an endpoint limited to some nodes is in effect here.
    node: NodeName,
    /// The configuration that runs once this node has moved to the target: the one the target
    /// brings, else the one that runs now.
    configuration: ActiveConfig,
    /// The uses of the configuration that runs now; none before the node's first follow.
    previous: Vec<Use>,
    /// The code under each name once this node has moved to the target.
    composition: Composition,
    /// Whether each can run then.
    admission: Admission,
}

/// The code that would serve a plugin once this node has moved to a target.
pub(super) struct Serving<'a> {
    pub loaded: &'a Loaded,
    /// Which code it is, when this node runs it already: a call to it counts toward its health.
    ///
    /// Code the target brings has no health here yet. While its registration is only offered,
    /// it has no name of its own either: another registration may take the number.
    pub running: Option<CodeRef>,
}

/// A target this node may move to; outside this module, only [`Candidate::admit`] gives one.
#[derive(Clone)]
pub(super) struct Target {
    /// What the target was read from.
    pub expected: Expected,
    /// The registration the node then has followed through.
    pub through: RegistrationId,
    /// What the registrations through it move, with the plugins that align then.
    pub moves: Moves,
    /// The code the target runs that the state does not hold, loaded for it.
    pub loaded: BTreeMap<CodeRef, Loaded>,
}

impl State {
    /// The target that following `history` through `through` takes this node to.
    pub fn draft(
        &self,
        history: &History,
        through: RegistrationId,
    ) -> Result<Draft, RegistryError> {
        let moves = self.moves(history, through)?;
        let mut wanted = Vec::new();
        for plugin in moves.plugins.values() {
            let Some(code) = plugin.active_code() else {
                continue;
            };
            if self.loaded.contains_key(&code) {
                continue;
            }
            let (artifact, settings) = history.content(code)?;
            let name = history.name(plugin.id, Some(through)).ok_or_else(|| {
                RegistryError::Intent(format!("plugin {} is given code and no name", plugin.id))
            })?;
            wanted.push(Wanted {
                code,
                name: name.clone(),
                artifact,
                settings,
                proposed: self.proposed(history, code, artifact),
            });
        }
        Ok(Draft {
            expected: Expected::capture(self),
            composition: self.composition_after(history, &moves)?,
            configuration: history.configuration(moves.configuration),
            through,
            moves,
            wanted,
        })
    }

    /// The code under each name on this node once `moves`, by a follow of `history`, are made.
    ///
    /// A plugin the follow removes has none, and one it renames has its new name.
    fn composition_after(
        &self,
        history: &History,
        moves: &Moves,
    ) -> Result<Composition, RegistryError> {
        let mut composition = BTreeMap::new();
        for plugin in self.plugins_after(moves).values() {
            let Some(code) = plugin.active_code() else {
                continue;
            };
            let Some(name) = history.name_here(plugin) else {
                return Err(RegistryError::Intent(format!(
                    "active plugin {} has no routing name",
                    plugin.id
                )));
            };
            if composition.insert(name.clone(), code).is_some() {
                return Err(rejected(Cause::NameTaken { name: name.clone() }));
            }
        }
        Ok(composition)
    }

    /// This node's plugins once `moves` are made.
    fn plugins_after(&self, moves: &Moves) -> BTreeMap<PluginId, PluginRecord> {
        let mut plugins = self.node.plugins.clone();
        plugins.extend(moves.plugins.clone());
        plugins
    }

    /// What `code`, which runs the bytes `artifact`, changes on this node.
    ///
    /// New settings change only settings where the bytes they reuse run now, and where they
    /// come to factory code, which each host has. Elsewhere they bring those bytes with them,
    /// and count as code that comes with its settings does.
    fn proposed(&self, history: &History, code: CodeRef, artifact: ContentHash) -> Proposed {
        let settings_alone = code.generation().is_some_and(|generation| {
            let change = history.change(generation.id.registration, code.plugin);
            matches!(change, Some(PluginChange::Settings { .. }))
        });
        let follows_host = code.code.factory().is_some();
        let runs = || {
            let runs = self.active(code.plugin)?;
            self.history.artifact(runs).ok()
        };
        if settings_alone && (follows_host || runs() == Some(artifact)) {
            Proposed::Settings
        } else if follows_host {
            Proposed::Factory
        } else {
            Proposed::Code
        }
    }
}

impl Draft {
    /// Load the target's code, and see what this node would run with it.
    ///
    /// The code is loaded with its settings outside the lock of `state`. `brought` is what a
    /// registration this node is to offer at the end of the target brings; other bytes this node
    /// lacks are taken from another member. Nothing is written, so whoever waits for it may give
    /// it up.
    ///
    /// Fails with every cause that keeps code from loading, with why bytes were not obtained,
    /// when this host does not take the configuration the target brings, and with
    /// [`RegistryError::Conflict`] when the node is no longer as the target was read from.
    pub async fn load(
        self,
        deps: &RegistryDeps,
        state: &Mutex<State>,
        brought: &Brought,
    ) -> Result<Candidate, RegistryError> {
        let mut target = Target {
            expected: self.expected,
            through: self.through,
            moves: self.moves,
            loaded: load_wanted(deps, self.wanted, brought).await?,
        };
        let state = state.lock().await;
        target.expected.check(&state)?;
        let running = state.running_config(deps)?;
        let previous = running
            .as_ref()
            .map_or_else(Vec::new, |running| running.uses.clone());
        let brought = self
            .configuration
            .map(|brought| ActiveConfig::of(deps, brought));
        let configuration = brought.transpose()?.or(running).ok_or_else(|| {
            RegistryError::Bootstrap("the first registration brings no configuration".into())
        })?;
        let loaded = |code: &CodeRef| target.loaded.get(code).or(state.loaded.get(code));
        let to_align = state.to_align(&state.plugins_after(&target.moves));
        let aligned = align::aligned(
            &self.composition,
            &to_align,
            &state.unfit,
            loaded,
            &configuration.uses,
            &deps.host_tool_names,
        );
        let composition = match aligned {
            Ok(aligned) => {
                target.moves.plugins.extend(to_align);
                aligned
            }
            // They stay on the code they run, and settling keeps why.
            Err(_) => self.composition,
        };
        let admission = admission::evaluate(&composition, loaded, &deps.host_tool_names);
        Ok(Candidate {
            node: state.node_name.clone(),
            target,
            configuration,
            previous,
            composition,
            admission,
        })
    }
}

/// Load each of `wanted` with its settings, from what is `brought`, this node or another member.
async fn load_wanted(
    deps: &RegistryDeps,
    wanted: Vec<Wanted>,
    brought: &Brought,
) -> Result<BTreeMap<CodeRef, Loaded>, RegistryError> {
    let mut loaded = BTreeMap::new();
    let mut causes = Vec::new();
    for wanted in wanted {
        let bytes = match brought.get(&wanted.artifact) {
            Some(bytes) => Cow::Borrowed(bytes.as_slice()),
            None => artifact(deps, &wanted.artifact).await?,
        };
        match fit(deps.runtime.as_ref(), &bytes, &wanted.settings).await {
            Ok(fit) => {
                loaded.insert(wanted.code, fit);
            }
            Err(unfit) => causes.push(unfit.cause(&wanted.name, wanted.proposed)),
        }
    }
    if causes.is_empty() {
        Ok(loaded)
    } else {
        Err(RegistryError::Rejected(causes))
    }
}

impl Candidate {
    /// Admit the target on this node, the one check of it whether this node offers its last
    /// registration or only follows it.
    ///
    /// It compares this node as it is now with what it would run in the target: the plugins the
    /// target moves and every new or changed use must work, and nothing that worked may stop. A
    /// target that brings a configuration must leave every profile a Session on this node may
    /// still read. Fails with [`RegistryError::Conflict`] when the node is no longer as the
    /// target was read from.
    pub async fn admit(self, deps: &RegistryDeps, state: &State) -> Result<Target, RegistryError> {
        self.target.expected.check(state)?;
        if self.changes_configuration() {
            configuration::check_profiles(deps, &self.configuration.kernel).await?;
        }
        let before = state.admission(deps);
        let uses = &self.configuration.uses;
        self.admission
            .accept_change(&before, &self.moved(), uses, &self.previous)
            .map_err(RegistryError::Rejected)?;
        Ok(self.target)
    }

    /// The code that would serve `plugin` once this node has moved to the target, or why it
    /// could not; absent when nothing would run under the name.
    pub fn serving(&self, plugin: &PluginName) -> Option<Result<Serving<'_>, &[Cause]>> {
        let code = self.composition.get(plugin)?;
        let running = self.target.expected.active(code.plugin);
        let running = running.filter(|running| running == code);
        let served = self.admission.get(plugin)?;
        Some(served.map(|loaded| Serving { loaded, running }))
    }

    /// Whether the target brings a configuration this node does not run.
    fn changes_configuration(&self) -> bool {
        self.target.moves.configuration.is_some()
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
        let moved = &self.target.moves.plugins;
        self.composition
            .iter()
            .filter(|(_, code)| moved.contains_key(&code.plugin))
            .map(|(name, _)| name.clone())
            .collect()
    }
}
