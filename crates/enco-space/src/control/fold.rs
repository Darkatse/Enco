//! Folding [`ControlWrite`] rows into [`Control`]: the sole mutator of the control plane.
use super::{Control, ControlWrite, Founded, InvalidControlWrite, SecretRecord};
use crate::{Root, RootRecord, Sealed};
use enco_core::{
    Addresses, DateTime, Member, NodeId, Registration, Relay, SecretName, SessionId, Utc,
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
    /// row; unique member identities and names; unique root identities, each archived at most
    /// once; registrations in rising number order; secret versions above zero; values sealed only
    /// to members, and sealed anew only while they are held. A row that breaks one of these fails
    /// with [`InvalidControlWrite`]. The Space's other promises are the decisions' to keep, and
    /// [`violations`](crate::violations) states them.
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
            (Some(space), ControlWrite::Member(member)) => space.fold_member(member),
            (
                Some(space),
                ControlWrite::Reachability {
                    node,
                    addresses,
                    relay,
                },
            ) => space.fold_reachability(node, addresses, relay),
            (Some(space), ControlWrite::Root(root)) => space.fold_root(root),
            (Some(space), ControlWrite::ArchiveRoot { root, at }) => space.fold_archive(root, at),
            (Some(space), ControlWrite::Registration(reg)) => space.fold_registration(reg),
            (Some(space), ControlWrite::Secret(secret)) => space.fold_secret(secret),
            (Some(space), ControlWrite::ResealSecret { name, sealed }) => {
                space.fold_reseal(name, sealed)
            }
        }
    }
}

impl Founded {
    fn fold_member(&mut self, member: Member) -> Result<(), InvalidControlWrite> {
        if self.members.contains_key(&member.node) {
            return Err(InvalidControlWrite::new(format!(
                "node {} is already a member",
                member.node
            )));
        }
        if self.members.values().any(|taken| taken.name == member.name) {
            return Err(InvalidControlWrite::new(format!(
                "member name {} is already taken",
                member.name
            )));
        }
        if let Some(relay) = &member.relay {
            self.relay_free(member.node, relay)?;
        }
        self.members.insert(member.node, member);
        Ok(())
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
        let member = self
            .members
            .get_mut(&node)
            .ok_or_else(|| InvalidControlWrite::new(format!("unknown member {node}")))?;
        member.addresses = addresses;
        member.relay = relay;
        Ok(())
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

    fn fold_root(&mut self, root: Root) -> Result<(), InvalidControlWrite> {
        let id = root.id();
        if self.roots.contains_key(&id) {
            return Err(InvalidControlWrite::new(format!(
                "root {id} is already listed"
            )));
        }
        let record = RootRecord {
            root,
            archived_at: None,
        };
        self.roots.insert(id, record);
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

    fn fold_registration(&mut self, registration: Registration) -> Result<(), InvalidControlWrite> {
        if let Some(last) = self.registrations.last()
            && registration.id() <= last.id()
        {
            return Err(InvalidControlWrite::new(format!(
                "registration {} does not come after {}",
                registration.id(),
                last.id()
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
            if !self.members.contains_key(node) {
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
            if !self.members.contains_key(node) {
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
}
