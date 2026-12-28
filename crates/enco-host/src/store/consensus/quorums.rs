//! Whose votes decide a command now.
use super::ReplicaId;
use enco_core::NodeId;
use enco_space::is_majority;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The lists of voters in force in the Raft group, of each of which a majority is needed.
///
/// There is one, or while who votes is being changed, the one before beside the new one. Of the
/// replica of a node that has joined no Space yet there is none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quorums(Vec<BTreeSet<NodeId>>);

impl Quorums {
    /// The voters of `configurations`, those of the group in force.
    pub(super) fn of(configurations: &[BTreeSet<ReplicaId>]) -> Self {
        let nodes = |voters: &BTreeSet<ReplicaId>| voters.iter().map(|voter| voter.node).collect();
        Self(configurations.iter().map(nodes).collect())
    }

    /// Whether exactly `voters` vote, so that no change of them is under way.
    pub(in crate::store) fn settled_on(&self, voters: &BTreeSet<NodeId>) -> bool {
        self.0.as_slice() == std::slice::from_ref(voters)
    }

    /// Whether the vote of `node` counts, before a change of the voters or after it.
    pub(in crate::store) fn include(&self, node: NodeId) -> bool {
        self.0.iter().any(|voters| voters.contains(&node))
    }

    /// The voters it takes besides those that `there` holds for: every other one on a list of
    /// which they are no majority; none when they decide by themselves.
    pub(super) fn missing(&self, there: impl Fn(NodeId) -> bool) -> BTreeSet<NodeId> {
        let mut missing = BTreeSet::new();
        for voters in &self.0 {
            let away: Vec<_> = voters
                .iter()
                .copied()
                .filter(|node| !there(*node))
                .collect();
            if !is_majority(voters.len() - away.len(), voters) {
                missing.extend(away);
            }
        }
        missing
    }
}
