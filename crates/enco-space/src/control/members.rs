//! How commands about the Space's members are decided: joining, removing one, and where one is
//! reached.
use super::{ControlWrite, Founded};
use crate::{
    JoinRejection, Joined, MemberRecord, MemberState, Outcome, Removal, RemoveMemberRejection,
    Resealed, SetReachabilityRejection,
};
use enco_core::{Addresses, DateTime, Member, NodeId, Relay, SecretName, Utc};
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
        let members = self.current().map(|member| member.node);
        let resealed = match self.reseal(secrets, members.chain([member.node]).collect()) {
            Ok(resealed) => resealed,
            Err(rejection) => return Outcome::Rejected(JoinRejection::Reseal(rejection)),
        };
        let joined = ControlWrite::Member(MemberRecord {
            member: member.clone(),
            state: MemberState::Following,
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
        let remaining: BTreeSet<_> = self
            .current()
            .map(|member| member.node)
            .filter(|member| *member != node)
            .collect();
        let resealed = match self.reseal(secrets, remaining) {
            Ok(resealed) => resealed,
            Err(rejection) => return Outcome::Rejected(RemoveMemberRejection::Reseal(rejection)),
        };
        let removal = Removal {
            at,
            secrets: self
                .active_secrets()
                .map(|(name, secret)| (name.clone(), secret.version))
                .collect(),
        };
        let removed = ControlWrite::RemoveMember { node, removal };
        Outcome::Accepted {
            value: (),
            writes: [removed].into_iter().chain(resealed).collect(),
        }
    }

    pub(super) fn set_reachability(
        &self,
        node: NodeId,
        addresses: &Addresses,
        relay: Option<&Relay>,
    ) -> Outcome<(), SetReachabilityRejection> {
        let Some(current) = self.members.get(&node).and_then(MemberRecord::current) else {
            return Outcome::Rejected(SetReachabilityRejection::UnknownMember);
        };
        if let Some(relay) = relay
            && self.relay_taken(node, relay)
        {
            return Outcome::Rejected(SetReachabilityRejection::RelayTaken);
        }
        if &current.addresses == addresses && current.relay.as_ref() == relay {
            return Outcome::Accepted {
                value: (),
                writes: Vec::new(),
            };
        }
        Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::Reachability {
                node,
                addresses: addresses.clone(),
                relay: relay.cloned(),
            }],
        }
    }

    /// The Space's members now, in node-identity order.
    pub(super) fn current(&self) -> impl Iterator<Item = &Member> {
        self.members.values().filter_map(MemberRecord::current)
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
