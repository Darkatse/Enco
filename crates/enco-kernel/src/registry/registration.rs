//! The one path of a registration: plan it, admit the target it ends on this node, and offer it
//! to the control plane; the node then catches up with it.
use super::target::{Candidate, NewCall, Target};
use super::*;
use crate::RegistrationDecision;
use std::collections::BTreeSet;
mod plan;
pub(super) use plan::{Plan, plan};

/// A registration this node offered, with the target it was admitted as the end of.
pub(super) struct Offer {
    /// What the control plane records when it accepts.
    pub registration: Arc<Registration>,
    /// The target the node moves to once the registration is accepted, while the node is
    /// still as it was when it admitted it.
    pub target: Target,
}

/// Plan the registration `request` makes, and check the target it ends on this node; nothing is
/// written.
pub(super) async fn prepare(
    deps: &RegistryDeps,
    state: &Mutex<State>,
    request: RegistrationRequest,
) -> Result<(Plan, Candidate), RegistryError> {
    let mut held = state.lock().await;
    // The request was prepared a while ago: a registration accepted since makes its base stale,
    // which planning then refuses.
    held.read(deps.store.unfollowed().await?);
    let plan = plan(deps, &held.history, request).await?;
    let draft = held.draft(&plan.history, plan.registration.id)?;
    drop(held);
    let candidate = draft.check(deps, state, &plan.brought).await?;
    Ok((plan, candidate))
}

/// Offer the registration of `plan`, which ends `target`, to the control plane; fails unless it
/// is accepted.
///
/// It is not offered while a Session may still read a profile it removes.
///
/// Its command is derived from the tool call of an Agent that offers it, so the call's Session
/// finds the decision after a crash; otherwise it is taken once.
///
/// The bytes it brings are written first, and kept by cleanup while it is offered. An accepted
/// one joins the history and stays offered until this node has followed through it, and so does
/// one that may have been accepted. Any other is forgotten.
pub(super) async fn offer(
    deps: &RegistryDeps,
    state: &Mutex<State>,
    plan: &Plan,
    target: Target,
) -> Result<(), RegistryError> {
    check_profiles_unused(deps, &plan.removed_profiles).await?;
    let registration = &plan.registration;
    let call = registration.initiator.call();
    let command = call.map_or_else(CommandId::new, CommandId::tool_call);
    let offer = Offer {
        registration: registration.clone(),
        target,
    };
    state.lock().await.offers.insert(command, offer);
    let decided = async {
        for bytes in plan.brought.values() {
            deps.store.put_artifact(bytes).await?;
        }
        // The control plane decides outside the registry's lock.
        deps.store.register(command, registration).await
    };
    let refused = match decided.await {
        Ok(RegistrationDecision::Accepted { .. }) => {
            state.lock().await.history.add(registration.clone());
            return Ok(());
        }
        Err(error) if error.decision_unknown() => return Err(error.into()),
        Ok(RegistrationDecision::NotNext) => RegistryError::NotNext,
        Err(error) => error.into(),
    };
    let mut state = state.lock().await;
    state.offers.remove(&command);
    Err(cleanup_failed_write(deps, &state, refused).await)
}

/// Check that no unarchived Session this node knows may still read one of `removed`, the profiles
/// a registration takes out of the configuration.
///
/// It keeps whoever offers the registration from stranding a Session in sight, and holds nothing
/// afterwards: one that comes to name the profile later, or whose copy here does not show it yet,
/// starts a Round that fails with `profile.unknown`.
async fn check_profiles_unused(
    deps: &RegistryDeps,
    removed: &BTreeSet<ProfileName>,
) -> Result<(), RegistryError> {
    let in_use = deps.store.profiles_in_use().await?.into_iter();
    let causes: Vec<_> = in_use
        .filter(|(profile, _)| removed.contains(profile))
        .map(|(profile, sessions)| Cause::ProfileInUse { profile, sessions })
        .collect();
    if causes.is_empty() {
        Ok(())
    } else {
        Err(RegistryError::Rejected(causes))
    }
}

impl Registry {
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
        let (plan, candidate) = prepare(&self.deps, &self.state, request).await?;
        let probes = self.probe(&candidate.new_calls).await?;
        let target = candidate.admit(&*self.state.lock().await)?;
        offer(&self.deps, &self.state, &plan, target).await?;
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

    /// How the control plane decided the registration that the tool call `call` offered; none when
    /// no decision on one is known here.
    pub async fn registration_decision(
        &self,
        call: CallId,
    ) -> Result<Option<RegistrationDecision>, RegistryError> {
        // The command [`offer`] derives from the call.
        let command = CommandId::tool_call(call);
        Ok(self.deps.store.registration_decision(command).await?)
    }

    /// Make each of `calls` to a model service; the first that fails refuses the target.
    ///
    /// A call that reads a secret this node cannot open, the plugin's own or the endpoint's, is
    /// refused without being made.
    pub(super) async fn probe(&self, calls: &[NewCall]) -> Result<Vec<Probe>, RegistryError> {
        let mut probes = Vec::new();
        let open = self.deps.secrets.current();
        for call in calls {
            let NewCall {
                user,
                endpoint,
                need,
                loaded,
                running,
            } = call;
            let target = ConfigEntry::Endpoint {
                endpoint: endpoint.name.clone(),
            };
            // A probe is a real call: it reads the plugin's fixed secrets and the endpoint's.
            if let Some(secret) = loaded
                .secrets
                .iter()
                .chain(&endpoint.settings.secret)
                .find(|secret| open.get(secret).is_none())
            {
                return Err(rejected(Cause::UseSecret {
                    user: user.clone(),
                    target,
                    secret: secret.clone(),
                }));
            }
            let unserved = |failure| {
                rejected(Cause::Use {
                    user: user.clone(),
                    target,
                    failure,
                })
            };
            let outcome = match probe::call(loaded, endpoint, need).await {
                Ok(result) => {
                    if let Some(code) = running {
                        self.report(code, result.verdict, None).await?;
                    }
                    result.outcome
                }
                Err(failure) => Err(failure),
            };
            outcome.map_err(unserved)?;
            probes.push(Probe {
                user: user.clone(),
                endpoint: endpoint.name.clone(),
            });
        }
        Ok(probes)
    }
}
