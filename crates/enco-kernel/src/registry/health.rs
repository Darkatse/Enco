use super::*;
use crate::ActivationWrite;

impl Registry {
    /// Only the current trial's attributable failures change health; late reports, and reports
    /// about factory code, which is never on trial, are harmless.
    pub async fn report(
        &self,
        code: &CodeRef,
        verdict: Verdict,
        session: Option<SessionId>,
    ) -> Result<(), RegistryError> {
        let Some(generation) = code.generation() else {
            return Ok(());
        };
        let (failure, candidates) = {
            let mut state = self.state.lock().await;
            if !current_trial(&state, generation) {
                return Ok(());
            }
            let failure = match verdict {
                Verdict::Ok => {
                    self.record_success(&mut state, generation).await?;
                    return Ok(());
                }
                Verdict::Failed(failure)
                    if matches!(
                        failure.code.as_str(),
                        code::PLUGIN_TRAP | code::PLUGIN_CONTRACT
                    ) =>
                {
                    failure
                }
                Verdict::Failed(_) => return Ok(()),
            };
            let candidates =
                activation::candidates(&state, &state.node.plugins[&generation.id.plugin], None)?;
            (failure, candidates)
        };
        let mut recovery =
            activation::prepare(&self.deps, generation.id.plugin, candidates).await?;
        let mut state = self.state.lock().await;
        if !current_trial(&state, generation) {
            return Ok(());
        }
        let plugin = generation.id.plugin;
        let name = state.running_name(plugin).cloned().ok_or_else(|| {
            RegistryError::Intent(format!("plugin {plugin} on trial has no running name"))
        })?;
        let mut restored = state.node.plugins[&plugin].clone();
        restored.active = recovery.target.as_ref().map(|(reference, _)| *reference);
        restored.rollback_target = None;
        let mut failed = std::mem::take(&mut recovery.failed);
        failed.push((generation, failure.clone()));
        let rollback = RolledBack {
            plugin: name,
            from: generation,
            to: restored.active.map(PluginActivation::code),
            failure,
        };
        let text = notice(&rollback, state.factory.get(&plugin).copied());
        let event = session.map(|session| Event {
            id: EventId::new(),
            session,
            source: EventSource::Registry,
            body: EventBody::PluginRolledBack { text, rollback },
            received_at: self.deps.clock.now(),
        });
        let change = ActivationWrite {
            plugins: vec![restored],
            failed,
            event,
            ..ActivationWrite::default()
        };
        activation::commit(&self.deps, &mut state, &change).await?;
        state.loaded.extend(recovery.loaded());
        self.settle(&mut state).await?;
        cleanup_artifacts(&self.deps, &state).await;
        Ok(())
    }

    async fn record_success(
        &self,
        state: &mut State,
        generation: GenerationCode,
    ) -> Result<(), RegistryError> {
        let successes = state.trial_successes.entry(generation).or_default();
        *successes += 1;
        if *successes == crate::TRIAL_CALLS {
            self.deps.store.promote(generation).await?;
            state.node.health.insert(generation, Health::Healthy);
            self.publish(state)?;
        }
        Ok(())
    }
}

/// Whether the generation is on trial on this node and is its plugin's current code.
fn current_trial(state: &State, generation: GenerationCode) -> bool {
    state.node.health.get(&generation) == Some(&Health::Trial)
        && state.active(generation.id.plugin) == Some(CodeRef::from(generation))
}

/// The notice the model reads: what failed, what runs now, and that nothing registered changed.
///
/// `factory` is this host's factory code for the plugin.
fn notice(rollback: &RolledBack, factory: Option<ContentHash>) -> String {
    let from = CodeRef::from(rollback.from).code;
    let cause = format!(
        "{} failed on trial with {} ({}: {})",
        rollback.plugin,
        described(from, factory),
        rollback.failure.code,
        rollback.failure.message
    );
    let outcome = match rollback.to {
        Some(code) => format!(
            "{cause} and was rolled back to {}.",
            described(code, factory)
        ),
        None => format!("{cause}; nothing earlier can run, so it is stopped."),
    };
    format!(
        "[plugin rolled back] {outcome} Registration {} and the files in the home are unchanged.",
        rollback.from.id.registration
    )
}

/// Names a plugin's code for the model and the owner, saying which host shipped factory code.
///
/// It reads `registration 15`, `this host's factory code`, or `another host's factory code with
/// the settings of registration 15`.
///
/// `factory` is this host's factory code for the plugin, absent when it ships none.
pub fn described(code: PluginCode, factory: Option<ContentHash>) -> String {
    let host = |artifact: ContentHash| {
        if Some(artifact) == factory {
            "this host's factory code"
        } else {
            "another host's factory code"
        }
    };
    match code {
        PluginCode::Generation {
            registration,
            factory: None,
        } => format!("registration {registration}"),
        PluginCode::Generation {
            registration,
            factory: Some(artifact),
        } => format!(
            "{} with the settings of registration {registration}",
            host(artifact)
        ),
        PluginCode::Factory { artifact } => host(artifact).into(),
    }
}
