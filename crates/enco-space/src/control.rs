//! The control plane's records as one value, pure command decisions, and the single fold.
mod fold;
mod members;
mod memories;
mod secrets;

use crate::{
    ArchiveRootRejection, Archived, ChangeHolderRejection, Command, CommandBody,
    CreateRootRejection, Decided, Decision, FoundRejection, HolderChange, MemberRecord,
    MemberState, Outcome, RegisterRejection, Removal, Root, RootRecord, SPACE_VERSION,
    SpaceVersion,
};
use enco_core::{
    Addresses, CommandId, DateTime, Epoch, HolderChangeCause, IfTaken, Member, Memory, MemoryId,
    NodeId, Registration, RegistrationId, Relay, Sealed, SecretName, SecretRecord, SessionId,
    SessionName, TakeoverBy, Uptime, Utc,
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
    /// The record of every node that is or was a member, by node.
    members: BTreeMap<NodeId, MemberRecord>,
    roots: BTreeMap<SessionId, RootRecord>,
    registrations: Vec<Registration>,
    secrets: BTreeMap<SecretName, SecretRecord>,
    memories: BTreeMap<MemoryId, Memory>,
}

/// One row a decision adds to the control plane; the node writes it and folds it as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ControlWrite {
    /// The Space's version, written once when it is founded.
    Version(SpaceVersion),
    /// The record of a new member: the founder, which votes, or a node that joined, which has no
    /// vote.
    ///
    /// Among the rows that rebuild a Space, every record as it is, a removed node's included.
    Member(MemberRecord),
    /// The removal of a member without a vote, whose record stays and says so from now on.
    RemoveMember {
        /// The removed node.
        node: NodeId,
        /// When, and the values it could open.
        removal: Removal,
    },
    /// Where a member is reached from now on, in place of the addresses and relay it declared.
    Reachability {
        /// The member whose record changes.
        node: NodeId,
        /// Where the other members dial it.
        addresses: Addresses,
        /// The relay it runs for the Space; none when it runs none.
        relay: Option<Relay>,
    },
    /// Whether the machine of a full node is there all the time from now on, in place of what it
    /// declared.
    Uptime {
        /// The full node whose record changes.
        node: NodeId,
        /// What it declared.
        uptime: Uptime,
    },
    /// Whether a member votes from now on.
    Vote {
        /// The member whose record changes.
        node: NodeId,
        /// Whether it votes.
        votes: bool,
    },
    /// The next absence of a member that is not absent.
    BeginAbsence {
        /// The member.
        node: NodeId,
        /// Since when nothing was heard from it.
        since: DateTime<Utc>,
    },
    /// The end of the absence a member is in.
    EndAbsence {
        /// The member.
        node: NodeId,
        /// The time it was back.
        at: DateTime<Utc>,
    },
    /// A new entry of the root directory, not archived, held by the node it was created to run on.
    Root(Root),
    /// The next hold of a listed root's tree.
    ChangeHolder {
        /// The root of the tree.
        root: SessionId,
        /// The change that begins the hold.
        change: HolderChange,
    },
    /// The archive of a listed root.
    ArchiveRoot {
        /// The archived root.
        root: SessionId,
        /// The time the archive records.
        at: DateTime<Utc>,
    },
    /// A registration, now the latest.
    Registration(Registration),
    /// A secret's new value or its removal, in place of the name's earlier record.
    Secret(SecretRecord),
    /// A secret's value sealed anew, in place of the sealed value its record holds; the record
    /// keeps its version.
    ResealSecret {
        /// The secret's name.
        name: SecretName,
        /// The value, sealed to the full nodes as the command leaves them.
        sealed: Sealed,
    },
    /// A memory as it was saved or corrected, in place of its earlier record.
    Memory(Memory),
    /// The end of a memory's record, which is deleted; no other row takes a record away.
    ForgetMemory(MemoryId),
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

    /// The Space's members now, in node-identity order; none before the Space is founded.
    pub fn members(&self) -> impl Iterator<Item = &Member> {
        self.space.iter().flat_map(Founded::current)
    }

    /// The members that are full nodes now; none before the Space is founded.
    pub fn full_nodes(&self) -> BTreeSet<NodeId> {
        self.space
            .as_ref()
            .map(Founded::full_nodes)
            .unwrap_or_default()
    }

    /// The members that are to vote on the order of commands; none before the Space is founded.
    pub fn voters(&self) -> BTreeSet<NodeId> {
        self.space.as_ref().map(Founded::voters).unwrap_or_default()
    }

    /// The record of every node that is or was a member, in node-identity order; none before the
    /// Space is founded.
    pub fn member_records(&self) -> impl Iterator<Item = &MemberRecord> {
        self.space.iter().flat_map(|space| space.members.values())
    }

    /// The record of `node`; none unless it is or was a member.
    pub fn member_record(&self, node: NodeId) -> Option<&MemberRecord> {
        self.space.as_ref()?.members.get(&node)
    }

    /// The accepted registrations, in registration-number order; empty before the first.
    pub fn registrations(&self) -> &[Registration] {
        self.space
            .as_ref()
            .map_or(&[], |space| space.registrations.as_slice())
    }

    /// The latest accepted registration's number; none before the first.
    pub fn latest_registration(&self) -> Option<RegistrationId> {
        self.registrations().last().map(|latest| latest.id)
    }

    /// Every secret's record, in name order; none before the Space is founded.
    pub fn secrets(&self) -> impl Iterator<Item = &SecretRecord> {
        self.space.iter().flat_map(|space| space.secrets.values())
    }

    /// One secret's record; none when never set or before the Space is founded.
    pub fn secret(&self, name: &SecretName) -> Option<&SecretRecord> {
        self.space.as_ref()?.secrets.get(name)
    }

    /// Every memory, in identity order; none before the Space is founded.
    pub fn memories(&self) -> impl Iterator<Item = &Memory> {
        self.space.iter().flat_map(|space| space.memories.values())
    }

    /// Decide `body` against the records so far without mutating `self`.
    pub fn decide(&self, body: &CommandBody) -> Decided {
        match (&self.space, body) {
            (Some(space), body) => space.decide(body),
            (None, CommandBody::Found { founder }) => Decided::Found(Outcome::Accepted {
                value: (),
                writes: vec![
                    ControlWrite::Version(SPACE_VERSION),
                    ControlWrite::Member(MemberRecord {
                        member: founder.clone(),
                        state: MemberState::Voting,
                        absences: Vec::new(),
                    }),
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
    /// The version comes first, then the members, each root followed by the changes of its tree's
    /// holder and its archive, the registrations, the secrets, and the memories, each in the order
    /// given.
    pub fn founded_writes(
        version: SpaceVersion,
        members: impl IntoIterator<Item = MemberRecord>,
        roots: impl IntoIterator<Item = RootRecord>,
        registrations: impl IntoIterator<Item = Registration>,
        secrets: impl IntoIterator<Item = SecretRecord>,
        memories: impl IntoIterator<Item = Memory>,
    ) -> Vec<ControlWrite> {
        let mut rows = vec![ControlWrite::Version(version)];
        rows.extend(members.into_iter().map(ControlWrite::Member));
        for record in roots {
            let root = record.root.id();
            let changes = record.holder_changes.into_iter();
            let archive = record.archived_at;
            rows.push(ControlWrite::Root(record.root));
            rows.extend(changes.map(|change| ControlWrite::ChangeHolder { root, change }));
            rows.extend(archive.map(|at| ControlWrite::ArchiveRoot { root, at }));
        }
        rows.extend(registrations.into_iter().map(ControlWrite::Registration));
        rows.extend(secrets.into_iter().map(ControlWrite::Secret));
        rows.extend(memories.into_iter().map(ControlWrite::Memory));
        rows
    }

    /// The rows that rebuild this value when folded in order into [`Control::default`]; none
    /// while unfounded.
    ///
    /// What a member declared since it joined and its removal, a secret's reseals, and a memory's
    /// corrections are in their records.
    pub fn writes(&self) -> Vec<ControlWrite> {
        self.space.as_ref().map_or_else(Vec::new, |space| {
            Self::founded_writes(
                space.version,
                space.members.values().cloned(),
                space.roots.values().cloned(),
                space.registrations.iter().cloned(),
                space.secrets.values().cloned(),
                space.memories.values().cloned(),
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
            memories: BTreeMap::new(),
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
            CommandBody::ChangeHolder {
                root,
                held,
                to,
                cause,
            } => Decided::ChangeHolder(self.change_holder(*root, *held, *to, cause)),
            CommandBody::Withdraw => Decided::Withdrawn,
            CommandBody::Register(registration) => Decided::Register(self.register(registration)),
            CommandBody::Join { member, secrets } => Decided::Join(self.join(member, secrets)),
            CommandBody::RemoveMember { node, at, secrets } => {
                Decided::RemoveMember(self.remove_member(*node, *at, secrets))
            }
            CommandBody::UpdateMember {
                node,
                addresses,
                relay,
                uptime,
            } => {
                Decided::UpdateMember(self.update_member(*node, addresses.as_ref(), relay, *uptime))
            }
            CommandBody::SetVoters { voters } => Decided::SetVoters(self.set_voters(voters)),
            CommandBody::BeginAbsence { node, since } => {
                Decided::BeginAbsence(self.begin_absence(*node, *since))
            }
            CommandBody::EndAbsence { absence, at } => {
                Decided::EndAbsence(self.end_absence(*absence, *at))
            }
            CommandBody::SetSecret { name, sealed } => {
                Decided::SetSecret(self.set_secret(name, sealed))
            }
            CommandBody::RemoveSecret { name } => Decided::RemoveSecret(self.remove_secret(name)),
            CommandBody::SaveMemory {
                id,
                text,
                pinned,
                at,
            } => Decided::SaveMemory(self.save_memory(*id, text, *pinned, *at)),
            CommandBody::UpdateMemory {
                id,
                text,
                pinned,
                at,
            } => Decided::UpdateMemory(self.update_memory(*id, text.as_ref(), *pinned, *at)),
            CommandBody::ForgetMemory { id } => Decided::ForgetMemory(self.forget_memory(*id)),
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

    fn change_holder(
        &self,
        root: SessionId,
        held: Epoch,
        to: NodeId,
        cause: &HolderChangeCause,
    ) -> Outcome<(), ChangeHolderRejection> {
        let Some(record) = self.roots.get(&root) else {
            return Outcome::Rejected(ChangeHolderRejection::UnknownRoot);
        };
        let now = record.binding();
        let refused = if record.archived_at.is_some() {
            Some(ChangeHolderRejection::Archived)
        } else if now.epoch != held {
            Some(ChangeHolderRejection::AnotherHold)
        } else if !self.full_nodes().contains(&to) {
            Some(ChangeHolderRejection::NotFullNode)
        } else if now.node == to {
            Some(ChangeHolderRejection::HoldsAlready)
        } else if let HolderChangeCause::Takeover {
            by: TakeoverBy::Absence { absence },
        } = cause
            && self.absent(now.node) != Some(*absence)
        {
            Some(ChangeHolderRejection::HolderBack)
        } else {
            None
        };
        if let Some(refused) = refused {
            return Outcome::Rejected(refused);
        }
        let change = HolderChange {
            binding: now.next(to),
            cause: cause.clone(),
        };
        Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::ChangeHolder { root, change }],
        }
    }

    fn register(&self, registration: &Registration) -> Outcome<RegistrationId, RegisterRejection> {
        let latest = self.registrations.last().map(|latest| latest.id);
        if registration.id != RegistrationId::after(latest) {
            return Outcome::Rejected(RegisterRejection::NotNext { latest });
        }
        Outcome::Accepted {
            value: registration.id,
            writes: vec![ControlWrite::Registration(registration.clone())],
        }
    }

    /// The root that holds each active name.
    fn holders(&self) -> BTreeMap<&SessionName, SessionId> {
        self.roots
            .values()
            .filter_map(|record| Some((record.active_name()?, record.root.id())))
            .collect()
    }
}
