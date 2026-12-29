//! How commands about the Space's members are decided: joining, removing one, what one declares of
//! itself, who votes, and which are away.
use super::{ControlWrite, Founded};
use crate::{
    BeginAbsenceRejection, EndAbsenceRejection, JoinRejection, Joined, MemberRecord, MemberState,
    Outcome, RelayChange, Removal, RemoveMemberRejection, Resealed, SetVotersRejection,
    UpdateMemberRejection, is_majority,
};
use enco_core::{
    AbsenceId, Addresses, DateTime, Member, NodeId, Relay, SecretName, SecretRecord, Uptime, Utc,
};
use std::collections::{BTreeMap, BTreeSet};

impl Founded {
    pub(super) fn join(
        &self,
        member: &Member,
        secrets: &BTreeMap<SecretName, Resealed>,
    ) -> Outcome<Joined, JoinRejection> {
        if let Some(recorded) = self.members.get(&member.node) {
            return match recorded.current() {
                None => Outcome::Rejected(JoinRejection::Removed),
                Some(recorded) if recorded == member => Outcome::Accepted {
                    value: Joined::Already,
                    writes: Vec::new(),
                },
                Some(_) => Outcome::Rejected(JoinRejection::MemberDiffers),
            };
        }
        if self.name_taken(member) {
            return Outcome::Rejected(JoinRejection::NameTaken);
        }
        if let Some(relay) = &member.relay
            && self.relay_taken(member.node, relay)
        {
            return Outcome::Rejected(JoinRejection::RelayTaken);
        }
        let mut full = self.full_nodes();
        full.extend(member.as_full().map(|joining| joining.node));
        let resealed = match self.reseal(secrets, &full) {
            Ok(resealed) => resealed,
            Err(rejection) => return Outcome::Rejected(JoinRejection::Reseal(rejection)),
        };
        let joined = ControlWrite::Member(MemberRecord {
            member: member.clone(),
            state: MemberState::Following,
            absences: Vec::new(),
        });
        Outcome::Accepted {
            value: Joined::Now,
            writes: [joined].into_iter().chain(resealed).collect(),
        }
    }

    pub(super) fn remove_member(
        &self,
        node: NodeId,
        at: DateTime<Utc>,
        secrets: &BTreeMap<SecretName, Resealed>,
    ) -> Outcome<(), RemoveMemberRejection> {
        match self.members.get(&node).map(|record| &record.state) {
            None => return Outcome::Rejected(RemoveMemberRejection::UnknownMember),
            Some(MemberState::Voting) => return Outcome::Rejected(RemoveMemberRejection::Votes),
            Some(MemberState::Removed(_)) => {
                return Outcome::Accepted {
                    value: (),
                    writes: Vec::new(),
                };
            }
            Some(MemberState::Following) => {}
        }
        let mut full = self.full_nodes();
        full.remove(&node);
        let resealed = match self.reseal(secrets, &full) {
            Ok(resealed) => resealed,
            Err(rejection) => return Outcome::Rejected(RemoveMemberRejection::Reseal(rejection)),
        };
        let opens = |secret: &SecretRecord| {
            let sealed = secret.sealed.as_ref();
            sealed.is_some_and(|sealed| sealed.to.contains(&node))
        };
        let opened = self.secrets.values().filter(|secret| opens(secret));
        let removal = Removal {
            at,
            secrets: opened
                .map(|secret| (secret.name.clone(), secret.version))
                .collect(),
        };
        let mut writes = Vec::new();
        if self.absent(node).is_none() {
            writes.push(ControlWrite::BeginAbsence { node, since: at });
        }
        writes.push(ControlWrite::RemoveMember { node, removal });
        writes.extend(resealed);
        Outcome::Accepted { value: (), writes }
    }

    pub(super) fn update_member(
        &self,
        node: NodeId,
        addresses: Option<&Addresses>,
        relay: &RelayChange<Relay>,
        uptime: Option<Uptime>,
    ) -> Outcome<(), UpdateMemberRejection> {
        let Some(member) = self.members.get(&node).and_then(MemberRecord::current) else {
            return Outcome::Rejected(UpdateMemberRejection::UnknownMember);
        };
        let addresses = addresses.unwrap_or(&member.addresses);
        let relay = match relay {
            RelayChange::Keep => member.relay.as_ref(),
            RelayChange::Run(relay) if self.relay_taken(node, relay) => {
                let url = relay.url.clone();
                return Outcome::Rejected(UpdateMemberRejection::RelayTaken { url });
            }
            RelayChange::Run(relay) => Some(relay),
            RelayChange::Stop => None,
        };
        let uptime = match (uptime, member.as_full()) {
            (None, _) => None,
            (Some(_), None) => return Outcome::Rejected(UpdateMemberRejection::Witness),
            (Some(uptime), Some(full)) => (uptime != full.uptime).then_some(uptime),
        };
        let moved = *addresses != member.addresses || relay != member.relay.as_ref();
        let reachability = moved.then(|| ControlWrite::Reachability {
            node,
            addresses: addresses.clone(),
            relay: relay.cloned(),
        });
        let uptime = uptime.map(|uptime| ControlWrite::Uptime { node, uptime });
        Outcome::Accepted {
            value: (),
            writes: reachability.into_iter().chain(uptime).collect(),
        }
    }

    pub(super) fn set_voters(&self, voters: &BTreeSet<NodeId>) -> Outcome<(), SetVotersRejection> {
        let nodes: BTreeSet<_> = voters
            .iter()
            .filter(|node| !self.is_member(**node))
            .copied()
            .collect();
        if !nodes.is_empty() {
            return Outcome::Rejected(SetVotersRejection::NotMembers { nodes });
        }
        if voters.len().is_multiple_of(2) {
            return Outcome::Rejected(SetVotersRejection::Even);
        }
        // A majority without a full node could decide commands, and no node of it could hold what
        // a registration names.
        if !is_majority(self.full_nodes().intersection(voters).count(), voters) {
            return Outcome::Rejected(SetVotersRejection::TooManyWitnesses);
        }
        let changed = self.voters();
        let changed = changed.symmetric_difference(voters);
        Outcome::Accepted {
            value: (),
            writes: changed
                .map(|&node| ControlWrite::Vote {
                    node,
                    votes: voters.contains(&node),
                })
                .collect(),
        }
    }

    pub(super) fn begin_absence(
        &self,
        node: NodeId,
        since: DateTime<Utc>,
    ) -> Outcome<AbsenceId, BeginAbsenceRejection> {
        let record = self.members.get(&node);
        let Some(record) = record.filter(|record| record.current().is_some()) else {
            return Outcome::Rejected(BeginAbsenceRejection::UnknownMember);
        };
        if record.absent().is_some() {
            return Outcome::Rejected(BeginAbsenceRejection::AbsentAlready);
        }
        Outcome::Accepted {
            value: AbsenceId {
                node,
                number: record.absences.len() as u64 + 1,
            },
            writes: vec![ControlWrite::BeginAbsence { node, since }],
        }
    }

    pub(super) fn end_absence(
        &self,
        absence: AbsenceId,
        at: DateTime<Utc>,
    ) -> Outcome<(), EndAbsenceRejection> {
        let node = absence.node;
        if !self.is_member(node) {
            return Outcome::Rejected(EndAbsenceRejection::UnknownMember);
        }
        if self.absent(node) != Some(absence) {
            return Outcome::Rejected(EndAbsenceRejection::NotAbsent);
        }
        Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::EndAbsence { node, at }],
        }
    }

    /// Whether `node` is in `absence` now: whoever goes on in its place goes by that alone, whether
    /// it is with a tree or with a channel account.
    pub(super) fn is_away_in(&self, node: NodeId, absence: AbsenceId) -> bool {
        self.absent(node) == Some(absence)
    }

    /// The absence `node` is in; none while it is there, and when it has no record.
    pub(super) fn absent(&self, node: NodeId) -> Option<AbsenceId> {
        self.members.get(&node)?.absent()
    }

    /// The members that are to vote.
    pub(super) fn voters(&self) -> BTreeSet<NodeId> {
        let votes = |record: &&MemberRecord| record.state == MemberState::Voting;
        let voting = self.members.values().filter(votes);
        voting.map(|record| record.member.node).collect()
    }

    /// The Space's members now, in node-identity order.
    pub(super) fn current(&self) -> impl Iterator<Item = &Member> {
        self.members.values().filter_map(MemberRecord::current)
    }

    /// The members that are full nodes now: those that may hold trees, and that every secret is
    /// sealed to.
    pub(super) fn full_nodes(&self) -> BTreeSet<NodeId> {
        let full = self.current().filter_map(Member::as_full);
        full.map(|full| full.node).collect()
    }

    /// Whether a member has the name `member` asks for.
    pub(super) fn name_taken(&self, member: &Member) -> bool {
        self.current().any(|taken| taken.name == member.name)
    }

    /// Whether a member other than `node` runs a relay at the URL of `relay`.
    pub(super) fn relay_taken(&self, node: NodeId, relay: &Relay) -> bool {
        self.current().any(|member| {
            member.node != node
                && member
                    .relay
                    .as_ref()
                    .is_some_and(|its| its.url == relay.url)
        })
    }
}
