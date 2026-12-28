//! A node's record among the Space's members: how it stands, when it was away, and what its removal
//! leaves in it.
use enco_core::{Absence, AbsenceId, DateTime, Member, SecretName, SecretRecord, Utc};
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
    /// Every time it was out of contact with the rest of the Space, in order. Only the last may not
    /// have ended, and that of a removed node never does.
    pub absences: Vec<Absence>,
}

/// How a node stands in the Space.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MemberState {
    /// A member that votes on the order of commands, as the founder does until others are named.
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
    /// Every Space secret whose value the node could open then, with the value's version: no later
    /// record takes that back.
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

    /// The absence the node is in; none while it is there.
    pub fn absent(&self) -> Option<AbsenceId> {
        let last = self.absences.last()?;
        last.back_at.is_none().then_some(AbsenceId {
            node: self.member.node,
            number: self.absences.len() as u64,
        })
    }

    /// The record of `absence`; none when the node was never in it.
    pub fn absence(&self, absence: AbsenceId) -> Option<&Absence> {
        let index = usize::try_from(absence.number.checked_sub(1)?).ok()?;
        (absence.node == self.member.node).then(|| self.absences.get(index))?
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
