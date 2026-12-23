//! One path for source, configuration and factory code: prepare a change, offer it to the
//! control plane, and follow through it on this node once it is accepted.
use super::follow::Target;
use super::*;
use crate::RegistrationDecision;
mod fit;
pub(super) use fit::{artifact, fit};
mod offer;
pub(super) use offer::{Candidate, admit, candidate, offer};
mod plan;
pub(super) use plan::{Brought, Plan, plan};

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

    pub fn matches(&self, state: &State) -> bool {
        *self == Self::capture(state)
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
    pub registration: Arc<Registration>,
    /// The target the node moves to once the registration is accepted, while the node is
    /// still as it was when it admitted it.
    pub target: Target,
}

/// Take in how the control plane decided the registration offered as `command`.
///
/// An accepted one joins the history, and its offer is kept until this node has followed
/// through it. The offer is kept as well when the command may have been accepted; otherwise it
/// is forgotten. Fails unless the registration was accepted.
pub(super) async fn accepted(
    deps: &RegistryDeps,
    state: &mut State,
    command: CommandId,
    decision: Result<RegistrationDecision, SubmitError>,
) -> Result<(), RegistryError> {
    let refused = match decision {
        Ok(RegistrationDecision::Accepted { .. }) => {
            if let Some(offer) = state.offers.get(&command) {
                state.history.add(offer.registration.clone());
            }
            return Ok(());
        }
        Err(error) if error.decision_unknown() => return Err(error.into()),
        Ok(RegistrationDecision::NotNext) => RegistryError::Conflict("registration".into()),
        Err(error) => error.into(),
    };
    state.offers.remove(&command);
    Err(cleanup_failed_write(deps, state, refused).await)
}

impl Registry {
    /// Check `request` as [`Registry::register`] does before it makes a real call; nothing is
    /// written.
    ///
    /// The host asks before a step that has to come first, such as moving the directory of a
    /// plugin it renames.
    pub async fn check(&self, request: RegistrationRequest) -> Result<(), RegistryError> {
        let (_, candidate) = self.candidate_of(request).await?;
        admit(&self.deps, &*self.state.lock().await, &candidate)
            .await
            .map_err(Untaken::of_registration)
    }

    /// The registration `request` makes, with the target it ends as this node would run it.
    async fn candidate_of(
        &self,
        request: RegistrationRequest,
    ) -> Result<(Plan, Candidate), RegistryError> {
        let (plan, draft) = {
            // The request was prepared a while ago: a registration accepted since makes its
            // base stale, which planning then refuses.
            let state = self.read().await?;
            let plan = plan(&self.deps, &state.history, request).await?;
            let draft = state.draft(&plan.history, plan.registration.id)?;
            (plan, draft)
        };
        let target = catch_up::prepare(&self.deps, draft, &plan.brought).await?;
        let state = self.state.lock().await;
        let candidate = candidate(&self.deps, &state, &plan.history, target)
            .map_err(Untaken::of_registration)?;
        drop(state);
        Ok((plan, candidate))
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
        let (plan, candidate) = self.candidate_of(request).await?;
        let probes = self.probe(&candidate).await?;
        let command = {
            let mut state = self.state.lock().await;
            offer(&self.deps, &mut state, &plan, candidate).await?
        };
        // The control plane decides outside this registry's lock.
        let decision = self.deps.store.register(command, &plan.registration).await;
        accepted(&self.deps, &mut *self.state.lock().await, command, decision).await?;
        // The registration stands from here on: what fails now is reported with the result,
        // and nothing stops the node on its way to what it offered.
        let unfollowed = self.catch_up(&CancellationToken::new()).await.err();
        if let Some(error) = &unfollowed {
            let registration = plan.registration.id;
            tracing::error!(%error, %registration, "registration accepted and not run");
        }
        let state = self.state.lock().await;
        Ok(Registered {
            changes: state.changes(&plan.registration, &self.deps.owners)?,
            warnings: cleanup_artifacts(&self.deps, &state)
                .await
                .into_iter()
                .collect(),
            registration: Arc::unwrap_or_clone(plan.registration),
            probes,
            unfollowed,
        })
    }

    /// Make each new call of `candidate` to a model service; the first that fails refuses the
    /// target.
    ///
    /// Each call goes to the code that would serve the use once this node has moved to the
    /// target. A use whose call reads a secret this node cannot open, the plugin's own or the
    /// endpoint's, is refused without a call.
    pub(super) async fn probe(&self, candidate: &Candidate) -> Result<Vec<Probe>, RegistryError> {
        let mut probes = Vec::new();
        let open = self.deps.secrets.current();
        for (usage, endpoint, need) in candidate.new_calls() {
            let (code, loaded) = match candidate.serving(&endpoint.plugin) {
                Some(Ok(serving)) => serving,
                Some(Err(_)) => return Err(rejected(admission::plugin_unavailable(usage))),
                None => return Err(rejected(admission::plugin_not_running(usage))),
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
                    target: usage.entry(),
                    secret: secret.clone(),
                }));
            }
            let unserved = |failure| {
                rejected(Cause::Use {
                    user: usage.user.clone(),
                    target: usage.entry(),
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
        }
        Ok(probes)
    }
}
