//! One path for source, configuration and factory code: prepare a change, offer it to the
//! control plane, and follow through it on this node once it is accepted.
use super::follow::Target;
use super::*;
use crate::RegistrationDecision;
mod fit;
pub(super) use fit::fit;
mod offer;
pub(super) use offer::{Candidate, Offer, admit, candidate, drafted, offer};
mod prepare;
pub(super) use prepare::{artifact, obtained, plan, prepare};

/// What a plan, a target or a rollback was read from: the latest registration accepted, the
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

    pub fn matches(&self, state: &State) -> bool {
        *self == Self::capture(state)
    }

    /// The number a registration planned on it carries.
    pub fn next(&self) -> RegistrationId {
        RegistrationId(self.latest.map_or(1, |latest| latest.0 + 1))
    }

    /// Whether this node is where it was and runs what it ran, whatever was accepted since.
    pub fn references_stand(&self, state: &State) -> bool {
        self.followed == state.followed_through()
            && self.config == state.node.configuration
            && self.plugins == state.node.plugins
    }
}

/// Why a target was not taken up.
pub(super) enum Untaken {
    /// This node is no longer as the target was read from, so the target is to be read again.
    Stale,
    /// The target cannot be put together here, was not admitted, or could not be written.
    Refused(RegistryError),
    /// Whoever waited for the target told the try to stop, before anything was written.
    Stopped,
}

impl From<RegistryError> for Untaken {
    fn from(reason: RegistryError) -> Self {
        Self::Refused(reason)
    }
}

impl From<StoreError> for Untaken {
    fn from(reason: StoreError) -> Self {
        Self::Refused(reason.into())
    }
}

impl Untaken {
    /// The failure of a registration whose target was not taken up: one planned on a node that
    /// has changed since is to be planned again.
    pub fn of_registration(self) -> RegistryError {
        match self {
            Self::Stale => RegistryError::Conflict("registration".into()),
            Self::Refused(reason) => reason,
            Self::Stopped => RegistryError::Stopped,
        }
    }
}

/// A registration this node offered, with the target it was admitted as the end of.
pub(super) struct Admitted {
    /// What the control plane records when it accepts.
    pub registration: Registration,
    /// The target the node moves to once the registration is accepted, while the node is
    /// still as it was when it admitted it.
    pub target: Target,
}

/// Read how the control plane decided the registration offered as `command`: the number it was
/// accepted under.
///
/// The offer is forgotten, unless the command was accepted or may still be: an accepted
/// registration keeps its own until this node has followed through it.
pub(super) async fn accepted(
    deps: &RegistryDeps,
    state: &mut State,
    command: CommandId,
    decision: Result<RegistrationDecision, StoreError>,
) -> Result<RegistrationId, RegistryError> {
    let refused = match decision {
        Ok(RegistrationDecision::Accepted { registration }) => return Ok(registration),
        Err(error @ StoreError::Undecided { .. }) => return Err(error.into()),
        Ok(RegistrationDecision::NotNext) => RegistryError::Conflict("registration".into()),
        Err(error) => error.into(),
    };
    state.offers.remove(&command);
    Err(cleanup_failed_write(deps, state, refused).await)
}

impl Registry {
    /// Check the same rename candidate before the host moves its source directory.
    pub async fn check_rename(
        &self,
        name: &PluginName,
        to: &PluginName,
    ) -> Result<(), RegistryError> {
        let state = self.read().await?;
        let after = self.configuration_after(&state).await?;
        let identities = state.registered_identities(&self.deps.factory);
        prepare::check_rename(&self.deps, &state, &identities, Some(&after), name, to)
    }

    /// The configuration that runs here once this node has followed through every accepted
    /// registration.
    ///
    /// That is the last one those it has not followed through bring, else the one that runs
    /// now. A configuration it has yet to run is checked as a registration that brings it is.
    async fn configuration_after(&self, state: &State) -> Result<ActiveConfig, RegistryError> {
        let brought = state
            .unfollowed()
            .rev()
            .find_map(|record| state.intent.configurations.get(&record.id));
        match brought {
            Some(record) => configuration::admitted(&self.deps, record).await,
            None => Ok(self.view().config.clone()),
        }
    }

    /// Validate a change, offer every part of it to the control plane as one registration, and
    /// follow through the accepted registration on this node.
    ///
    /// The change is admitted on this node as the end of the target it would then move to: the
    /// accepted registrations it has not followed through, and this one. So the node moves to
    /// all of them in one follow, and a node that stays behind for what only it can see may
    /// register what repairs it.
    ///
    /// The control plane accepts it only while the registration it was planned on is still the
    /// latest. An accepted registration this node could not follow through or publish is
    /// returned all the same, and says so.
    pub async fn register(
        &self,
        request: RegistrationRequest,
    ) -> Result<Registered, RegistryError> {
        let plan = {
            // The request was prepared a while ago: a registration accepted since makes its
            // base stale, which planning then refuses.
            let state = self.read().await?;
            let after = self.configuration_after(&state).await?;
            let running = self.view().config.uses.clone();
            plan(&self.deps, &state, Some(&after), running, request).await?
        };
        let prepared = prepare(&self.deps, plan).await?;
        let (registration, draft) =
            drafted(&*self.state.lock().await, &prepared, self.deps.clock.now())?;
        let target = catch_up::prepare(&self.deps, draft).await?;
        let uses = &prepared.plan.declaration.uses;
        let candidate = candidate(
            &self.deps,
            &*self.state.lock().await,
            target,
            Some(registration.record()),
            uses,
        )
        .map_err(Untaken::of_registration)?;
        let probes = self
            .probe(&candidate, uses, &prepared.plan.previous_uses)
            .await?;
        let Offer {
            command,
            changes,
            users,
        } = {
            let mut state = self.state.lock().await;
            offer(&self.deps, &mut state, &prepared, &registration, candidate).await?
        };
        // The control plane decides outside this registry's lock.
        let decision = self.deps.store.register(command, &registration).await;
        let id = {
            let mut state = self.state.lock().await;
            accepted(&self.deps, &mut state, command, decision).await?
        };
        // The registration stands from here on: what fails now is reported with the result,
        // and nothing stops the node on its way to what it offered.
        let unfollowed = self.catch_up(&CancellationToken::new()).await.err();
        if let Some(error) = &unfollowed {
            tracing::error!(%error, registration = %id, "registration accepted and not run");
        }
        let warnings = cleanup_artifacts(&self.deps, &*self.state.lock().await)
            .await
            .into_iter()
            .collect();
        let (registration, generations, configuration, _) = registration.into_parts();
        Ok(Registered {
            registration,
            changes,
            generations,
            configuration,
            probes,
            users,
            unfollowed,
            warnings,
        })
    }

    /// Make one real call for each endpoint use a target's configuration adds or changes for
    /// this node; the first that fails refuses the target.
    ///
    /// `uses` are those of the configuration the target brings, `previous` those of the one
    /// that runs now; a target that brings none adds no use. Each call goes to the code that
    /// would serve the use once this node has moved to the target. A use whose call reads a
    /// secret this node cannot open, the plugin's own or the endpoint's, is refused without a
    /// call.
    pub(super) async fn probe(
        &self,
        candidate: &Candidate,
        uses: &[Use],
        previous: &[Use],
    ) -> Result<Vec<Probe>, RegistryError> {
        let mut probes = Vec::new();
        if !candidate.changes_configuration() {
            return Ok(probes);
        }
        let mut checked: Vec<&Use> = Vec::new();
        let view = self.view();
        let open = self.deps.secrets.current();
        for usage in uses {
            let UseTarget::Endpoint { endpoint, need } = &usage.target else {
                continue;
            };
            // A service is called only from the nodes it is in effect on.
            if !view.exports.in_effect(endpoint) {
                continue;
            }
            if previous
                .iter()
                .chain(checked.iter().copied())
                .any(|earlier| earlier.same_call(usage))
            {
                continue;
            }
            let (code, loaded) = match candidate.serving(&endpoint.plugin) {
                Some(Ok(serving)) => serving,
                Some(Err(_)) => return Err(rejected(admission::plugin_unavailable(usage))),
                None => return Err(rejected(admission::unknown_plugin(usage))),
            };
            // A probe is a real call: it reads the plugin's fixed secrets and the endpoint's.
            if let Some(secret) = loaded
                .secrets
                .iter()
                .chain(&endpoint.settings.secret)
                .find(|secret| open.get(secret).is_none())
            {
                return Err(rejected(Cause::UseSecret {
                    user: usage.user.clone(),
                    target: usage.reference(),
                    secret: secret.clone(),
                }));
            }
            let unserved = |failure| {
                rejected(Cause::Use {
                    user: usage.user.clone(),
                    target: usage.reference(),
                    failure,
                })
            };
            let outcome = match probe::call(loaded, endpoint, need).await {
                Ok(result) => {
                    // Only code on trial takes the verdict; a candidate does not run yet.
                    self.report(&code, result.verdict, None).await?;
                    result.outcome
                }
                Err(failure) => Err(failure),
            };
            outcome.map_err(unserved)?;
            probes.push(Probe {
                user: usage.user.clone(),
                endpoint: endpoint.name.clone(),
            });
            checked.push(usage);
        }
        Ok(probes)
    }
}
