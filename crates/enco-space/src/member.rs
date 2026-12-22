//! A node's record among the Space's members, and what its removal leaves in it.
use crate::SecretRecord;
use enco_core::{DateTime, Member, SecretName, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A node that is or was a member of the Space, and how it stands in it.
///
/// Records are never dropped, since roots and registrations name the nodes they came from. A
/// removed node keeps its record and gives up its name and its relay's URL.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MemberRecord {
    /// What the node brought to the Space, with where it last declared to be reached.
    pub member: Member,
    /// How it stands in the Space.
    pub state: MemberState,
}

/// How a node stands in the Space.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MemberState {
    /// A member that votes on the order of commands, as the founder does.
    Voting,
    /// A member that takes the commands in their order and has no vote, as a node that joins
    /// does.
    Following,
    /// No member any more. It does not become one again: its machine joins as another node.
    Removed(Removal),
}

/// The removal of a member.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Removal {
    /// The time the removal records.
    pub at: DateTime<Utc>,
    /// Every Space secret that held a value then, with the value's version: the node could open
    /// it, and no later record takes that back.
    pub secrets: BTreeMap<SecretName, u64>,
}

impl MemberRecord {
    /// The node as a member; none once it was removed.
    pub fn current(&self) -> Option<&Member> {
        match self.state {
            MemberState::Voting | MemberState::Following => Some(&self.member),
            MemberState::Removed(_) => None,
        }
    }
}

impl Removal {
    /// The names among `secrets`, the Space's records, that still hold a value the removed node
    /// could open: one neither replaced nor removed since.
    pub fn still_known<'a>(
        &self,
        secrets: impl IntoIterator<Item = &'a SecretRecord>,
    ) -> impl Iterator<Item = &'a SecretName> {
        // A removal of the value counts as a version, so an equal version is an equal value.
        secrets
            .into_iter()
            .filter(|secret| self.secrets.get(&secret.name) == Some(&secret.version))
            .map(|secret| &secret.name)
    }
}
