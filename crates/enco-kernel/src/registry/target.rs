//! Targets: what this node would run once it followed the registrations of a history.
//!
//! A target is drafted from the registry's state, and the node is checked to be able to run it;
//! the calls it newly makes are then tried, and it is admitted: a [`Draft`] becomes a
//! [`Candidate`], and that a [`Target`]. The registry's lock is held neither while code loads nor
//! while a call is made, so a target is written only while the node is as it was drafted from.
use super::fit::{artifact, fit};
use super::moves::Moves;
use super::*;
use admission::{Admission, Composed, Composition};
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

    /// Fails when anything changed since: with [`RegistryError::NotNext`] when another
    /// registration was accepted, else with [`RegistryError::NodeChanged`].
    fn check(&self, state: &State) -> Result<(), RegistryError> {
        if self.latest != state.latest() {
            return Err(RegistryError::NotNext);
        }
        if !self.references_stand(state) {
            return Err(RegistryError::NodeChanged);
        }
        Ok(())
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

/// A target read from one state, whose code is yet to be loaded and checked.
pub(super) struct Draft {
    expected: Expected,
    through: RegistrationId,
    moves: Moves,
    /// The plugin under each name in the target, as the registrations leave it.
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

/// A target whose code and uses work together on this node; its new calls are yet to be tried.
///
/// The target takes along the plugins that align once its registrations are followed. So what
/// is checked and called is the node as it will run, and one write takes it there.
pub(super) struct Candidate {
    target: Target,
    /// The configuration the target brings, when it is not the one that runs.
    configuration: Option<ActiveConfig>,
    /// The calls this node newly makes, one of each.
    pub new_calls: Vec<NewCall>,
}

/// A call to a model service that this node makes once it has moved to a target, and not now.
pub(super) struct NewCall {
    /// The configured user that makes it; the first, when several make the same.
    pub user: String,
    pub endpoint: Endpoint,
    pub need: Need,
    /// The code that serves it then.
    pub loaded: Loaded,
    /// Which code that is, when this node runs it already: a call to it counts toward its health.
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
                RegistryFault::Inconsistent(format!(
                    "plugin {} is given code and no name",
                    plugin.id
                ))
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

    /// The plugin under each name on this node once `moves`, by a follow of `history`, are made.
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
                return Err(RegistryFault::Inconsistent(format!(
                    "active plugin {} has no routing name",
                    plugin.id
                ))
                .into());
            };
            let composed = Composed {
                code,
                registered_name: history.registered_name(plugin.id, name),
            };
            if composition.insert(name.clone(), composed).is_some() {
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
    /// Load the target's code, and check that code and uses then work together on this node; no
    /// real call is made.
    ///
    /// It is the one check of a target, whether this node offers its last registration or only
    /// follows it. It compares what the node runs with what it would run in the target: the
    /// plugins the target moves and every new or changed use must work, and nothing that worked
    /// may stop.
    ///
    /// The code is loaded with its settings outside the lock of `state`. `brought` is what a
    /// registration this node is to offer at the end of the target brings; other bytes this node
    /// lacks are taken from another member. Nothing is written, so whoever waits for it may give
    /// it up.
    ///
    /// Fails with every cause that keeps code from loading, with why bytes were not obtained,
    /// when this host does not take the configuration the target brings, with why this node
    /// cannot run the target, and as [`Expected::check`] does when the node is no longer as the
    /// target was read from.
    pub async fn check(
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
        let configuration = self
            .configuration
            .map(|configuration| ActiveConfig::of(deps, configuration))
            .transpose()?;
        // Nothing runs before the node's first follow, so nothing is used then.
        let previous: &[Use] = running.as_ref().map_or(&[], |running| &running.uses);
        let uses = match configuration.as_ref().or(running.as_ref()) {
            Some(configuration) => &configuration.uses,
            None => {
                let reason = "the first registration brings no configuration".into();
                return Err(RegistryFault::Inconsistent(reason).into());
            }
        };
        let loaded = |code: &CodeRef| target.loaded.get(code).or(state.loaded.get(code));
        let to_align = state.to_align(&state.plugins_after(&target.moves));
        let aligned = align::aligned(
            &self.composition,
            &to_align,
            &state.unfit,
            loaded,
            uses,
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
        let moves = &target.moves.plugins;
        let moved = composition
            .iter()
            .filter(|(_, plugin)| moves.contains_key(&plugin.code.plugin));
        let moved: Vec<_> = moved.map(|(name, _)| name.clone()).collect();
        let admission = admission::evaluate(&composition, loaded, &deps.host_tool_names);
        admission
            .accept_change(&state.admission(deps), &moved, uses, previous)
            .map_err(RegistryError::Rejected)?;
        let new_calls = state.new_calls(uses, previous, &composition, &admission)?;
        Ok(Candidate {
            target,
            configuration,
            new_calls,
        })
    }
}

impl State {
    /// The calls to a model service this node makes with `uses` and does not make with
    /// `previous`, one of each, once it runs `composition`, which `admission` judges.
    ///
    /// An endpoint limited to other nodes is not called from here, so one that comes into effect
    /// on this node makes a new call, though `previous` holds its use too. Which plugin serves a
    /// call is told by its identity: the target may rename it, and give its name to another.
    fn new_calls<'a>(
        &self,
        uses: &'a [Use],
        previous: &'a [Use],
        composition: &Composition,
        admission: &Admission,
    ) -> Result<Vec<NewCall>, RegistryError> {
        let calls = |usage: &'a Use| match &usage.target {
            UseTarget::Endpoint { endpoint, need } if endpoint.in_effect_on(&self.node_name) => {
                Some((usage, endpoint, need))
            }
            UseTarget::Endpoint { .. } | UseTarget::Channel { .. } | UseTarget::Composer { .. } => {
                None
            }
        };
        let running = self.composition();
        let made = previous.iter().filter_map(calls);
        let made = made.map(|(_, endpoint, need)| {
            let code = running.get(&endpoint.plugin).map(|plugin| plugin.code);
            (code.map(|code| code.plugin), &endpoint.settings, need)
        });
        let mut made: Vec<_> = made.collect();
        let mut new = Vec::new();
        for (usage, endpoint, need) in uses.iter().filter_map(calls) {
            let code = composition.get(&endpoint.plugin).map(|plugin| plugin.code);
            let call = (code.map(|code| code.plugin), &endpoint.settings, need);
            if made.contains(&call) {
                continue;
            }
            made.push(call);
            let loaded = usage.served_by(admission.get(&endpoint.plugin));
            new.push(NewCall {
                user: usage.user.clone(),
                endpoint: endpoint.clone(),
                need: need.clone(),
                loaded: loaded.map_err(rejected)?.clone(),
                running: code.filter(|code| self.active(code.plugin) == Some(*code)),
            });
        }
        Ok(new)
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
    /// Admit the target, once its new calls went through; a first start makes none.
    ///
    /// What may change while the calls are made is read only now: this fails as
    /// [`Expected::check`] does when the node is no longer as the target was read from, and a
    /// target that brings a configuration must leave every profile a Session on this node may
    /// still read.
    pub async fn admit(self, deps: &RegistryDeps, state: &State) -> Result<Target, RegistryError> {
        self.target.expected.check(state)?;
        if let Some(configuration) = &self.configuration {
            configuration::check_profiles(deps, &configuration.kernel).await?;
        }
        Ok(self.target)
    }
}
