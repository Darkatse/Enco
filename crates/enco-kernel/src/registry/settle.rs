//! Settling: what every write of this node's references is followed by.
//!
//! Following a registration, the owner's rollback and a failed trial each leave references
//! that may name code not loaded here, or factory code another host shipped. Settling loads or
//! recovers the first and aligns the second, in the one order in which each sees what the other
//! left.
use super::*;
use std::collections::BTreeSet;

/// Bring this node's references to rest; whether anything was written.
///
/// At rest each runs loaded code, and none runs another host's factory code that admission
/// lets it leave.
///
/// Aligning admits against what runs, so what runs is loaded or recovered first. A stale
/// reference whose bytes cannot load here waits for aligning instead: aligning carries its
/// settings over to this host's bytes, where recovery would drop them. One that aligning leaves
/// recovers after it. Recovery may land on another host's factory code, which aligns in turn;
/// that alignment moves only to loaded code, so nothing is left to recover after it.
///
/// A failure leaves the references as far as this got.
pub(super) async fn settle(deps: &RegistryDeps, state: &mut State) -> Result<bool, RegistryError> {
    let waiting: BTreeSet<_> = state.stale(&state.node.plugins).into_keys().collect();
    let mut wrote = activation::restore(deps, state, &waiting).await?;
    wrote |= align::align(deps, state).await?;
    if activation::restore(deps, state, &BTreeSet::new()).await? {
        align::align(deps, state).await?;
        wrote = true;
    }
    Ok(wrote)
}

impl Registry {
    /// Settle and publish after recovery moved this node's references.
    ///
    /// The view is published whatever settling does.
    pub(super) async fn settle(&self, state: &mut State) -> Result<(), RegistryError> {
        let settled = settle(&self.deps, state).await.map(drop);
        let published = self.publish(state);
        settled.and(published)
    }
}
