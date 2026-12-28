//! What the replica that leads keeps true: the Raft group has the Space's members, those the owner
//! named vote, and a full node that votes leads.
//!
//! Each is reached from the state as it is, whoever led before and wherever it stopped. That way
//! a change that a crash or a new leader cut short is completed by whoever leads next.
use super::{KnownNodes, ReplicaId, TypeConfig, replica::Replica};
use crate::following::Following;
use enco_core::NodeId;
use openraft::{
    ChangeMembers, EmptyNode,
    async_runtime::watch::WatchReceiver,
    errors::{ChangeMembershipError, ClientWriteError, RaftError},
    raft::ReadPolicy,
    type_config::alias::MembershipOf,
};
use std::{collections::BTreeSet, sync::Arc, time::Duration};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// How long the leader waits before it tries again what it could not complete.
const PAUSE: Duration = Duration::from_secs(1);

/// The one thing the leader has to do next.
#[derive(Debug, PartialEq, Eq)]
enum Duty {
    /// Have exactly `replicas` in the group, and exactly `voters` vote.
    Change {
        replicas: BTreeSet<ReplicaId>,
        voters: BTreeSet<ReplicaId>,
    },
    /// Have one of these lead instead.
    StepDown { successors: BTreeSet<ReplicaId> },
}

/// What the replica of `leader` has to do while it leads `group` in a Space of `nodes`; none when
/// everything is as it should be.
///
/// A witness holds none of the content that commands name, so it steps down before anything else. A
/// full node that is to vote no more completes the change first.
fn duty(leader: NodeId, group: &MembershipOf<TypeConfig>, nodes: &KnownNodes) -> Option<Duty> {
    // Before the founding is applied there is no member the group could follow.
    if nodes.members.is_empty() {
        return None;
    }
    let of = |nodes: &BTreeSet<NodeId>| nodes.iter().copied().map(ReplicaId::of).collect();
    let full: BTreeSet<_> = nodes.full_nodes().map(|full| full.node).collect();
    if !full.contains(&leader) {
        let voting = group.voter_ids();
        return Some(Duty::StepDown {
            successors: voting.filter(|voter| full.contains(&voter.node)).collect(),
        });
    }
    let replicas: BTreeSet<_> = nodes
        .members
        .iter()
        .map(|member| ReplicaId::of(member.node))
        .collect();
    let voters: BTreeSet<_> = of(&nodes.voters);
    let in_group = group.nodes().map(|(replica, _)| replica);
    if !in_group.eq(&replicas) || *group.get_joint_config() != [voters.clone()] {
        return Some(Duty::Change { replicas, voters });
    }
    (!nodes.voters.contains(&leader)).then(|| Duty::StepDown {
        successors: of(&nodes.voters.intersection(&full).copied().collect()),
    })
}

/// What the leader set out to do is not done yet, and is tried again after a pause.
struct NotYet;

/// This node's replica, as it leads from time to time.
pub(super) struct Leading {
    replica: Replica,
    nodes: watch::Receiver<Arc<KnownNodes>>,
}

impl Leading {
    /// Have `replica` do what falls to the one that leads, whenever it does, until shutdown.
    pub(super) fn start(replica: Replica) -> Following {
        let nodes = replica.published.applied_nodes();
        Following::start(|stop| Self { replica, nodes }.run(stop))
    }

    async fn run(mut self, stop: CancellationToken) {
        let mut roles = self.replica.raft.server_metrics();
        loop {
            // Marked as seen before the state is read: what changes from then on is looked at
            // again.
            self.nodes.borrow_and_update();
            roles.borrow_and_update();
            let done = tokio::select! {
                biased;
                () = stop.cancelled() => return,
                done = self.lead() => done,
                // What it waits for as the leader need not come about once another leads.
                () = self.replica.leads_no_more() => Ok(()),
            };
            let pause = async {
                match done {
                    Ok(()) => std::future::pending().await,
                    Err(NotYet) => tokio::time::sleep(PAUSE).await,
                }
            };
            tokio::select! {
                () = stop.cancelled() => return,
                Ok(()) = self.nodes.changed() => {}
                changed = roles.changed() => if changed.is_err() {
                    return;
                },
                () = pause => {}
            }
        }
    }

    /// Do what falls to the leader, when this replica leads.
    async fn lead(&self) -> Result<(), NotYet> {
        let Replica { node, raft, .. } = &self.replica;
        while self.replica.leads() {
            // Whoever led before may have decided what this replica has not applied yet. It has
            // once it read as far as its own first entry.
            let current = raft.ensure_linearizable(ReadPolicy::ReadIndex).await;
            current.map_err(|_| NotYet)?;
            let nodes = self.nodes.borrow().clone();
            let group = self.group().await?;
            match duty(*node, &group, &nodes) {
                None => return Ok(()),
                Some(Duty::Change { replicas, voters }) => self.change(replicas, voters).await?,
                Some(Duty::StepDown { successors }) => return self.step_down(&successors).await,
            }
        }
        Ok(())
    }

    /// The group as the log of this replica has it, which is what counts for the leader.
    async fn group(&self) -> Result<MembershipOf<TypeConfig>, NotYet> {
        let raft = &self.replica.raft;
        let read =
            raft.with_raft_state(|state| state.membership_state.effective().membership().clone());
        read.await.map_err(|_| NotYet)
    }

    /// Have exactly `replicas` in the group, and exactly `voters` vote.
    async fn change(
        &self,
        replicas: BTreeSet<ReplicaId>,
        voters: BTreeSet<ReplicaId>,
    ) -> Result<(), NotYet> {
        let replicas = replicas.into_iter().map(|replica| (replica, EmptyNode {}));
        let changes = ChangeMembers::Batch(vec![
            ChangeMembers::ReplaceAllNodes(replicas.collect()),
            ChangeMembers::ReplaceAllVoters(voters),
        ]);
        let changed = self.replica.raft.change_membership(changes, true).await;
        changed.map(|_| ()).map_err(|error| {
            let expected = matches!(
                &error,
                RaftError::Fatal(_)
                    | RaftError::APIError(
                        ClientWriteError::ForwardToLeader(_)
                            | ClientWriteError::LogEntryDiscarded(_)
                            | ClientWriteError::ChangeMembershipError(
                                ChangeMembershipError::InProgress(_)
                                    | ChangeMembershipError::UncommittedLeaderLog(_),
                            ),
                    )
            );
            if !expected {
                tracing::error!(%error, "the Raft group does not follow the Space's members");
            }
            NotYet
        })
    }

    /// Ask one of `successors` that has the whole log to lead instead; it may take several times.
    ///
    /// While it is asked nothing is decided here, and no one hears from this replica, so the
    /// voters elect another by themselves when the one asked does not come to lead.
    async fn step_down(&self, successors: &BTreeSet<ReplicaId>) -> Result<(), NotYet> {
        let ready = {
            let metrics = self.replica.raft.metrics();
            let metrics = metrics.borrow_watched();
            let mut replicated = metrics.replication.iter().flatten();
            replicated
                .find(|(replica, last)| {
                    let last = last.as_ref().map(|last| last.index());
                    successors.contains(replica) && last == metrics.last_log_index
                })
                .map(|(replica, _)| replica.clone())
        };
        if let Some(ready) = ready {
            // A replica that has stopped leads no more, which ends this as well.
            let _ = self.replica.raft.trigger().transfer_leader(ready).await;
        }
        Err(NotYet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enco_core::{EndpointId, IdentityKey, Member, MemberKind, SealingKey};
    use openraft::Membership;

    /// The Space's nodes: `full` and `witnesses`, of which `voters` are to vote.
    fn space(full: &[NodeId], witnesses: &[NodeId], voters: &[NodeId]) -> KnownNodes {
        let member = |node: NodeId, kind: MemberKind| Member {
            node,
            name: format!("node-{node}").to_lowercase().parse().unwrap(),
            kind,
            identity_key: IdentityKey::new("identity key".into()),
            endpoint: EndpointId::new("endpoint".into()),
            addresses: Default::default(),
            relay: None,
        };
        let key = || MemberKind::full(SealingKey::new("sealing key".into()));
        let full = full.iter().map(|&node| member(node, key()));
        let witnesses = witnesses
            .iter()
            .map(|&node| member(node, MemberKind::Witness));
        KnownNodes {
            members: full.chain(witnesses).collect(),
            voters: voters.iter().copied().collect(),
            ..KnownNodes::default()
        }
    }

    fn replicas(nodes: &[NodeId]) -> BTreeSet<ReplicaId> {
        nodes.iter().copied().map(ReplicaId::of).collect()
    }

    fn group(voters: &[&[NodeId]], all: &[NodeId]) -> MembershipOf<TypeConfig> {
        let voters = voters.iter().map(|voters| replicas(voters)).collect();
        Membership::new_with_defaults(voters, replicas(all))
    }

    #[test]
    fn the_leader_completes_a_change_of_the_voters_before_it_steps_down_and_a_witness_only_steps_down()
     {
        let [vps, homelab, vps2, witness] = [(); 4].map(|()| NodeId::new());
        let all = [vps, homelab, vps2, witness];
        let new = [homelab, vps2, witness];
        let nodes = space(&[vps, homelab, vps2], &[witness], &new);
        let change = Duty::Change {
            replicas: replicas(&all),
            voters: replicas(&new),
        };
        // Whoever leads completes a change of the voters, one that stopped halfway as well.
        for (leader, voters) in [
            (vps, &[&[vps][..]][..]),
            (homelab, &[&[vps], &new]),
            (vps, &[&[vps], &new]),
        ] {
            let halfway = group(voters, &all);
            assert_eq!(duty(leader, &halfway, &nodes).as_ref(), Some(&change));
        }
        let settled = group(&[&new], &all);
        let step_down = |nodes: &[NodeId]| {
            let successors = replicas(nodes);
            Some(Duty::StepDown { successors })
        };
        assert_eq!(duty(vps, &settled, &nodes), step_down(&[homelab, vps2]));
        assert_eq!(duty(homelab, &settled, &nodes), None);
        // A witness steps down at once, for a full node whose vote counts now.
        assert_eq!(duty(witness, &settled, &nodes), step_down(&[homelab, vps2]));
        let halfway = group(&[&[vps, homelab, witness], &new], &all);
        assert_eq!(
            duty(witness, &halfway, &nodes),
            step_down(&[vps, homelab, vps2])
        );
    }
}
