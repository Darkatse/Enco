//! One path for source, configuration and factory code: prepare a change, offer it to the
//! control plane, and follow it on this node once it is accepted.
use super::*;
use crate::RegistrationDecision;
mod fit;
pub(super) use fit::fit;
mod offer;
pub(super) use offer::{Candidate, Offer, candidate, offer};
mod prepare;
pub(super) use prepare::{Prepared, artifact, plan, prepare};

/// What a plan or a rollback was prepared against: the latest registration this node followed
/// and its references.
///
/// The choices a plan makes read them, so a plan is offered only while they are unchanged. It
/// holds only references, not a second copy of immutable history.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Expected {
    next: RegistrationId,
    config: Option<RegistrationId>,
    plugins: BTreeMap<PluginId, PluginRecord>,
}

impl Expected {
    pub fn capture(state: &State) -> Self {
        Self {
            next: state.next_registration(),
            config: state.node.configuration,
            plugins: state.node.plugins.clone(),
        }
    }
    pub fn matches(&self, state: &State) -> bool {
        *self == Self::capture(state)
    }
}

/// Read how the control plane decided the registration offered as `command`: the number it was
/// accepted under.
///
/// The artifacts staged for it are released, unless the command may still be accepted: a
/// decided registration keeps its own until this node follows it.
pub(super) async fn accepted(
    deps: &RegistryDeps,
    state: &mut State,
    command: CommandId,
    decision: Result<RegistrationDecision, StoreError>,
) -> Result<RegistrationId, RegistryError> {
    let refused = match decision {
        Ok(RegistrationDecision::Accepted { registration }) => {
            state.staged.remove(&command);
            return Ok(registration);
        }
        Err(error @ StoreError::Undecided { .. }) => return Err(error.into()),
        Ok(RegistrationDecision::NotNext) => RegistryError::Conflict("registration".into()),
        Err(error) => error.into(),
    };
    state.staged.remove(&command);
    Err(cleanup_failed_write(deps, state, refused).await)
}

impl Registry {
    /// Check the same rename candidate before the host moves its source directory.
    pub async fn check_rename(
        &self,
        name: &PluginName,
        to: &PluginName,
    ) -> Result<(), RegistryError> {
        let state = self.current().await?;
        let view = self.view();
        let identities = state.registered_identities(&self.deps.factory);
        prepare::check_rename(
            &self.deps,
            &state,
            &identities,
            Some(&view.config),
            name,
            to,
        )
    }

    /// Validate a change, offer every part of it to the control plane as one registration, and
    /// follow the accepted registration on this node.
    ///
    /// The control plane accepts it only while the registration it was planned on is still the
    /// latest. An accepted registration this node could not follow, load or publish is returned
    /// all the same, and says so.
    pub async fn register(
        &self,
        request: RegistrationRequest,
    ) -> Result<Registered, RegistryError> {
        let plan = {
            // The request was prepared a while ago: a registration accepted since makes its
            // base stale, which planning then refuses.
            let state = self.current().await?;
            let view = self.view();
            plan(&self.deps, &state, Some(&view.config), request).await?
        };
        let mut prepared = prepare(&self.deps, plan).await?;
        let candidate = candidate(&self.deps, &*self.state.lock().await, &prepared)?;
        self.probe_registration(&mut prepared, &candidate).await?;
        let Offer {
            command,
            registration,
            loaded,
            changes,
            probes,
            users,
        } = {
            let mut state = self.state.lock().await;
            offer(&self.deps, &mut state, prepared, candidate).await?
        };
        // The control plane decides outside this registry's lock.
        let decision = self.deps.store.register(command, &registration).await;
        let mut state = self.state.lock().await;
        let id = accepted(&self.deps, &mut state, command, decision).await?;
        // The registration stands from here on: what fails now is reported with the result.
        let unfollowed = self.catch_up(&mut state, loaded).await.err().map(|error| {
            tracing::error!(%error, registration = %id, "registration accepted and not run");
            error.to_string()
        });
        let warnings = cleanup_artifacts(&self.deps, &state)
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

    /// Make one real call for each endpoint use a new configuration adds or changes and that is
    /// in effect on this node; the first that fails rejects the registration.
    ///
    /// Each call goes to the code that would serve the use once this node has caught up with the
    /// candidate. A use whose call reads a secret this node cannot open, the plugin's own or the
    /// endpoint's, is rejected without a call.
    async fn probe_registration(
        &self,
        prepared: &mut Prepared,
        candidate: &Candidate,
    ) -> Result<(), RegistryError> {
        if prepared.plan.configuration.is_none() {
            return Ok(());
        }
        let mut checked: Vec<Use> = Vec::new();
        let view = self.view();
        let open = self.deps.secrets.current();
        for usage in &prepared.plan.declaration.uses {
            let UseTarget::Endpoint { endpoint, need } = &usage.target else {
                continue;
            };
            // A service is called only from the nodes it is in effect on.
            if !view.exports.in_effect(endpoint) {
                continue;
            }
            if prepared
                .plan
                .previous_uses
                .iter()
                .chain(checked.iter())
                .any(|previous| previous.same_call(usage))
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
            prepared.probes.push(Probe {
                user: usage.user.clone(),
                endpoint: endpoint.name.clone(),
            });
            checked.push(usage.clone());
        }
        Ok(())
    }
}
