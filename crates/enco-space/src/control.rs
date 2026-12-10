//! The control-plane facts decisions read, and the one function that decides a command.
use crate::{
    Command, CommandBody, Decision, Listing, Rejection, Root, SPACE_VERSION, SpaceVersion,
};
use enco_core::{
    CommandId, DateTime, IfTaken, Member, Registration, RegistrationId, SessionId, SessionName, Utc,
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

/// What a founded Space has recorded, as far as decisions read it. Founding records nothing here.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Founded {
    roots: BTreeMap<SessionId, Listing>,
    latest_registration: Option<RegistrationId>,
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
    /// A member of the Space; founding writes the founder.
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

    /// The value of a node in a founded Space: the whole root directory and the latest
    /// registration's number, with `decided` as for [`Control::unfounded`].
    pub fn founded(
        roots: impl IntoIterator<Item = Listing>,
        latest_registration: Option<RegistrationId>,
        decided: impl IntoIterator<Item = CommandId>,
    ) -> Self {
        Self {
            space: Some(Founded {
                roots: roots
                    .into_iter()
                    .map(|listing| (listing.root.id(), listing))
                    .collect(),
                latest_registration,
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
                self.space = Some(Founded::default());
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
}

impl Founded {
    fn decide(&mut self, body: &CommandBody, writes: &mut Vec<ControlWrite>) -> Decision {
        match body {
            CommandBody::Found { .. } => Rejection::AlreadyFounded.into(),
            CommandBody::CreateRoot { root, if_taken } => self.create_root(root, *if_taken, writes),
            CommandBody::ArchiveRoot { root, at } => self.archive_root(*root, *at, writes),
            CommandBody::Register(registration) => self.register(registration, writes),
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
