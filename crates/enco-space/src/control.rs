//! The control plane's records as one value, pure command decisions, and the single fold.
mod fold;

use crate::{
    ArchiveRootRejection, Archived, Command, CommandBody, CreateRootRejection, Decided, Decision,
    FoundRejection, JoinRejection, Joined, Outcome, RegisterRejection, RemoveSecretRejection,
    Resealed, Root, RootRecord, SPACE_VERSION, Sealed, SetReachabilityRejection,
    SetSecretRejection, SpaceVersion,
};
use enco_core::{
    Addresses, CommandId, DateTime, IfTaken, Member, NodeId, Registration, RegistrationId, Relay,
    SecretName, SessionId, SessionName, Utc,
};
use std::collections::{BTreeMap, BTreeSet};

/// The control plane's records, folded from [`ControlWrite`] rows, as one value.
///
/// Unfounded until a [`ControlWrite::Version`] row is folded into [`Control::default`]. Commands
/// are decided against `&self` without mutation, and every state change enters through
/// [`Control::fold`]. Which commands were decided is not part of it: a batch takes that as input.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Control {
    /// The Space's records; absent until it is founded.
    space: Option<Founded>,
}

/// What a founded Space has recorded besides its decisions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Founded {
    version: SpaceVersion,
    /// The members' records, by node.
    members: BTreeMap<NodeId, Member>,
    roots: BTreeMap<SessionId, RootRecord>,
    registrations: Vec<Registration>,
    secrets: BTreeMap<SecretName, SecretRecord>,
}

/// A secret's name as it is recorded: the Space's by the control plane, a node's own by that node.
///
/// The name holds a value while `sealed` is present.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SecretRecord {
    /// The secret's name.
    pub name: SecretName,
    /// How often the name was set or removed, so a version never repeats; one after the first set.
    pub version: u64,
    /// The value, sealed to the nodes that can open it; none once it was removed.
    pub sealed: Option<Sealed>,
}

/// One row a decision adds to the control plane; the node writes it and folds it as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ControlWrite {
    /// The Space's version, written once when it is founded.
    Version(SpaceVersion),
    /// A new member of the Space: the founder, or a node that joined.
    Member(Member),
    /// Where a member is reached from now on, in place of the addresses and relay it declared.
    Reachability {
        /// The member whose record changes.
        node: NodeId,
        /// Where the other members dial it.
        addresses: Addresses,
        /// The relay it runs for the Space; none when it runs none.
        relay: Option<Relay>,
    },
    /// A new entry of the root directory, not archived.
    Root(Root),
    /// The archive of a listed root.
    ArchiveRoot {
        /// The archived root.
        root: SessionId,
        /// The time the archive records.
        at: DateTime<Utc>,
    },
    /// A registration and the content it brought, now the latest.
    Registration(Registration),
    /// A secret's new value or its removal, in place of the name's earlier record.
    Secret(SecretRecord),
    /// A secret's value sealed anew, in place of the sealed value its record holds; the record
    /// keeps its version.
    ResealSecret {
        /// The secret's name.
        name: SecretName,
        /// The value, sealed to the members as the command leaves them.
        sealed: Sealed,
    },
}

/// A [`ControlWrite`] row that breaks what the control plane's tables keep themselves, as
/// [`Control::fold`] lists it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid control-plane write: {0}")]
pub struct InvalidControlWrite(String);

impl InvalidControlWrite {
    fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

impl Control {
    /// Whether the Space has been founded.
    pub fn is_founded(&self) -> bool {
        self.space.is_some()
    }

    /// The root directory, in identity order; empty before the Space is founded.
    pub fn roots(&self) -> impl Iterator<Item = &RootRecord> {
        self.space.iter().flat_map(|space| space.roots.values())
    }

    /// One entry of the root directory; none when absent or before the Space is founded.
    pub fn root(&self, root: SessionId) -> Option<&RootRecord> {
        self.space.as_ref()?.roots.get(&root)
    }

    /// The members' records, in node-identity order; none before the Space is founded.
    pub fn members(&self) -> impl Iterator<Item = &Member> {
        self.space.iter().flat_map(|space| space.members.values())
    }

    /// The accepted registrations, in registration-number order; empty before the first.
    pub fn registrations(&self) -> &[Registration] {
        self.space
            .as_ref()
            .map_or(&[], |space| space.registrations.as_slice())
    }

    /// The latest accepted registration's number; none before the first.
    pub fn latest_registration(&self) -> Option<RegistrationId> {
        self.registrations().last().map(Registration::id)
    }

    /// Every secret's record, in name order; none before the Space is founded.
    pub fn secrets(&self) -> impl Iterator<Item = &SecretRecord> {
        self.space.iter().flat_map(|space| space.secrets.values())
    }

    /// One secret's record; none when never set or before the Space is founded.
    pub fn secret(&self, name: &SecretName) -> Option<&SecretRecord> {
        self.space.as_ref()?.secrets.get(name)
    }

    /// Decide `body` against the records so far without mutating `self`.
    pub fn decide(&self, body: &CommandBody) -> Decided {
        match (&self.space, body) {
            (Some(space), body) => space.decide(body),
            (None, CommandBody::Found { founder }) => Decided::Found(Outcome::Accepted {
                value: (),
                writes: vec![
                    ControlWrite::Version(SPACE_VERSION),
                    ControlWrite::Member(founder.clone()),
                ],
            }),
            (None, _) => Decided::NotFounded,
        }
    }

    /// Apply `commands` in order: decide each against the records as they then are, and fold
    /// the rows its acceptance adds before deciding the next.
    ///
    /// Returns each newly decided command's identity, decision and rows, in the order of
    /// `commands`. A command in `decided`, or earlier in `commands`, is skipped: `decided` needs
    /// to hold only the commands of this batch that were decided before. Fails only when a
    /// decision adds a row that [`Control::fold`] refuses, which is a fault of this crate.
    pub fn apply<'a>(
        &mut self,
        commands: impl IntoIterator<Item = &'a Command>,
        decided: &BTreeSet<CommandId>,
    ) -> Result<Vec<(CommandId, Decision, Vec<ControlWrite>)>, InvalidControlWrite> {
        let mut seen = decided.clone();
        let mut newly = Vec::new();
        for command in commands {
            if !seen.insert(command.id) {
                continue;
            }
            let (decision, writes) = self.decide(&command.body).into_parts();
            for write in &writes {
                self.fold(write.clone())?;
            }
            newly.push((command.id, decision, writes));
        }
        Ok(newly)
    }

    /// The rows that rebuild a Space founded at `version` with these records, in the order
    /// [`Control::from_writes`] takes them.
    ///
    /// The version comes first, then the members, each root followed by its archive, the
    /// registrations, and the secrets, each in the order given.
    pub fn founded_writes(
        version: SpaceVersion,
        members: impl IntoIterator<Item = Member>,
        roots: impl IntoIterator<Item = RootRecord>,
        registrations: impl IntoIterator<Item = Registration>,
        secrets: impl IntoIterator<Item = SecretRecord>,
    ) -> Vec<ControlWrite> {
        let mut rows = vec![ControlWrite::Version(version)];
        rows.extend(members.into_iter().map(ControlWrite::Member));
        for RootRecord { root, archived_at } in roots {
            let archive = archived_at.map(|at| ControlWrite::ArchiveRoot {
                root: root.id(),
                at,
            });
            rows.push(ControlWrite::Root(root));
            rows.extend(archive);
        }
        rows.extend(registrations.into_iter().map(ControlWrite::Registration));
        rows.extend(secrets.into_iter().map(ControlWrite::Secret));
        rows
    }

    /// The rows that rebuild this value when folded in order into [`Control::default`]; none
    /// while unfounded.
    ///
    /// A member's reachability changes and a secret's reseals are in their records.
    pub fn writes(&self) -> Vec<ControlWrite> {
        self.space.as_ref().map_or_else(Vec::new, |space| {
            Self::founded_writes(
                space.version,
                space.members.values().cloned(),
                space.roots.values().cloned(),
                space.registrations.iter().cloned(),
                space.secrets.values().cloned(),
            )
        })
    }
}

impl Founded {
    fn new(version: SpaceVersion) -> Self {
        Self {
            version,
            members: BTreeMap::new(),
            roots: BTreeMap::new(),
            registrations: Vec::new(),
            secrets: BTreeMap::new(),
        }
    }

    fn decide(&self, body: &CommandBody) -> Decided {
        match body {
            CommandBody::Found { .. } => {
                Decided::Found(Outcome::Rejected(FoundRejection::AlreadyFounded))
            }
            CommandBody::CreateRoot { root, if_taken } => {
                Decided::CreateRoot(self.create_root(root, *if_taken))
            }
            CommandBody::ArchiveRoot { root, at } => {
                Decided::ArchiveRoot(self.archive_root(*root, *at))
            }
            CommandBody::Register(registration) => Decided::Register(self.register(registration)),
            CommandBody::Join { member, secrets } => Decided::Join(self.join(member, secrets)),
            CommandBody::SetReachability {
                node,
                addresses,
                relay,
            } => Decided::SetReachability(self.set_reachability(*node, addresses, relay.as_ref())),
            CommandBody::SetSecret { name, sealed } => {
                Decided::SetSecret(self.set_secret(name, sealed))
            }
            CommandBody::RemoveSecret { name } => Decided::RemoveSecret(self.remove_secret(name)),
        }
    }

    fn create_root(
        &self,
        root: &Root,
        if_taken: IfTaken,
    ) -> Outcome<SessionId, CreateRootRejection> {
        if self.roots.contains_key(&root.id()) {
            return Outcome::Rejected(CreateRootRejection::AlreadyExists);
        }
        let holders = self.holders();
        let root = match (holders.get(root.name()), if_taken) {
            (None, _) => root.clone(),
            (Some(holder), IfTaken::Reuse) => {
                return Outcome::Accepted {
                    value: *holder,
                    writes: Vec::new(),
                };
            }
            (Some(_), IfTaken::Suffix) => {
                // The held names are finite, so some number is free.
                let mut number = 2;
                while holders.contains_key(&root.name().numbered(number)) {
                    number += 1;
                }
                root.numbered(number)
            }
        };
        let id = root.id();
        Outcome::Accepted {
            value: id,
            writes: vec![ControlWrite::Root(root)],
        }
    }

    fn archive_root(
        &self,
        root: SessionId,
        at: DateTime<Utc>,
    ) -> Outcome<Archived, ArchiveRootRejection> {
        match self.roots.get(&root) {
            None => Outcome::Rejected(ArchiveRootRejection::UnknownRoot),
            Some(RootRecord {
                archived_at: Some(_),
                ..
            }) => Outcome::Accepted {
                value: Archived::Already,
                writes: Vec::new(),
            },
            Some(_) => Outcome::Accepted {
                value: Archived::Now,
                writes: vec![ControlWrite::ArchiveRoot { root, at }],
            },
        }
    }

    fn register(&self, registration: &Registration) -> Outcome<RegistrationId, RegisterRejection> {
        let latest = self.registrations.last().map(Registration::id);
        if registration.id() != next_registration(latest) {
            return Outcome::Rejected(RegisterRejection::NotNext { latest });
        }
        Outcome::Accepted {
            value: registration.id(),
            writes: vec![ControlWrite::Registration(registration.clone())],
        }
    }

    fn join(
        &self,
        member: &Member,
        secrets: &BTreeMap<SecretName, Resealed>,
    ) -> Outcome<Joined, JoinRejection> {
        if let Some(recorded) = self.members.get(&member.node) {
            return if recorded == member {
                Outcome::Accepted {
                    value: Joined::Already,
                    writes: Vec::new(),
                }
            } else {
                Outcome::Rejected(JoinRejection::MemberDiffers)
            };
        }
        if self.members.values().any(|taken| taken.name == member.name) {
            return Outcome::Rejected(JoinRejection::NameTaken);
        }
        if let Some(relay) = &member.relay
            && self.relay_taken(member.node, relay)
        {
            return Outcome::Rejected(JoinRejection::RelayTaken);
        }
        let carried = secrets.iter().map(|(name, value)| (name, value.version));
        if !self
            .active_secrets()
            .map(|(name, secret)| (name, secret.version))
            .eq(carried)
        {
            return Outcome::Rejected(JoinRejection::SecretsChanged);
        }
        let recipients: BTreeSet<_> = self.members.keys().copied().chain([member.node]).collect();
        if secrets.values().any(|value| value.sealed.to != recipients) {
            return Outcome::Rejected(JoinRejection::RecipientsMismatch);
        }
        let mut writes = vec![ControlWrite::Member(member.clone())];
        writes.extend(
            secrets
                .iter()
                .map(|(name, value)| ControlWrite::ResealSecret {
                    name: name.clone(),
                    sealed: value.sealed.clone(),
                }),
        );
        Outcome::Accepted {
            value: Joined::Now,
            writes,
        }
    }

    fn set_reachability(
        &self,
        node: NodeId,
        addresses: &Addresses,
        relay: Option<&Relay>,
    ) -> Outcome<(), SetReachabilityRejection> {
        let Some(current) = self.members.get(&node) else {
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

    /// Whether a member other than `node` runs a relay at the URL of `relay`.
    pub(super) fn relay_taken(&self, node: NodeId, relay: &Relay) -> bool {
        self.members.values().any(|member| {
            member.node != node
                && member
                    .relay
                    .as_ref()
                    .is_some_and(|its| its.url == relay.url)
        })
    }

    fn set_secret(&self, name: &SecretName, sealed: &Sealed) -> Outcome<u64, SetSecretRejection> {
        if !sealed.to.iter().eq(self.members.keys()) {
            return Outcome::Rejected(SetSecretRejection::RecipientsMismatch);
        }
        let version = self.next_secret_version(name);
        let write = ControlWrite::Secret(SecretRecord {
            name: name.clone(),
            version,
            sealed: Some(sealed.clone()),
        });
        Outcome::Accepted {
            value: version,
            writes: vec![write],
        }
    }

    fn remove_secret(&self, name: &SecretName) -> Outcome<(), RemoveSecretRejection> {
        if !self
            .secrets
            .get(name)
            .is_some_and(|secret| secret.sealed.is_some())
        {
            return Outcome::Rejected(RemoveSecretRejection::NoSecret);
        }
        let version = self.next_secret_version(name);
        let write = ControlWrite::Secret(SecretRecord {
            name: name.clone(),
            version,
            sealed: None,
        });
        Outcome::Accepted {
            value: (),
            writes: vec![write],
        }
    }

    fn next_secret_version(&self, name: &SecretName) -> u64 {
        self.secrets.get(name).map_or(0, |secret| secret.version) + 1
    }

    /// Every secret that holds an active value, in name order.
    fn active_secrets(&self) -> impl Iterator<Item = (&SecretName, &SecretRecord)> {
        self.secrets
            .iter()
            .filter(|(_, secret)| secret.sealed.is_some())
    }

    /// The root that holds each active name.
    fn holders(&self) -> BTreeMap<&SessionName, SessionId> {
        self.roots
            .values()
            .filter_map(|record| Some((record.active_name()?, record.root.id())))
            .collect()
    }
}

/// The number the registration after `latest` carries; the first is one.
fn next_registration(latest: Option<RegistrationId>) -> RegistrationId {
    RegistrationId(latest.map_or(1, |latest| latest.0 + 1))
}
