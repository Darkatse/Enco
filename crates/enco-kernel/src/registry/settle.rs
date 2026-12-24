//! Settling: what every write of this node's references is followed by.
//!
//! The owner's rollback, a failed trial and a start on another host each leave references that
//! may name code not loaded here, or factory code another host shipped. Settling loads or
//! recovers the first and aligns the second, in the one order in which each sees what the other
//! left. A follow has taken along what aligns under it, and settling keeps why the rest does not.
use super::*;
use std::collections::BTreeSet;

/// Bring this node's references to rest.
///
/// Aligning admits against what runs, so what runs is loaded or recovered first. A stale
/// reference whose bytes cannot load here waits for aligning instead: aligning carries its
/// settings over to this host's bytes, where recovery would drop them. One that aligning leaves
/// recovers after it. Recovery may land on another host's factory code, which aligns in turn;
/// that alignment moves only to loaded code, so nothing is left to recover after it.
///
/// A failure leaves the references as far as this got.
pub(super) async fn settle(deps: &RegistryDeps, state: &mut State) -> Result<(), RegistryError> {
    let waiting = state.to_align(&state.node.plugins).into_keys().collect();
    recovery::restore(deps, state, &waiting).await?;
    align::align(deps, state).await?;
    if !state.runs_loaded_code() {
        recovery::restore(deps, state, &BTreeSet::new()).await?;
        align::align(deps, state).await?;
    }
    Ok(())
}

impl State {
    /// Whether settling has nothing to do: every plugin runs loaded code, and none runs another
    /// host's factory code that admission lets it leave.
    ///
    /// It is read from the references themselves, so a settling that failed is found unfinished.
    pub fn at_rest(&self) -> bool {
        let aligned = self.declined.is_some() || self.to_align(&self.node.plugins).is_empty();
        aligned && self.runs_loaded_code()
    }

    fn runs_loaded_code(&self) -> bool {
        let running = self.node.plugins.keys();
        running
            .filter_map(|plugin| self.active(*plugin))
            .all(|code| self.loaded.contains_key(&code))
    }
}

impl Registry {
    /// Settle this node's references and publish what it then runs.
    ///
    /// The view shows the state as far as settling got, so it never trails what the status reads
    /// beside it.
    pub(super) async fn settle(&self, state: &mut State) -> Result<(), RegistryError> {
        let settled = settle(&self.deps, state).await;
        let published = self.publish(state);
        settled.and(published)
    }
}
