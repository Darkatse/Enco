//! Folding [`ControlWrite`] rows into [`Control`]: the sole mutator of the control plane.
use super::{Control, ControlWrite, Founded, InvalidControlWrite};
use crate::{AccountRecord, HolderChange, MemberRecord, MemberState, Removal, Root, RootRecord};
use enco_core::{
    Absence, Addresses, DateTime, MemberKind, Memory, MemoryId, NodeId, Registration, Relay,
    Sealed, SecretName, SecretRecord, SessionId, Uptime, Utc,
};

impl Control {
    /// Fold `writes` in order into [`Control::default`].
    pub fn from_writes(
        writes: impl IntoIterator<Item = ControlWrite>,
    ) -> Result<Self, InvalidControlWrite> {
        let mut control = Self::default();
        for write in writes {
            control.fold(write)?;
        }
        Ok(control)
    }

    /// Fold one [`ControlWrite`] into `self`: the sole mutator of [`Control`].
    ///
    /// It keeps what the control plane's tables keep themselves: one founding, before every other
    /// row; unique node identities, unique names and relay URLs among the members now, only a
    /// member given a vote, only one without a vote removed, only a full node with an uptime, and
    /// only a member with an absence that begins or ends, one at a time;
    /// unique root identities, each archived at most once, whose trees' holds follow one another
    /// without a gap and are held by nodes with a record, as channel accounts are; registrations in
    /// rising number order;
    /// secret versions above zero; values sealed only to members, and sealed anew only while they
    /// are held; memory revisions above zero, and only a memory with a record forgotten. A row that
    /// breaks one of these fails with [`InvalidControlWrite`]. The Space's other promises are the
    /// decisions' to keep, and [`violations`](crate::violations) states them.
    pub fn fold(&mut self, write: ControlWrite) -> Result<(), InvalidControlWrite> {
        match (&mut self.space, write) {
            (None, ControlWrite::Version(version)) => {
                self.space = Some(Founded::new(version));
                Ok(())
            }
            (Some(_), ControlWrite::Version(_)) => {
                Err(InvalidControlWrite::new("Space is already founded"))
            }
            (None, _) => Err(InvalidControlWrite::new("Space is not founded")),
            (Some(space), ControlWrite::Member(record)) => space.fold_member(record),
            (Some(space), ControlWrite::RemoveMember { node, removal }) => {
                space.fold_removal(node, removal)
            }
            (
                Some(space),
                ControlWrite::Reachability {
                    node,
                    addresses,
                    relay,
                },
            ) => space.fold_reachability(node, addresses, relay),
            (Some(space), ControlWrite::Uptime { node, uptime }) => space.fold_uptime(node, uptime),
            (Some(space), ControlWrite::Vote { node, votes }) => space.fold_vote(node, votes),
            (Some(space), ControlWrite::BeginAbsence { node, since }) => {
                space.fold_absence(node, since)
            }
            (Some(space), ControlWrite::EndAbsence { node, at }) => {
                space.fold_absence_end(node, at)
            }
            (Some(space), ControlWrite::Root(root)) => space.fold_root(root),
            (Some(space), ControlWrite::ChangeHolder { root, change }) => {
                space.fold_holder_change(root, change)
            }
            (Some(space), ControlWrite::ArchiveRoot { root, at }) => space.fold_archive(root, at),
            (Some(space), ControlWrite::Account(record)) => space.fold_account(record),
            (Some(space), ControlWrite::Registration(reg)) => space.fold_registration(reg),
            (Some(space), ControlWrite::Secret(secret)) => space.fold_secret(secret),
            (Some(space), ControlWrite::ResealSecret { name, sealed }) => {
                space.fold_reseal(name, sealed)
            }
            (Some(space), ControlWrite::Memory(memory)) => space.fold_memory(memory),
            (Some(space), ControlWrite::ForgetMemory(id)) => space.fold_forgetting(id),
        }
    }
}

impl Founded {
    fn fold_member(&mut self, record: MemberRecord) -> Result<(), InvalidControlWrite> {
        let node = record.member.node;
        if self.members.contains_key(&node) {
            return Err(InvalidControlWrite::new(format!(
                "node {node} already has a record"
            )));
        }
        // A removed node holds neither its name nor its relay's URL.
        if let Some(member) = record.current() {
            if self.name_taken(member) {
                return Err(InvalidControlWrite::new(format!(
                    "member name {} is already taken",
                    member.name
                )));
            }
            if let Some(relay) = &member.relay {
                self.relay_free(node, relay)?;
            }
        }
        self.members.insert(node, record);
        Ok(())
    }

    fn fold_removal(&mut self, node: NodeId, removal: Removal) -> Result<(), InvalidControlWrite> {
        let Some(record) = self.members.get_mut(&node) else {
            return Err(InvalidControlWrite::new(format!("unknown member {node}")));
        };
        match record.state {
            MemberState::Following => {
                record.state = MemberState::Removed(removal);
                Ok(())
            }
            MemberState::Voting | MemberState::Removed(_) => Err(InvalidControlWrite::new(
                format!("node {node} is not a member without a vote"),
            )),
        }
    }

    fn fold_reachability(
        &mut self,
        node: NodeId,
        addresses: Addresses,
        relay: Option<Relay>,
    ) -> Result<(), InvalidControlWrite> {
        if let Some(relay) = &relay {
            self.relay_free(node, relay)?;
        }
        let record = self.member_mut(node)?;
        record.member.addresses = addresses;
        record.member.relay = relay;
        Ok(())
    }

    fn fold_uptime(&mut self, node: NodeId, declared: Uptime) -> Result<(), InvalidControlWrite> {
        match &mut self.member_mut(node)?.member.kind {
            MemberKind::Full { uptime, .. } => {
                *uptime = declared;
                Ok(())
            }
            MemberKind::Witness => Err(InvalidControlWrite::new(format!(
                "node {node} is not a full node"
            ))),
        }
    }

    fn fold_vote(&mut self, node: NodeId, votes: bool) -> Result<(), InvalidControlWrite> {
        self.member_mut(node)?.state = match votes {
            true => MemberState::Voting,
            false => MemberState::Following,
        };
        Ok(())
    }

    fn fold_absence(
        &mut self,
        node: NodeId,
        since: DateTime<Utc>,
    ) -> Result<(), InvalidControlWrite> {
        let record = self.member_mut(node)?;
        if record.absent().is_some() {
            return Err(InvalidControlWrite::new(format!(
                "node {node} is absent already"
            )));
        }
        record.absences.push(Absence {
            since,
            back_at: None,
        });
        Ok(())
    }

    fn fold_absence_end(
        &mut self,
        node: NodeId,
        at: DateTime<Utc>,
    ) -> Result<(), InvalidControlWrite> {
        let last = self.member_mut(node)?.absences.last_mut();
        let Some(absence) = last.filter(|absence| absence.back_at.is_none()) else {
            return Err(InvalidControlWrite::new(format!(
                "node {node} is not absent"
            )));
        };
        absence.back_at = Some(at);
        Ok(())
    }

    /// The record of `node`, which has to be a member now.
    fn member_mut(&mut self, node: NodeId) -> Result<&mut MemberRecord, InvalidControlWrite> {
        let record = self.members.get_mut(&node);
        record
            .filter(|record| record.current().is_some())
            .ok_or_else(|| InvalidControlWrite::new(format!("unknown member {node}")))
    }

    /// Fails when a member other than `node` runs a relay at the URL of `relay`.
    fn relay_free(&self, node: NodeId, relay: &Relay) -> Result<(), InvalidControlWrite> {
        if self.relay_taken(node, relay) {
            return Err(InvalidControlWrite::new(format!(
                "another member already runs a relay at {}",
                relay.url
            )));
        }
        Ok(())
    }

    /// Whether `node` is a member now.
    pub(super) fn is_member(&self, node: NodeId) -> bool {
        let record = self.members.get(&node);
        record.is_some_and(|record| record.current().is_some())
    }

    fn fold_root(&mut self, root: Root) -> Result<(), InvalidControlWrite> {
        let id = root.id();
        if self.roots.contains_key(&id) {
            return Err(InvalidControlWrite::new(format!(
                "root {id} is already listed"
            )));
        }
        let record = RootRecord {
            root,
            holder_changes: Vec::new(),
            archived_at: None,
        };
        self.roots.insert(id, record);
        Ok(())
    }

    fn fold_holder_change(
        &mut self,
        root: SessionId,
        change: HolderChange,
    ) -> Result<(), InvalidControlWrite> {
        let node = change.binding.node;
        if !self.members.contains_key(&node) {
            return Err(InvalidControlWrite::new(format!(
                "the tree of root {root} is held by unknown node {node}"
            )));
        }
        let Some(record) = self.roots.get_mut(&root) else {
            return Err(InvalidControlWrite::new(format!("unknown root {root}")));
        };
        if change.binding != record.binding().next(node) {
            return Err(InvalidControlWrite::new(format!(
                "hold {:?} of the tree of root {root} does not follow {:?}",
                change.binding.epoch,
                record.binding().epoch
            )));
        }
        record.holder_changes.push(change);
        Ok(())
    }

    fn fold_archive(
        &mut self,
        root: SessionId,
        at: DateTime<Utc>,
    ) -> Result<(), InvalidControlWrite> {
        let Some(record) = self.roots.get_mut(&root) else {
            return Err(InvalidControlWrite::new(format!("unknown root {root}")));
        };
        if record.archived_at.is_some() {
            return Err(InvalidControlWrite::new(format!(
                "root {root} is already archived"
            )));
        }
        record.archived_at = Some(at);
        Ok(())
    }

    fn fold_account(&mut self, record: AccountRecord) -> Result<(), InvalidControlWrite> {
        let node = record.hold.node;
        if !self.members.contains_key(&node) {
            return Err(InvalidControlWrite::new(format!(
                "channel account {} is held by unknown node {node}",
                record.account
            )));
        }
        self.accounts.insert(record.account.clone(), record);
        Ok(())
    }

    fn fold_registration(&mut self, registration: Registration) -> Result<(), InvalidControlWrite> {
        if let Some(last) = self.registrations.last()
            && registration.id <= last.id
        {
            return Err(InvalidControlWrite::new(format!(
                "registration {} does not come after {}",
                registration.id, last.id
            )));
        }
        self.registrations.push(registration);
        Ok(())
    }

    fn fold_secret(&mut self, secret: SecretRecord) -> Result<(), InvalidControlWrite> {
        if secret.version == 0 {
            return Err(InvalidControlWrite::new(format!(
                "secret {} has version zero",
                secret.name
            )));
        }
        for node in secret.sealed.iter().flat_map(|sealed| &sealed.to) {
            if !self.is_member(*node) {
                return Err(InvalidControlWrite::new(format!(
                    "secret {} sealed to non-member {node}",
                    secret.name
                )));
            }
        }
        self.secrets.insert(secret.name.clone(), secret);
        Ok(())
    }

    fn fold_reseal(&mut self, name: SecretName, sealed: Sealed) -> Result<(), InvalidControlWrite> {
        for node in &sealed.to {
            if !self.is_member(*node) {
                return Err(InvalidControlWrite::new(format!(
                    "secret {name} resealed to non-member {node}"
                )));
            }
        }
        let Some(record) = self.secrets.get_mut(&name) else {
            return Err(InvalidControlWrite::new(format!(
                "resealing unknown secret {name}"
            )));
        };
        if record.sealed.is_none() {
            return Err(InvalidControlWrite::new(format!(
                "secret {name} holds no value to reseal"
            )));
        }
        record.sealed = Some(sealed);
        Ok(())
    }

    fn fold_memory(&mut self, memory: Memory) -> Result<(), InvalidControlWrite> {
        if memory.rev == 0 {
            return Err(InvalidControlWrite::new(format!(
                "memory {} has revision zero",
                memory.id
            )));
        }
        self.memories.insert(memory.id, memory);
        Ok(())
    }

    fn fold_forgetting(&mut self, id: MemoryId) -> Result<(), InvalidControlWrite> {
        match self.memories.remove(&id) {
            Some(_) => Ok(()),
            None => Err(InvalidControlWrite::new(format!("unknown memory {id}"))),
        }
    }
}
