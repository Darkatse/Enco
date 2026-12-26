//! The commands of a run, drawn from a seed: a run with the same seed sends the same ones.
mod memories;

use super::model::Model;
use crate::store::Manifest;
use enco_core::*;
use enco_kernel::ContentKind;
use enco_space::{Command, CommandBody, Resealed, Root};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use std::{
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
};

/// What a run draws its choices from, and the counter that keeps the identities and times it
/// hands out distinct and the same for a seed.
pub(super) struct Script {
    pub rng: StdRng,
    pub drawn: u32,
    pub node: NodeId,
    /// The plugins registrations are about, each under the one name it ever takes.
    plugins: Vec<(PluginId, PluginName)>,
    /// The members the script never asks to remove.
    pub kept: BTreeSet<NodeId>,
    /// The content the registrations drawn so far name, in the order it was drawn: what their
    /// proposer holds.
    pub content: Vec<(ContentKind, Vec<u8>)>,
}

impl Script {
    pub fn new(seed: u64, node: NodeId) -> Self {
        let mut script = Self {
            rng: StdRng::seed_from_u64(seed),
            drawn: 0,
            node,
            plugins: Vec::new(),
            kept: BTreeSet::new(),
            content: Vec::new(),
        };
        let plugins = ["first", "second"].map(|name| (script.id(), name.parse().unwrap()));
        script.plugins = plugins.into();
        script
    }

    pub fn id<T: FromStr<Err: std::fmt::Debug>>(&mut self) -> T {
        self.drawn += 1;
        format!("{:026}", self.drawn).parse().unwrap()
    }

    /// A time later than every one handed out before, and not on a whole millisecond: a store
    /// that rounded it would hand back another.
    pub fn time(&mut self) -> DateTime<Utc> {
        self.drawn += 1;
        let nanoseconds = 1 + self.drawn % 999_999;
        DateTime::from_timestamp(1_700_000_000 + i64::from(self.drawn), nanoseconds).unwrap()
    }

    fn hash(&mut self) -> ContentHash {
        self.drawn += 1;
        ContentHash::of(&self.drawn.to_be_bytes())
    }

    /// New content of `kind`, which the proposer holds; its address.
    fn content(&mut self, kind: ContentKind) -> ContentHash {
        self.drawn += 1;
        self.held(kind, self.drawn.to_be_bytes().into())
    }

    /// A new source tree of one file, which the proposer holds; the address of its manifest.
    fn tree(&mut self) -> ContentHash {
        let file = self.content(ContentKind::Blob);
        let manifest: Manifest = [("lib.rs".parse().unwrap(), file)].into_iter().collect();
        self.held(ContentKind::Blob, manifest.encode())
    }

    fn held(&mut self, kind: ContentKind, bytes: Vec<u8>) -> ContentHash {
        let hash = ContentHash::of(&bytes);
        self.content.push((kind, bytes));
        hash
    }

    pub fn pick<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
        (!of.is_empty()).then(|| &of[self.rng.random_range(0..of.len())])
    }

    /// The next command: mostly a new one, sometimes one sent before, as it was or with another
    /// body under its identity.
    pub fn command(&mut self, model: &Model, sent: &[Command]) -> Command {
        let body = self.body(model);
        match (self.rng.random_range(0..10), self.pick(sent)) {
            (0, Some(earlier)) => earlier.clone(),
            (1, Some(earlier)) => Command {
                id: earlier.id,
                body,
            },
            _ => Command {
                id: self.id(),
                body,
            },
        }
    }

    fn body(&mut self, model: &Model) -> CommandBody {
        // Until the Space is founded every other command is rejected, so it is founded soon.
        if !model.control.is_founded() && self.rng.random_bool(0.5) {
            return self.found();
        }
        let listed: Vec<_> = model
            .control
            .roots()
            .map(|record| record.root.id())
            .collect();
        match self.rng.random_range(0..29) {
            0 => self.found(),
            1..=4 => CommandBody::CreateRoot {
                root: self.root(&listed),
                if_taken: if self.rng.random_bool(0.5) {
                    IfTaken::Reuse
                } else {
                    IfTaken::Suffix
                },
            },
            5..=7 => CommandBody::ArchiveRoot {
                // Mostly a listed root, at times one nobody listed.
                root: match (self.rng.random_range(0..8), self.pick(&listed)) {
                    (1.., Some(root)) => *root,
                    _ => self.id(),
                },
                at: self.time(),
            },
            8..=11 => CommandBody::Register(self.registration(model)),
            12 | 13 => CommandBody::SetSecret {
                name: self.secret(),
                sealed: self.sealed(model),
            },
            14 | 15 => self.join(model),
            16 | 17 => self.reachability(model),
            18 | 19 => self.remove_member(model),
            20 => CommandBody::RemoveSecret {
                name: self.secret(),
            },
            21..=24 => self.change_holder(model),
            25..=27 => self.memory(model),
            _ => CommandBody::Withdraw,
        }
    }

    /// The tree of a listed root going from the hold it is in to this node or another member. At
    /// times it goes from another hold, or to a node that is no member, which the control plane
    /// rejects.
    ///
    /// Few trees go anywhere in a run, so the root is mostly one that is not archived, and half of
    /// the time one that another node holds comes here.
    fn change_holder(&mut self, model: &Model) -> CommandBody {
        let archived = self.rng.random_range(0..8) == 0;
        let roots = model.control.roots();
        let roots: Vec<_> = roots
            .filter(|record| archived || record.archived_at.is_none())
            .collect();
        let elsewhere = roots.iter().filter(|record| !record.held_by(self.node));
        let elsewhere: Vec<_> = elsewhere.copied().collect();
        let comes_here = self.rng.random_bool(0.5) && !elsewhere.is_empty();
        let (root, held) = match self.pick(if comes_here { &elsewhere } else { &roots }) {
            Some(record) => (record.root.id(), record.binding().epoch),
            None => (self.id(), Epoch(1)),
        };
        let held = match self.rng.random_range(0..6) {
            0 => Epoch(held.0 + 1),
            _ => held,
        };
        let members: Vec<_> = model.control.members().map(|member| member.node).collect();
        let to = match (self.rng.random_range(0..8), self.pick(&members)) {
            (1.., _) if comes_here => self.node,
            (1, _) => self.node,
            (2.., Some(member)) => *member,
            _ => self.id(),
        };
        let main = SessionRef {
            id: root,
            name: "main".parse().unwrap(),
        };
        let cause = match self.rng.random_range(0..3) {
            0 => HolderChangeCause::Takeover,
            1 => HolderChangeCause::Roam { by: None },
            _ => HolderChangeCause::Roam { by: Some(main) },
        };
        CommandBody::ChangeHolder {
            root,
            held,
            to,
            cause,
        }
    }

    /// One of a few secret names, so that a name is set and removed again.
    fn secret(&mut self) -> SecretName {
        self.pick(&["token", "key"]).unwrap().parse().unwrap()
    }

    /// A value sealed to the members, or at times also to a node that is not one, which the
    /// control plane rejects.
    fn sealed(&mut self, model: &Model) -> Sealed {
        let members = model.control.members().map(|member| member.node).collect();
        self.sealed_to(members)
    }

    /// A value sealed to `to`, or at times also to a node that is not among them.
    fn sealed_to(&mut self, mut to: BTreeSet<NodeId>) -> Sealed {
        if self.rng.random_bool(0.2) {
            to.insert(self.id());
        }
        self.drawn += 1;
        Sealed {
            to,
            ciphertext: format!("sealed {}", self.drawn),
        }
    }

    /// Founding with this node as the founder, under one of a few names: a founding that arrives
    /// again may carry another.
    fn found(&mut self) -> CommandBody {
        let name = *self.pick(&["mac", "vps"]).unwrap();
        CommandBody::Found {
            founder: member(self.node, name),
        }
    }

    /// A node joining under one of a few names, so that names collide: mostly a new node, at
    /// times a member again, under its record or under another name.
    ///
    /// It carries the secrets as [`Script::resealed`] draws them for the members and itself.
    fn join(&mut self, model: &Model) -> CommandBody {
        let members: Vec<_> = model.control.members().collect();
        let name = *self.pick(&["mac", "vps", "box"]).unwrap();
        let member = match (self.rng.random_range(0..6), self.pick(&members)) {
            (0, Some(member)) => (*member).clone(),
            (1, Some(member)) => self::member(member.node, name),
            _ => self::member(self.id(), name),
        };
        let to = members.iter().map(|member| member.node);
        let to = to.chain([member.node]).collect();
        let secrets = self.resealed(model, &to);
        CommandBody::Join { member, secrets }
    }

    /// The removal of a node the Space has a record of, at times of one it has none of: mostly a
    /// member that follows, and else the founder, which votes, or a node removed before.
    ///
    /// It carries the secrets as [`Script::resealed`] draws them for the members that remain.
    fn remove_member(&mut self, model: &Model) -> CommandBody {
        let records = model.control.member_records();
        let nodes: Vec<_> = records
            .map(|record| record.member.node)
            .filter(|node| !self.kept.contains(node))
            .collect();
        let node = match (self.rng.random_range(0..8), self.pick(&nodes)) {
            (1.., Some(node)) => *node,
            _ => self.id(),
        };
        let remain = model.control.members().map(|member| member.node);
        let to = remain.filter(|member| *member != node).collect();
        CommandBody::RemoveMember {
            node,
            at: self.time(),
            secrets: self.resealed(model, &to),
        }
    }

    /// Every secret that holds a value, sealed to `to`.
    ///
    /// At times it lacks one, names the version after the value's, or seals to another node as
    /// well, each of which the control plane rejects.
    fn resealed(&mut self, model: &Model, to: &BTreeSet<NodeId>) -> BTreeMap<SecretName, Resealed> {
        let mut secrets = BTreeMap::new();
        for active in model
            .control
            .secrets()
            .filter(|secret| secret.sealed.is_some())
        {
            let version = match self.rng.random_range(0..12) {
                0 => continue,
                1 => active.version + 1,
                _ => active.version,
            };
            let sealed = self.sealed_to(to.clone());
            secrets.insert(active.name.clone(), Resealed { version, sealed });
        }
        secrets
    }

    /// A member declaring where it is reached, at times a node that is no member, which the
    /// control plane rejects: one of a few addresses or none, and one of a few relays or none,
    /// so that two members ask for one relay's URL.
    fn reachability(&mut self, model: &Model) -> CommandBody {
        let members: Vec<_> = model.control.members().map(|member| member.node).collect();
        let node = match (self.rng.random_range(0..8), self.pick(&members)) {
            (1.., Some(node)) => *node,
            _ => self.id(),
        };
        let address = *self
            .pick(&["203.0.113.9:4433", "[2001:db8::9]:4433"])
            .unwrap();
        let addresses = match self.rng.random_bool(0.5) {
            true => Addresses::new([address.parse().unwrap()]).unwrap(),
            false => Addresses::default(),
        };
        let url = *self
            .pick(&["https://203.0.113.9:8443", "https://relay.example.com"])
            .unwrap();
        self.drawn += 1;
        let relay = self.rng.random_bool(0.6).then(|| Relay {
            url: url.parse().unwrap(),
            certificate: RelayCertificate::new(format!("certificate {}", self.drawn)),
        });
        CommandBody::SetReachability {
            node,
            addresses,
            relay,
        }
    }

    /// A root under one of a few names, so that names collide; mostly created to run on this
    /// node, and at times with the identity of a root already listed.
    fn root(&mut self, listed: &[SessionId]) -> Root {
        let id = match (self.rng.random_range(0..10), self.pick(listed)) {
            (0, Some(listed)) => *listed,
            _ => self.id(),
        };
        let node = if self.rng.random_bool(0.8) {
            self.node
        } else {
            self.id()
        };
        let name = *self.pick(&["work", "main", "notes"]).unwrap();
        Root::try_from(Creation {
            id,
            name: name.parse().unwrap(),
            parent: None,
            created_at: self.time(),
            binding: Binding::first(node),
            profile: ProfileName::default(),
            working_dir: WorkingDir::new(node, "/work".into()).unwrap(),
        })
        .unwrap()
    }

    /// A registration numbered after the latest one, or at times as the latest or past the next,
    /// which the control plane rejects.
    fn registration(&mut self, model: &Model) -> Registration {
        let latest = model
            .control
            .latest_registration()
            .map_or(0, |latest| latest.0);
        let id = RegistrationId(match self.rng.random_range(0..6) {
            0 => latest.max(1),
            1 => latest + 2,
            _ => latest + 1,
        });
        let mut plugins = BTreeMap::new();
        for (plugin, name) in self.plugins.clone() {
            let settings = PluginSettings::default();
            let change = match self.rng.random_range(0..6) {
                0 => PluginChange::Created {
                    name,
                    code: self.code(),
                    settings,
                },
                1 => PluginChange::Code {
                    code: self.code(),
                    settings,
                },
                2 => PluginChange::Settings { settings },
                3 => PluginChange::Renamed { name },
                4 => PluginChange::Removed,
                _ => continue,
            };
            plugins.insert(plugin, change);
        }
        Registration {
            id,
            node: self.node,
            initiator: self.initiator(),
            plugins,
            configuration: self.rng.random_bool(0.5).then(|| Configuration {
                document: serde_json::json!({ "drawn": self.drawn }),
                source: self.content(ContentKind::Blob),
            }),
            instructions: self.instructions(model),
            created_at: self.time(),
        }
    }

    /// Code as a registration chooses it: a source directory built into new bytes, or the
    /// host's factory code.
    fn code(&mut self) -> CodeChoice {
        if self.rng.random_bool(0.6) {
            CodeChoice::Directory(SourceDirectory {
                tree: self.tree(),
                sdk: self.hash(),
                artifact: self.content(ContentKind::Artifact),
            })
        } else {
            CodeChoice::Factory
        }
    }

    /// What a registration changes in the standing instructions: a text for a file, or the
    /// removal of one the control plane holds a text for.
    ///
    /// A text spans lines and is not ASCII: a store that normalized it would hand back another.
    fn instructions(&mut self, model: &Model) -> InstructionsChanges {
        let mut registered = BTreeSet::new();
        for (file, text) in model
            .control
            .registrations()
            .iter()
            .flat_map(|registration| &registration.instructions)
        {
            match text {
                FileChange::Content(_) => registered.insert(file),
                FileChange::Removed => registered.remove(file),
            };
        }
        let files = [
            InstructionsFile::Owner,
            InstructionsFile::Profile(ProfileName::default()),
        ];
        let mut changes = InstructionsChanges::new();
        for file in files {
            match self.rng.random_range(0..4) {
                0 => {
                    let text = format!(
                        "# 说明 {}

- 逐字保留
",
                        self.drawn
                    );
                    changes.insert(file, FileChange::Content(text.try_into().unwrap()));
                }
                1 if registered.contains(&file) => {
                    changes.insert(file, FileChange::Removed);
                }
                _ => {}
            }
        }
        changes
    }

    fn initiator(&mut self) -> Initiator {
        match self.rng.random_range(0..4) {
            0 => Initiator::Host,
            1 => Initiator::Owner { reason: None },
            2 => Initiator::Owner {
                reason: Some("the owner asked".parse().unwrap()),
            },
            _ => Initiator::Agent {
                session: SessionRef {
                    id: self.id(),
                    name: "main".parse().unwrap(),
                },
                call: self.id(),
                reason: "the agent changed its code".parse().unwrap(),
            },
        }
    }
}

/// The record of `node` under `name`, with keys that are text the store does not read. The one
/// named `vps` declares addresses, the others none.
pub(super) fn member(node: NodeId, name: &str) -> Member {
    let addresses: &[&str] = match name {
        "vps" => &["203.0.113.7:4433", "[2001:db8::7]:4433"],
        _ => &[],
    };
    Member {
        node,
        name: name.parse().unwrap(),
        sealing_key: SealingKey::new(format!("key of {name}")),
        identity_key: IdentityKey::new(format!("identity key of {name}")),
        endpoint: EndpointId::new(format!("endpoint of {name}")),
        addresses: Addresses::new(addresses.iter().map(|address| address.parse().unwrap()))
            .unwrap(),
        relay: None,
    }
}
