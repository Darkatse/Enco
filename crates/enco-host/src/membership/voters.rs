//! Naming the members that vote on what the control plane decides.
use super::{Membership, names_of};
use crate::{link::is_connected, store::KnownNodes};
use enco_core::{Member, NodeName, Uptime};
use enco_kernel::{ControlError, StoreError, SubmitError, name_list};
use enco_space::{SetVotersRejection, indispensable_voters, voting_members};
use serde::Serialize;

/// The members that vote once the owner named them, and what there is to know about them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NamedVoters {
    /// Those that are to vote, in the order the control plane lists the members.
    pub voters: Vec<NodeName>,
    /// Whether the change is still under way, so that those that voted before are needed as well.
    pub changing: bool,
    /// The voters without which the others cannot decide anything, since they do not reach one
    /// another.
    pub indispensable: Vec<NodeName>,
    /// The voters whose machines are often offline.
    pub often_offline: Vec<NodeName>,
}

/// Why who votes was not changed.
#[derive(Debug, thiserror::Error)]
pub enum VotersError {
    /// Some of the names are no member's.
    #[error(
        "{} not in the Space; its members are {}",
        are(names),
        name_list(members)
    )]
    NotMembers {
        /// The names that are no member's, at least one.
        names: Vec<NodeName>,
        /// The names the members have.
        members: Vec<NodeName>,
    },
    /// Some of the named members are not connected with this node.
    #[error(
        "{} not connected with this node now; every node you name has to be, or your Space may stop deciding as soon as the change is made",
        are(names)
    )]
    NotConnected {
        /// The members, at least one.
        names: Vec<NodeName>,
    },
    /// An even number of nodes was named.
    #[error(
        "name an odd number of nodes; with two, both have to be in contact for anything to be decided, so two are less reliable than one"
    )]
    Even,
    /// Half of the named nodes or more only vote.
    #[error(
        "more than half of the nodes that vote have to be full nodes, and {} not; name more full nodes, or fewer witnesses",
        are(witnesses)
    )]
    TooManyWitnesses {
        /// The named nodes that only vote, at least one.
        witnesses: Vec<NodeName>,
    },
    /// This node has no decision of the control plane on it.
    #[error(transparent)]
    Control(#[from] ControlError),
    /// This node's store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<SubmitError> for VotersError {
    fn from(error: SubmitError) -> Self {
        match error {
            SubmitError::Control(error) => Self::Control(error),
            SubmitError::Store(error) => Self::Store(error),
        }
    }
}

/// `nodes` as the subject of a sentence, with its verb: "`a` is", or "`a` and `b` are".
fn are(nodes: &[NodeName]) -> String {
    let verb = if nodes.len() == 1 { "is" } else { "are" };
    format!("{} {verb}", name_list(nodes))
}

impl Membership {
    /// Have exactly the members named `voters` vote on what the control plane decides; those that
    /// vote then.
    ///
    /// It answers once they do. A change that takes longer is recorded all the same and goes on by
    /// itself, which the answer says. Every node named has to be connected with this one: the
    /// change takes a majority of them, and the control plane could stop at once without it. The
    /// log does not say who is connected, so the node that proposes the change sees to it.
    pub async fn set_voters(&self, voters: &[NodeName]) -> Result<NamedVoters, VotersError> {
        let space = self.store.space();
        let nodes = space.applied_nodes();
        let members = &nodes.members;
        let is_member = |name: &NodeName| members.iter().any(|member| member.name == *name);
        if !voters.iter().all(is_member) {
            let names = voters.iter().filter(|name| !is_member(name));
            return Err(VotersError::NotMembers {
                names: names.cloned().collect(),
                members: names_of(members),
            });
        }
        let named = members.iter();
        let named = named.filter(|member| voters.contains(&member.name));
        let (this, links) = (self.store.member().node, space.links());
        let apart = named
            .clone()
            .filter(|member| member.node != this && !is_connected(&links, member.node));
        let apart = names_of(apart);
        if !apart.is_empty() {
            return Err(VotersError::NotConnected { names: apart });
        }
        let to_vote = named.clone().map(|member| member.node).collect();
        match space.set_voters(to_vote).await? {
            Ok(()) => {}
            Err(SetVotersRejection::Even) => return Err(VotersError::Even),
            Err(SetVotersRejection::TooManyWitnesses) => {
                return Err(VotersError::TooManyWitnesses {
                    witnesses: names_of(named.filter(|member| member.as_full().is_none())),
                });
            }
            // One of them was removed since this node read the members.
            Err(SetVotersRejection::NotMembers { nodes }) => {
                return Err(VotersError::NotMembers {
                    names: names_of(named.filter(|member| nodes.contains(&member.node))),
                    members: names_of(&space.applied_nodes().members),
                });
            }
        }
        space.until_voters_settled().await;
        Ok(NamedVoters::of(&space.applied_nodes()))
    }
}

impl NamedVoters {
    /// Those that vote as `nodes` has them.
    fn of(nodes: &KnownNodes) -> Self {
        let (members, voters) = (&nodes.members, &nodes.voters);
        let is_often_offline = |voter: &&Member| {
            let full = voter.as_full();
            full.is_some_and(|full| full.uptime == Uptime::OftenOffline)
        };
        Self {
            voters: names_of(voting_members(members, voters)),
            changing: nodes.voters_changing(),
            indispensable: names_of(indispensable_voters(members, voters)),
            often_offline: names_of(voting_members(members, voters).filter(is_often_offline)),
        }
    }
}
