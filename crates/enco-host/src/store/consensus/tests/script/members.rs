//! The commands about the members, and the record of one.
use super::{Model, Script};
use enco_core::*;
use enco_space::{CommandBody, RelayChange};
use rand::RngExt;

impl Script {
    /// Founding with this node as the founder, under one of a few names: a founding that arrives
    /// again may carry another.
    pub(super) fn found(&mut self) -> CommandBody {
        let name = *self.pick(&["mac", "vps"]).unwrap();
        CommandBody::Found {
            founder: member(self.node, name),
        }
    }

    /// A node joining under one of a few names, so that names collide: mostly a new node, at times
    /// a witness, and at times a member again, under its record or under another name.
    ///
    /// It carries the secrets as [`Script::resealed`] draws them for the full nodes that it leaves.
    pub(super) fn join(&mut self, model: &Model) -> CommandBody {
        let members: Vec<_> = model.control.members().collect();
        let name = *self.pick(&["mac", "vps", "box"]).unwrap();
        let member = match (self.rng.random_range(0..6), self.pick(&members)) {
            (0, Some(member)) => (*member).clone(),
            (1, Some(member)) => self::member(member.node, name),
            (2, _) => Member {
                kind: MemberKind::Witness,
                ..self::member(self.id(), name)
            },
            _ => self::member(self.id(), name),
        };
        let mut to = model.control.full_nodes();
        to.extend(member.as_full().map(|joining| joining.node));
        let secrets = self.resealed(model, &to);
        CommandBody::Join { member, secrets }
    }

    /// The removal of a node the Space has a record of, at times of one it has none of: mostly a
    /// member that follows, and else one that votes, or a node removed before.
    ///
    /// It carries the secrets as [`Script::resealed`] draws them for the full nodes that remain.
    pub(super) fn remove_member(&mut self, model: &Model) -> CommandBody {
        let records = model.control.member_records();
        let nodes: Vec<_> = records
            .map(|record| record.member.node)
            .filter(|node| !self.kept.contains(node))
            .collect();
        let node = match (self.rng.random_range(0..8), self.pick(&nodes)) {
            (1.., Some(node)) => *node,
            _ => self.id(),
        };
        let mut to = model.control.full_nodes();
        to.remove(&node);
        CommandBody::RemoveMember {
            node,
            at: self.time(),
            secrets: self.resealed(model, &to),
        }
    }

    /// Those that are to vote: up to three nodes, mostly members, so that at times there are too
    /// few full nodes among them, an even number, or one that is no member.
    pub(super) fn set_voters(&mut self, model: &Model) -> CommandBody {
        let members: Vec<_> = model.control.members().map(|member| member.node).collect();
        let voters = (0..self.rng.random_range(0..4)).map(|_| {
            match (self.rng.random_range(0..12), self.pick(&members)) {
                (1.., Some(node)) => *node,
                _ => self.id(),
            }
        });
        CommandBody::SetVoters {
            voters: voters.collect(),
        }
    }

    /// A member going silent, at times one that is absent already or a node that is no member,
    /// which the control plane rejects.
    pub(super) fn begin_absence(&mut self, model: &Model) -> CommandBody {
        let members: Vec<_> = model.control.members().map(|member| member.node).collect();
        let node = match (self.rng.random_range(0..8), self.pick(&members)) {
            (1.., Some(node)) => *node,
            _ => self.id(),
        };
        self.begin_absence_of(node)
    }

    /// A node that is absent coming back, a removed one as well; at times from an absence it is not
    /// in. The control plane rejects both of these.
    pub(super) fn end_absence(&mut self, model: &Model) -> CommandBody {
        let records = model.control.member_records();
        let absent: Vec<_> = records.filter_map(|record| record.absent()).collect();
        let absence = match (self.rng.random_range(0..6), self.pick(&absent)) {
            (0, Some(absence)) => AbsenceId {
                number: absence.number + 1,
                ..*absence
            },
            (_, Some(absence)) => *absence,
            (_, None) => AbsenceId {
                node: self.node,
                number: 1,
            },
        };
        CommandBody::EndAbsence {
            absence,
            at: self.time(),
        }
    }

    /// The next step towards this node taking a tree over from a node that is absent: a tree goes
    /// to another node, that node goes silent, and this one takes the tree over, at times once the
    /// other is back.
    pub(super) fn towards_a_takeover(&mut self, model: &Model) -> CommandBody {
        let control = &model.control;
        let roots = control.roots();
        let roots: Vec<_> = roots
            .filter(|record| record.archived_at.is_none())
            .collect();
        let elsewhere = roots.iter().filter(|record| !record.held_by(self.node));
        let elsewhere: Vec<_> = elsewhere.copied().collect();
        if let Some(record) = self.pick(&elsewhere).copied() {
            let holder = control.member_record(record.binding().node);
            let away = holder.map_or(0, |holder| holder.absences.len() as u64);
            if away == 0 {
                return self.begin_absence_of(record.binding().node);
            }
            let absence = AbsenceId {
                node: record.binding().node,
                number: away,
            };
            let is_open = holder.is_some_and(|holder| holder.absent().is_some());
            if is_open && self.rng.random_bool(0.25) {
                let at = self.time();
                return CommandBody::EndAbsence { absence, at };
            }
            return CommandBody::ChangeHolder {
                root: record.root.id(),
                held: record.binding().epoch,
                to: self.node,
                cause: HolderChangeCause::Takeover {
                    by: TakeoverBy::Absence { absence },
                },
            };
        }
        let others: Vec<_> = control.full_nodes().into_iter().collect();
        let others: Vec<_> = others
            .into_iter()
            .filter(|node| *node != self.node)
            .collect();
        match (self.pick(&roots).copied(), self.pick(&others).copied()) {
            (Some(record), Some(to)) => CommandBody::ChangeHolder {
                root: record.root.id(),
                held: record.binding().epoch,
                to,
                cause: HolderChangeCause::Roam { by: None },
            },
            _ => self.begin_absence(model),
        }
    }

    fn begin_absence_of(&mut self, node: NodeId) -> CommandBody {
        CommandBody::BeginAbsence {
            node,
            since: self.time(),
        }
    }

    /// A member declaring anew what it declares of itself, at times a node that is no member, which
    /// the control plane rejects as it does an uptime of a witness.
    ///
    /// Each part is left out at times. The addresses are one of a few or none, and the relay is at
    /// one of a few URLs, so that two members ask for one.
    pub(super) fn update_member(&mut self, model: &Model) -> CommandBody {
        let members: Vec<_> = model.control.members().map(|member| member.node).collect();
        let node = match (self.rng.random_range(0..8), self.pick(&members)) {
            (1.., Some(node)) => *node,
            _ => self.id(),
        };
        let address = *self
            .pick(&["203.0.113.9:4433", "[2001:db8::9]:4433"])
            .unwrap();
        let addresses = match self.rng.random_range(0..5) {
            0 => None,
            1 | 2 => Some(Addresses::default()),
            _ => Some(Addresses::new([address.parse().unwrap()]).unwrap()),
        };
        let url = *self
            .pick(&["https://203.0.113.9:8443", "https://relay.example.com"])
            .unwrap();
        self.drawn += 1;
        let relay = match self.rng.random_range(0..6) {
            0 => RelayChange::Keep,
            1 | 2 => RelayChange::Stop,
            _ => RelayChange::Run(Relay {
                url: url.parse().unwrap(),
                certificate: RelayCertificate::new(format!("certificate {}", self.drawn)),
            }),
        };
        let uptime = match self.rng.random_range(0..6) {
            0 => Some(Uptime::AlwaysOn),
            1 | 2 => Some(Uptime::OftenOffline),
            _ => None,
        };
        CommandBody::UpdateMember {
            node,
            addresses,
            relay,
            uptime,
        }
    }
}

/// The record of `node` under `name`, with keys that are text the store does not read. The one
/// named `vps` declares addresses, the others none.
pub(in crate::store::consensus::tests) fn member(node: NodeId, name: &str) -> Member {
    let addresses: &[&str] = match name {
        "vps" => &["203.0.113.7:4433", "[2001:db8::7]:4433"],
        _ => &[],
    };
    Member {
        node,
        name: name.parse().unwrap(),
        kind: MemberKind::full(SealingKey::new(format!("key of {name}"))),
        identity_key: IdentityKey::new(format!("identity key of {name}")),
        endpoint: EndpointId::new(format!("endpoint of {name}")),
        addresses: Addresses::new(addresses.iter().map(|address| address.parse().unwrap()))
            .unwrap(),
        relay: None,
    }
}
