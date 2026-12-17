//! The control-plane facts decisions read, and the one function that decides a command.
use crate::{
    Command, CommandBody, Decision, Listing, Rejection, Resealed, Root, SPACE_VERSION, Sealed,
    SpaceVersion,
};
use enco_core::{
    CommandId, DateTime, IfTaken, Member, NodeId, Registration, RegistrationId, SecretName,
    SessionId, SessionName, Utc,
};
use std::collections::{BTreeMap, BTreeSet};

/// The control-plane facts that decisions read, as one value.
///
/// A node loads it from its tables before applying a batch of commands, applies them in log
/// order, and writes what each one returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control {
    /// The Space's records; absent until it is founded.
    space: Option<Founded>,
    decided: BTreeSet<CommandId>,
}

/// What a founded Space has recorded, as far as decisions and its promises read it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Founded {
    /// The members' records, by node.
    members: BTreeMap<NodeId, Member>,
    roots: BTreeMap<SessionId, Listing>,
    latest_registration: Option<RegistrationId>,
    secrets: BTreeMap<SecretName, SecretState>,
}

/// A secret's name as decisions read it: its latest version, and the members its value is
/// sealed to while it holds one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SecretState {
    pub(crate) version: u64,
    pub(crate) sealed_to: Option<BTreeSet<NodeId>>,
}

impl SecretState {
    fn holds_value(&self) -> bool {
        self.sealed_to.is_some()
    }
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

/// What applying a command for the first time gives a node to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Decided {
    /// The command's decision, to record under its identity.
    pub decision: Decision,
    /// The rows the decision adds, in the order to write them; none for a rejection.
    pub writes: Vec<ControlWrite>,
}

/// One row a decision adds to the control plane; the node writes it as it is.
#[derive(Debug, Clone, PartialEq)]
pub enum ControlWrite {
    /// The Space's version, written once when it is founded.
    Version(SpaceVersion),
    /// A new member of the Space: the founder, or a node that joined.
    Member(Member),
    /// A new entry of the root directory, not archived.
    Root(Root),
    /// The archive of a listed root.
    Archive {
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
    Reseal {
        /// The secret's name.
        name: SecretName,
        /// The value, sealed to the members as the command leaves them.
        sealed: Sealed,
    },
}

impl Control {
    /// The value of a node whose Space is not founded yet.
    ///
    /// `decided` are the commands already decided. It may hold only those among the commands
    /// about to be applied: a decision reads no other.
    pub fn unfounded(decided: impl IntoIterator<Item = CommandId>) -> Self {
        Self {
            space: None,
            decided: decided.into_iter().collect(),
        }
    }

    /// The value of a node in a founded Space, with `decided` as for [`Control::unfounded`].
    ///
    /// It takes the members' records, the whole root directory, the latest registration's number
    /// and every secret's record.
    pub fn founded(
        members: impl IntoIterator<Item = Member>,
        roots: impl IntoIterator<Item = Listing>,
        latest_registration: Option<RegistrationId>,
        secrets: impl IntoIterator<Item = SecretRecord>,
        decided: impl IntoIterator<Item = CommandId>,
    ) -> Self {
        let secrets = secrets.into_iter().map(|secret| {
            let sealed_to = secret.sealed.map(|sealed| sealed.to);
            let version = secret.version;
            (secret.name, SecretState { version, sealed_to })
        });
        Self {
            space: Some(Founded {
                members: members
                    .into_iter()
                    .map(|member| (member.node, member))
                    .collect(),
                roots: roots
                    .into_iter()
                    .map(|listing| (listing.root.id(), listing))
                    .collect(),
                latest_registration,
                secrets: secrets.collect(),
            }),
            decided: decided.into_iter().collect(),
        }
    }

    /// Decide `command` against these facts and record the decision in them.
    ///
    /// Returns nothing for a command decided before: it changes nothing, and its first decision
    /// stands.
    pub fn apply(&mut self, command: &Command) -> Option<Decided> {
        if !self.decided.insert(command.id) {
            return None;
        }
        let mut writes = Vec::new();
        let decision = match (&mut self.space, &command.body) {
            (Some(space), body) => space.decide(body, &mut writes),
            (None, CommandBody::Found { founder }) => {
                writes.push(ControlWrite::Version(SPACE_VERSION));
                writes.push(ControlWrite::Member(founder.clone()));
                self.space = Some(Founded {
                    members: BTreeMap::from([(founder.node, founder.clone())]),
                    ..Founded::default()
                });
                Decision::Founded
            }
            (None, _) => Rejection::NotFounded.into(),
        };
        Some(Decided { decision, writes })
    }

    /// The root directory, in identity order; empty before the Space is founded.
    pub(crate) fn roots(&self) -> impl Iterator<Item = &Listing> {
        self.space.iter().flat_map(|space| space.roots.values())
    }

    pub(crate) fn listing(&self, root: SessionId) -> Option<&Listing> {
        self.space.as_ref()?.roots.get(&root)
    }

    /// The members' records, in node-identity order; none before the Space is founded.
    pub(crate) fn members(&self) -> impl Iterator<Item = &Member> {
        self.space.iter().flat_map(|space| space.members.values())
    }

    /// Every secret's name with its record, in name order; none before the Space is founded.
    pub(crate) fn secrets(&self) -> impl Iterator<Item = (&SecretName, &SecretState)> {
        self.space.iter().flat_map(|space| &space.secrets)
    }
}

impl Founded {
    fn decide(&mut self, body: &CommandBody, writes: &mut Vec<ControlWrite>) -> Decision {
        match body {
            CommandBody::Found { .. } => Rejection::AlreadyFounded.into(),
            CommandBody::CreateRoot { root, if_taken } => self.create_root(root, *if_taken, writes),
            CommandBody::ArchiveRoot { root, at } => self.archive_root(*root, *at, writes),
            CommandBody::Join { member, secrets } => self.join(member, secrets, writes),
            CommandBody::Register(registration) => self.register(registration, writes),
            CommandBody::SetSecret { name, sealed } => self.set_secret(name, sealed, writes),
            CommandBody::RemoveSecret { name } => self.remove_secret(name, writes),
        }
    }

    fn create_root(
        &mut self,
        root: &Root,
        if_taken: IfTaken,
        writes: &mut Vec<ControlWrite>,
    ) -> Decision {
        if self.roots.contains_key(&root.id()) {
            return Rejection::RootListed.into();
        }
        let holders = self.holders();
        let root = match (holders.get(root.name()), if_taken) {
            (None, _) => root.clone(),
            (Some(holder), IfTaken::Reuse) => return Decision::Root { root: *holder },
            (Some(_), IfTaken::Suffix) => {
                // The held names are finite, so some number is free.
                let mut number = 2;
                while holders.contains_key(&root.name().numbered(number)) {
                    number += 1;
                }
                root.numbered(number)
            }
        };
        let listed = root.id();
        self.roots.insert(
            listed,
            Listing {
                root: root.clone(),
                archived_at: None,
            },
        );
        writes.push(ControlWrite::Root(root));
        Decision::Root { root: listed }
    }

    fn archive_root(
        &mut self,
        root: SessionId,
        at: DateTime<Utc>,
        writes: &mut Vec<ControlWrite>,
    ) -> Decision {
        match self.roots.get_mut(&root) {
            None => Rejection::UnknownRoot.into(),
            Some(Listing {
                archived_at: Some(_),
                ..
            }) => Decision::AlreadyArchived,
            Some(listing) => {
                listing.archived_at = Some(at);
                writes.push(ControlWrite::Archive { root, at });
                Decision::Archived
            }
        }
    }

    fn register(
        &mut self,
        registration: &Registration,
        writes: &mut Vec<ControlWrite>,
    ) -> Decision {
        let latest = self.latest_registration;
        if registration.id() != next_registration(latest) {
            return Rejection::NotNext { latest }.into();
        }
        let id = registration.id();
        self.latest_registration = Some(id);
        writes.push(ControlWrite::Registration(registration.clone()));
        Decision::Registered { registration: id }
    }

    fn join(
        &mut self,
        member: &Member,
        secrets: &BTreeMap<SecretName, Resealed>,
        writes: &mut Vec<ControlWrite>,
    ) -> Decision {
        if let Some(recorded) = self.members.get(&member.node) {
            return if recorded == member {
                Decision::AlreadyJoined
            } else {
                Rejection::MemberDiffers.into()
            };
        }
        if self.members.values().any(|held| held.name == member.name) {
            return Rejection::NameTaken.into();
        }
        let carried = secrets.iter().map(|(name, value)| (name, value.version));
        if !self
            .held()
            .map(|(name, held)| (name, held.version))
            .eq(carried)
        {
            return Rejection::SecretsChanged.into();
        }
        let members: BTreeSet<_> = self.members.keys().copied().chain([member.node]).collect();
        if secrets.values().any(|value| value.sealed.to != members) {
            return Rejection::SealedToOthers.into();
        }
        self.members.insert(member.node, member.clone());
        writes.push(ControlWrite::Member(member.clone()));
        let held = self.secrets.values_mut().filter(|held| held.holds_value());
        // The secrets carried are those held, name by name, so the two run in step.
        for (held, (name, value)) in held.zip(secrets) {
            held.sealed_to = Some(members.clone());
            writes.push(ControlWrite::Reseal {
                name: name.clone(),
                sealed: value.sealed.clone(),
            });
        }
        Decision::Joined
    }

    fn set_secret(
        &mut self,
        name: &SecretName,
        sealed: &Sealed,
        writes: &mut Vec<ControlWrite>,
    ) -> Decision {
        if !sealed.to.iter().eq(self.members.keys()) {
            return Rejection::SealedToOthers.into();
        }
        let version = self.record_secret(name, Some(sealed.clone()), writes);
        Decision::SecretSet { version }
    }

    fn remove_secret(&mut self, name: &SecretName, writes: &mut Vec<ControlWrite>) -> Decision {
        if !self.secrets.get(name).is_some_and(SecretState::holds_value) {
            return Rejection::NoSecret.into();
        }
        self.record_secret(name, None, writes);
        Decision::SecretRemoved
    }

    /// Record the next version of `name`, with `sealed` as its value or none; returns the version.
    fn record_secret(
        &mut self,
        name: &SecretName,
        sealed: Option<Sealed>,
        writes: &mut Vec<ControlWrite>,
    ) -> u64 {
        let latest = self.secrets.get(name).map_or(0, |state| state.version);
        let version = latest + 1;
        let sealed_to = sealed.as_ref().map(|sealed| sealed.to.clone());
        self.secrets
            .insert(name.clone(), SecretState { version, sealed_to });
        writes.push(ControlWrite::Secret(SecretRecord {
            name: name.clone(),
            version,
            sealed,
        }));
        version
    }

    /// Every secret that holds a value, in name order.
    fn held(&self) -> impl Iterator<Item = (&SecretName, &SecretState)> {
        let held = |(_, state): &(&SecretName, &SecretState)| state.holds_value();
        self.secrets.iter().filter(held)
    }

    /// The root that holds each held name.
    fn holders(&self) -> BTreeMap<&SessionName, SessionId> {
        self.roots
            .values()
            .filter_map(|listing| Some((listing.held()?, listing.root.id())))
            .collect()
    }
}

/// The number the registration after `latest` carries; the first is one.
fn next_registration(latest: Option<RegistrationId>) -> RegistrationId {
    RegistrationId(latest.map_or(1, |latest| latest.0 + 1))
}
