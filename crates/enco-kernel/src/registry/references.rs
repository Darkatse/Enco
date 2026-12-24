//! Writing this node's references: what a follow moves, and what moves without a registration.
//!
//! Either write first keeps the factory code its references name as files, for a later host; one
//! that fails leaves none of them. The caller settles the references and publishes what the node
//! then runs.
use super::target::Target;
use super::*;
use crate::{ActivationWrite, FollowWrite, ReferenceWrite};

/// References that move without a registration, with the code loaded for them.
#[derive(Default)]
pub(super) struct Change {
    pub write: ActivationWrite,
    pub loaded: BTreeMap<CodeRef, Loaded>,
}

/// Follow through the registrations `target` ends, which was admitted on `state` as it is.
pub(super) async fn follow(
    deps: &RegistryDeps,
    state: &mut State,
    target: Target,
) -> Result<(), RegistryError> {
    let write = state.follow_write(target.through, target.moves);
    let written = async {
        factory::retain(deps, &write.references.plugins).await?;
        deps.store.follow(&write).await
    };
    if let Err(error) = written.await {
        return Err(cleanup_failed_write(deps, state, error.into()).await);
    }
    state.followed(write);
    state.loaded.extend(target.loaded);
    Ok(())
}

/// Move the references of `change`, as recovery, aligning and the owner's rollback do.
pub(super) async fn activate(
    deps: &RegistryDeps,
    state: &mut State,
    change: Change,
) -> Result<(), RegistryError> {
    let Change { write, loaded } = change;
    let written = async {
        factory::retain(deps, &write.references.plugins).await?;
        deps.store.activate(&write).await
    };
    if let Err(error) = written.await {
        return Err(cleanup_failed_write(deps, state, error.into()).await);
    }
    state.activated(write);
    state.loaded.extend(loaded);
    Ok(())
}

impl State {
    fn followed(&mut self, write: FollowWrite) {
        self.moved(write.references);
        self.node.replaced.insert(write.through, write.replaced);
        // A number the node has followed through is settled: the offer that carried it was
        // accepted and is now run, or another registration took the number.
        self.offers
            .retain(|_, offer| offer.registration.id > write.through);
    }

    fn activated(&mut self, write: ActivationWrite) {
        self.moved(write.references);
        let failed = write.failed.into_iter();
        self.node
            .health
            .extend(failed.map(|(code, failure)| (code, Health::Failed { failure })));
    }

    fn moved(&mut self, references: ReferenceWrite) {
        let plugins = references.plugins.into_iter();
        self.node
            .plugins
            .extend(plugins.map(|record| (record.id, record)));
        if let Some(configuration) = references.configuration {
            self.node.configuration = Some(configuration);
        }
        let trials = references.trials.into_iter();
        self.node
            .health
            .extend(trials.map(|code| (code, Health::Trial)));
    }
}
