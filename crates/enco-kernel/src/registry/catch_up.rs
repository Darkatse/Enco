//! Catching up: this node moves to the target of the accepted registrations it has not
//! followed through, once the target is put together and admitted here.
//!
//! The node always runs something it admitted, so a node the target does not suit stays where
//! it is, and says why.
use super::follow::{Target, write};
use super::registration::{Expected, Untaken};
use super::*;
use crate::FollowWrite;

/// Why this node stays where it is while a later registration is accepted.
#[derive(Debug, Clone)]
pub struct Behind {
    /// The latest registration accepted when the node last tried to follow through it.
    pub latest: RegistrationId,
    /// Why the node did not move to the target through `latest`: it could not be put together
    /// here, was not admitted, or could not be written.
    pub reason: RegistryError,
}

/// When a catch-up is tried.
#[derive(Clone, Copy)]
enum Occasion {
    /// What kept the node back may have changed, so the target is tried whether or not it was
    /// tried before.
    ///
    /// A start, new secrets, a registration this node offered, a rollback, and an apply with
    /// nothing to register are such occasions.
    Renewed,
    /// The control plane applied something here: only a latest registration the node has not
    /// tried to follow through is new.
    Applied,
}

/// Code a target runs that is not loaded on this node.
pub(super) struct Wanted {
    code: CodeRef,
    /// The name the plugin has in the target, for what is said of it.
    name: PluginName,
    artifact: ContentHash,
    settings: PluginSettings,
    /// What the code changes on this node, which decides the part its failure concerns.
    proposed: Proposed,
}

/// A target this node may move to, read from one state and yet to be put together.
pub(super) struct Draft {
    /// What the target was read from; it is written only while this stands.
    expected: Expected,
    /// The write that takes the node to the target.
    pub write: FollowWrite,
    /// The code it runs that the node has yet to load.
    wanted: Vec<Wanted>,
    /// The code it runs that is loaded for it and that the state does not hold: what a
    /// registration this node offers brings.
    held: BTreeMap<CodeRef, Loaded>,
}

impl State {
    /// The target of the accepted registrations this node has not followed through; none when
    /// it has followed through the latest.
    pub fn draft_unfollowed(&self) -> Result<Option<Draft>, RegistryError> {
        self.follow_latest()?
            .map(|write| self.draft(write, None, BTreeMap::new()))
            .transpose()
    }

    /// The target `offered` ends, a registration this node offers: the accepted registrations
    /// it has not followed through, then this one.
    ///
    /// `held` is the code loaded for what `offered` brings.
    pub fn draft_offered(
        &self,
        offered: &Registration,
        held: BTreeMap<CodeRef, Loaded>,
    ) -> Result<Draft, RegistryError> {
        let write = self.follow_offered(offered)?;
        self.draft(write, Some(offered.record()), held)
    }

    /// The target `write` takes this node to, as the node is now, with the code it has yet to
    /// load for it.
    ///
    /// `offered` is the registration this node offers at its end, when it offers one, and
    /// `held` the code already loaded for the target that the state does not hold.
    fn draft(
        &self,
        write: FollowWrite,
        offered: Option<&RegistrationRecord>,
        held: BTreeMap<CodeRef, Loaded>,
    ) -> Result<Draft, RegistryError> {
        let mut wanted = Vec::new();
        for plugin in &write.plugins {
            let Some(active) = plugin.active else {
                continue;
            };
            let code = CodeRef {
                plugin: plugin.id,
                code: active.code(),
            };
            if self.loaded.contains_key(&code) || held.contains_key(&code) {
                continue;
            }
            // What an offered registration activates is held, so this is accepted code.
            let (artifact, settings) = self.content(code)?;
            let proposed = match code.generation() {
                Some(generation) => {
                    self.proposed(plugin.id, &self.generation(generation.id)?.origin)
                }
                None => Proposed::Factory,
            };
            let name = self.name_by(plugin, offered).cloned().ok_or_else(|| {
                RegistryError::Intent(format!("active plugin {} has no routing name", plugin.id))
            })?;
            wanted.push(Wanted {
                code,
                name,
                artifact,
                settings,
                proposed,
            });
        }
        Ok(Draft {
            expected: Expected::capture(self),
            write,
            wanted,
            held,
        })
    }

    /// What a generation of `origin` changes for `plugin` on this node.
    ///
    /// New settings change only settings where the bytes they reuse run now. Elsewhere they
    /// bring those bytes with them, and count as code that comes with its settings does.
    pub fn proposed(&self, plugin: PluginId, origin: &Origin) -> Proposed {
        match origin {
            Origin::Directory { .. } => Proposed::Code,
            Origin::Factory => Proposed::Factory,
            Origin::FactorySettings => Proposed::Settings,
            Origin::Settings { artifact, .. } => {
                let runs = self
                    .active(plugin)
                    .and_then(|code| self.artifact(code).ok());
                if runs == Some(*artifact) {
                    Proposed::Settings
                } else {
                    Proposed::Code
                }
            }
        }
    }

    /// The target of a registration this node offered and admitted, which the accepted
    /// registrations now end with, while the node is as it was when it admitted it.
    pub fn admitted(&self) -> Option<&Target> {
        let latest = self.unfollowed().next_back()?.id;
        self.offers
            .values()
            .find(|offer| {
                offer.registration.id() == latest
                    && self.accepted(&offer.registration)
                    && offer.target.expected.references_stand(self)
            })
            .map(|offer| &offer.target)
    }
}

/// Put the target `draft` describes together: load each code it has yet to load, with its
/// settings.
///
/// Code is loaded as a registration that brings the pair loads it, and bytes this node lacks
/// are taken from another member. Nothing of the node's references is written, so whoever
/// waits for it may give it up. Fails with every cause found, or with why bytes were not
/// obtained.
pub(super) async fn prepare(deps: &RegistryDeps, draft: Draft) -> Result<Target, RegistryError> {
    let Draft {
        expected,
        write,
        wanted,
        held: mut loaded,
    } = draft;
    let mut causes = Vec::new();
    for wanted in wanted {
        let bytes = registration::artifact(deps, &wanted.artifact).await?;
        match registration::fit(deps.runtime.as_ref(), &bytes, &wanted.settings).await {
            Ok(fit) => {
                loaded.insert(wanted.code, fit);
            }
            Err(unfit) => causes.push(unfit.cause(&wanted.name, wanted.proposed)),
        }
    }
    if !causes.is_empty() {
        return Err(RegistryError::Rejected(causes));
    }
    Ok(Target {
        expected,
        write,
        loaded,
    })
}

impl Registry {
    /// The registry's state with the accepted registrations read as the control plane holds
    /// them now; nothing is followed.
    ///
    /// Every operation starts from it: a change is prepared, checked and planned on the latest
    /// registration, whichever one this node has followed through.
    pub(super) async fn read(&self) -> Result<MutexGuard<'_, State>, RegistryError> {
        let mut state = self.state.lock().await;
        state.read(self.deps.store.unfollowed().await?);
        Ok(state)
    }

    /// Try now to move this node to the target of the accepted registrations it has not
    /// followed through, and publish what the node then runs.
    ///
    /// The target is tried whether or not it was tried before: what kept the node back may
    /// have changed. The registry tries by itself when it starts, when the open secrets
    /// change, when a registration it offered is accepted and before a rollback, and the
    /// kernel has it try a registration the control plane applies here. This is for whoever
    /// asks beyond that: an apply that has nothing to register.
    ///
    /// The target's code is obtained and loaded and its new uses are probed outside the
    /// registry's lock, and the target is admitted and written while the node is still as it
    /// was read from; when it is not, the target is read again.
    ///
    /// A target that is not taken up leaves the node where it was, running what it ran; why
    /// is kept in the state for the status to show, with the registration that was the latest.
    /// A failure after the write leaves the references written and the view as last
    /// published. Nothing schedules another try.
    ///
    /// Fails with [`RegistryError::Stopped`] when `stop` ended the try while it obtained and
    /// loaded the target's code, which may wait for members this node does not reach. Nothing
    /// is written by then, and nothing is recorded. A stop that comes later lets the try
    /// finish.
    pub async fn catch_up(&self, stop: &CancellationToken) -> Result<(), RegistryError> {
        self.try_latest(Occasion::Renewed, stop).await
    }

    /// Try the target until one try ends with the node as the target was read from.
    async fn try_latest(
        &self,
        occasion: Occasion,
        stop: &CancellationToken,
    ) -> Result<(), RegistryError> {
        loop {
            match self.attempt(occasion, stop).await {
                Ok(()) => return Ok(()),
                Err(Untaken::Stale) => {}
                Err(Untaken::Refused(reason)) => return Err(reason),
                Err(Untaken::Stopped) => return Err(RegistryError::Stopped),
            }
        }
    }

    /// One try at the target as the accepted registrations give it now.
    ///
    /// A try that leaves the node behind the latest registration records why. A refusal of a
    /// target that is no longer the latest by then is of no account: the target is read again.
    async fn attempt(&self, occasion: Occasion, stop: &CancellationToken) -> Result<(), Untaken> {
        let (latest, begun) = {
            let mut state = self.read().await?;
            let latest = state.latest();
            let tried = |behind: &Behind| Some(behind.latest) == latest;
            if matches!(occasion, Occasion::Applied) && state.behind.as_ref().is_some_and(tried) {
                return Ok(());
            }
            (latest, self.begin(&mut state).await)
        };
        let outcome = match begun {
            Ok(Some((draft, brought))) => {
                let prepared = stop.run_until_cancelled(prepare(&self.deps, draft)).await;
                match prepared.ok_or(Untaken::Stopped)? {
                    Ok(target) => self.advance(target, brought).await,
                    Err(reason) => Err(reason.into()),
                }
            }
            Ok(None) => Ok(()),
            Err(reason) => Err(reason.into()),
        };
        if let Err(Untaken::Refused(reason)) = &outcome {
            let mut state = self.state.lock().await;
            if state.latest() != latest {
                return Err(Untaken::Stale);
            }
            stays(&mut state, latest, reason);
        }
        outcome
    }

    /// What a try does while it holds the registry's lock; the target left to put together
    /// outside it.
    ///
    /// The target comes with the configuration that runs in it, when it changes the one that
    /// runs. A target this node offered and admitted is written as admitted. A node with
    /// nothing left to follow has its references brought to rest.
    async fn begin(
        &self,
        state: &mut State,
    ) -> Result<Option<(Draft, Option<ConfigGeneration>)>, RegistryError> {
        if let Some(admitted) = state.admitted() {
            let target = admitted.clone();
            self.follow(state, target).await?;
            return Ok(None);
        }
        let Some(draft) = state.draft_unfollowed()? else {
            state.behind = None;
            self.rest(state, false).await?;
            return Ok(None);
        };
        let brought = draft
            .write
            .configuration
            .and_then(|id| state.intent.configurations.get(&id).cloned());
        Ok(Some((draft, brought)))
    }

    /// Admit `target` and move to it.
    ///
    /// `brought` is the configuration that runs in the target, when the target changes it.
    async fn advance(
        &self,
        target: Target,
        brought: Option<ConfigGeneration>,
    ) -> Result<(), Untaken> {
        let running = self.view().config.clone();
        let after = match &brought {
            Some(record) => configuration::admitted(&self.deps, record).await?,
            None => running.clone(),
        };
        let candidate = registration::candidate(
            &self.deps,
            &*self.state.lock().await,
            target,
            None,
            &after.uses,
        )?;
        self.probe(&candidate, &after.uses, &running.uses).await?;
        let mut state = self.state.lock().await;
        registration::admit(
            &self.deps,
            &state,
            &candidate,
            &after.uses,
            &running.uses,
            &after.kernel,
        )
        .await?;
        Ok(self.follow(&mut state, candidate.into_target()).await?)
    }

    /// Write an admitted target, bring the references to rest, publish, and release the
    /// artifacts nothing names any more.
    async fn follow(&self, state: &mut State, target: Target) -> Result<(), RegistryError> {
        write(&self.deps, state, target).await?;
        state.behind = None;
        let rested = self.rest(state, true).await;
        cleanup_artifacts(&self.deps, state).await;
        rested
    }

    /// Settle this node's references and publish; `moved` says a follow was just written.
    ///
    /// Nothing is published when the references were at rest and stay so. Recovery left
    /// unfinished by a failure is taken up here from the facts: a reference without loaded
    /// code is one.
    async fn rest(&self, state: &mut State, moved: bool) -> Result<(), RegistryError> {
        let rested = state.runs_loaded_code();
        let settled = settle::settle(&self.deps, state).await;
        if rested && !moved && matches!(settled, Ok(false)) {
            return Ok(());
        }
        // Something was written, or code that waited is loaded now. The view shows the state as
        // far as this got, so it never trails what the status reads beside it.
        let published = self.publish(state);
        settled.map(drop).and(published)
    }
}

/// Record why this node stays where it is while `latest` is accepted, unless it has followed
/// through it since.
fn stays(state: &mut State, latest: Option<RegistrationId>, reason: &RegistryError) {
    if let Some(latest) = latest.filter(|latest| state.followed_through() < Some(*latest)) {
        state.behind = Some(Behind {
            latest,
            reason: reason.clone(),
        });
    }
}

/// Have `registry` try to catch up now and after every change the store applies, until
/// `shutdown`.
///
/// This is how a node comes to run what another node registered. Only a latest registration the
/// node has not tried to follow through is tried, so other commands the control plane applies
/// do not repeat the probes of a node that stays behind.
///
/// A try in progress when `shutdown` comes ends at once while it obtains and loads the
/// target's code. Past that it is finished first: what a follow writes and what the registry
/// holds stay one.
pub(crate) async fn follow_applied(
    registry: Arc<Registry>,
    mut applied: watch::Receiver<Option<u64>>,
    shutdown: CancellationToken,
) {
    loop {
        match registry.try_latest(Occasion::Applied, &shutdown).await {
            Ok(()) | Err(RegistryError::Stopped) => {}
            Err(error) => tracing::warn!(%error, "this node stays behind the latest registration"),
        }
        tokio::select! {
            biased;
            () = shutdown.cancelled() => return,
            changed = applied.changed() => if changed.is_err() { return },
        }
    }
}
