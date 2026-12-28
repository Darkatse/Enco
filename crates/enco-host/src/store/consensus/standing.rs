//! Whether a command of this node can be decided now, as far as this node can tell.
//!
//! One judgement serves whoever asks: the status shows it, a command that is submitted goes by it,
//! and the node a command is handed to takes it by the same. It goes by the newest records of the
//! Space's nodes that this one has seen, and by whether the one that leads still confirms it.
use super::{Quorums, replica::Replica};
use crate::link::{Apart, DialFailure, LinkState, is_connected};
use enco_core::NodeId;
use enco_kernel::{Missing, MissingNode, Unavailable};
use std::collections::{BTreeMap, BTreeSet};

/// What a command of this node meets now.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Standing {
    /// This node's replica has stopped, for this reason: no decision reaches this node any more.
    Stopped { reason: String },
    /// This is the node that leads, and it takes commands: another one, which is there, or this
    /// node itself while a majority is there.
    LedBy(NodeId),
    /// Enough voters are there to have one of them lead, and none that is there leads yet; `away`
    /// leads and is not there, as far as this node knows.
    Unled { away: Option<NodeId> },
    /// Too few voters are there: without some of `missing` nothing can be decided.
    TooFew { missing: BTreeSet<NodeId> },
}

/// How `this` node, whose replica runs, stands while `leader` leads, as far as it knows.
///
/// `there` holds for the nodes this one can count on. The log and the commands go between a node
/// and the leader directly, so a leader that is not there takes nothing even while enough voters
/// are. Whether another node that leads has a majority is for that node to say.
fn standing(
    this: NodeId,
    leader: Option<NodeId>,
    quorums: &Quorums,
    there: impl Fn(NodeId) -> bool,
) -> Standing {
    let missing = quorums.missing(&there);
    match leader {
        Some(leader) if there(leader) && (leader != this || missing.is_empty()) => {
            Standing::LedBy(leader)
        }
        away if missing.is_empty() => Standing::Unled { away },
        _ => Standing::TooFew { missing },
    }
}

/// Why this node cannot count on a node it stands with as `link` does.
fn why(link: Option<&LinkState>) -> Missing {
    match link {
        Some(LinkState::Apart(
            Apart::Dialing {
                failed: Some(DialFailure::SpaceVersion { ours, theirs }),
            }
            | Apart::Awaited {
                failed: Some(DialFailure::SpaceVersion { ours, theirs }),
            },
        )) => Missing::SpaceVersion {
            ours: ours.0,
            theirs: theirs.0,
        },
        _ => Missing::NotConnected,
    }
}

impl Replica {
    /// How this node stands now, as `links` have the other members.
    pub(super) fn standing(&self, links: &BTreeMap<NodeId, LinkState>) -> Standing {
        self.standing_with(self.leader(), |node| self.reaches(links, node))
    }

    /// How this node stands while `leader` leads and it can count on the nodes that `there` holds
    /// for.
    ///
    /// A witness that leads takes no command: it holds no content, and leads only until it has
    /// brought a full node what the node lacks of the log. Nor does a leader that has no vote in
    /// newer records than this node has applied: another took over, and this node missed it. Nor
    /// does another node that leads without a majority, which this one can tell by that it is not
    /// confirmed any more.
    pub(super) fn standing_with(
        &self,
        leader: Option<NodeId>,
        there: impl Fn(NodeId) -> bool,
    ) -> Standing {
        if let Some(reason) = self.stopped() {
            return Standing::Stopped { reason };
        }
        let nodes = self.published.newest_nodes();
        let nodes = nodes.borrow();
        let missed_some = nodes.as_of > self.published.applied_nodes().borrow().as_of;
        let takes_commands = |leader: &NodeId| {
            let leads_for_a_moment = self.witness && *leader == self.node;
            let counted_on = *leader == self.node || self.lease.is_confirmed_lately();
            !leads_for_a_moment && counted_on && (!missed_some || nodes.quorums.include(*leader))
        };
        let leader = leader.filter(takes_commands);
        standing(self.node, leader, &nodes.quorums, there)
    }

    /// Why the control plane takes no command from this node now, as `links` have the other
    /// members.
    ///
    /// None while it takes them, and while it will as soon as one of the voters that are there
    /// leads.
    pub(super) fn unavailable(&self, links: &BTreeMap<NodeId, LinkState>) -> Option<Unavailable> {
        let missing = match self.standing(links) {
            Standing::Stopped { reason } => return Some(Unavailable::Stopped { reason }),
            Standing::LedBy(_) | Standing::Unled { away: None } => return None,
            Standing::Unled { away: Some(away) } => BTreeSet::from([away]),
            Standing::TooFew { missing } => missing,
        };
        self.out_of_reach(&missing, links, &BTreeMap::new())
    }

    /// Whether this node can ask `node` for something now, as `links` say: they are connected, or
    /// it is this node itself.
    pub(super) fn reaches(&self, links: &BTreeMap<NodeId, LinkState>, node: NodeId) -> bool {
        node == self.node || is_connected(links, node)
    }

    /// That this node misses `missing`, each with why; none when it misses none.
    ///
    /// `stopped` are those that answered that their replica has stopped, and `links` tell of the
    /// rest.
    pub(super) fn out_of_reach(
        &self,
        missing: &BTreeSet<NodeId>,
        links: &BTreeMap<NodeId, LinkState>,
        stopped: &BTreeMap<NodeId, String>,
    ) -> Option<Unavailable> {
        let missing = missing.iter().filter_map(|node| {
            let why = match stopped.get(node) {
                Some(reason) => Missing::Stopped {
                    reason: reason.clone(),
                },
                None => why(links.get(node)),
            };
            // Whoever votes was a member before, so its record is among those this goes by. There
            // may be none yet of a node that joined and came to lead while this one was away.
            let node = self.exchange.member_name(*node)?;
            Some(MissingNode { node, why })
        });
        let missing: Vec<_> = missing.collect();
        (!missing.is_empty()).then_some(Unavailable::OutOfReach { missing })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::consensus::ReplicaId;

    #[test]
    fn a_command_goes_to_the_one_that_leads_waits_for_one_or_fails_for_want_of_voters() {
        let [vps, homelab, witness, mac] = [(); 4].map(|()| NodeId::new());
        let voters = |nodes: &[NodeId]| nodes.iter().copied().map(ReplicaId::of).collect();
        let three = Quorums::of(&[voters(&[vps, homelab, witness])]);
        let changing = Quorums::of(&[voters(&[vps]), voters(&[vps, homelab, witness])]);
        let alone = Quorums::of(&[voters(&[vps])]);
        let too_few = |missing: &[NodeId]| Standing::TooFew {
            missing: missing.iter().copied().collect(),
        };
        for (this, leader, quorums, there, expected) in [
            // The one that leads takes commands as long as a majority is there, itself included.
            (
                vps,
                Some(vps),
                &three,
                &[vps, witness][..],
                Standing::LedBy(vps),
            ),
            (vps, Some(vps), &three, &[vps], too_few(&[homelab, witness])),
            (vps, Some(vps), &alone, &[vps], Standing::LedBy(vps)),
            // Another member needs the leader alone, which is what it hears the log from.
            (mac, Some(vps), &three, &[mac, vps], Standing::LedBy(vps)),
            (
                mac,
                Some(vps),
                &three,
                &[mac, homelab, witness],
                Standing::Unled { away: Some(vps) },
            ),
            (
                mac,
                Some(vps),
                &three,
                &[mac, homelab],
                too_few(&[vps, witness]),
            ),
            (mac, Some(vps), &alone, &[mac], too_few(&[vps])),
            // Enough voters elect a leader by themselves.
            (
                homelab,
                None,
                &three,
                &[homelab, witness],
                Standing::Unled { away: None },
            ),
            (homelab, None, &three, &[homelab], too_few(&[vps, witness])),
            // While the voters change, a majority of both lists is needed.
            (
                homelab,
                None,
                &changing,
                &[homelab, witness],
                too_few(&[vps]),
            ),
        ] {
            let found = standing(this, leader, quorums, |node| there.contains(&node));
            assert_eq!(found, expected, "led by {leader:?}, with {there:?} there");
        }
    }
}
