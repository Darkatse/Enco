//! The control plane as a value in memory: what the commands decided so far leave of it.
use crate::store::control::{Records, Snapshot};
use enco_core::*;
use enco_space::{Command, Control, ControlWrite, Decision, Listing, SecretRecord};
use std::collections::BTreeMap;

/// The control plane as the commands decided so far leave it.
pub(super) struct Model {
    pub control: Control,
    pub founded: bool,
    /// The members, keyed by node as the table is; the table also keeps names unique.
    pub members: BTreeMap<NodeId, Member>,
    pub roots: BTreeMap<SessionId, Listing>,
    pub registrations: Vec<Registration>,
    /// Each secret's record, keyed by name as the table is; the members a value is sealed to
    /// are rows that refer to the members' table.
    pub secrets: BTreeMap<SecretName, SecretRecord>,
    decisions: BTreeMap<CommandId, Decision>,
}

impl Model {
    pub fn new() -> Self {
        Self {
            control: Control::unfounded([]),
            founded: false,
            members: BTreeMap::new(),
            roots: BTreeMap::new(),
            registrations: Vec::new(),
            secrets: BTreeMap::new(),
            decisions: BTreeMap::new(),
        }
    }

    /// Decide `command` on everything decided before, and keep what the decision adds; returns
    /// the decision, none for a command decided before.
    pub fn apply(&mut self, command: &Command) -> Option<Decision> {
        let decided = self.control.apply(command)?;
        self.decisions.insert(command.id, decided.decision.clone());
        for write in decided.writes {
            match write {
                ControlWrite::Version(_) => self.founded = true,
                ControlWrite::Member(member) => {
                    assert!(!self.members.values().any(|taken| taken.name == member.name));
                    assert!(self.members.insert(member.node, member).is_none());
                }
                ControlWrite::Root(root) => {
                    let listing = Listing {
                        root,
                        archived_at: None,
                    };
                    self.roots.insert(listing.root.id(), listing);
                }
                ControlWrite::Archive { root, at } => {
                    self.roots.get_mut(&root).unwrap().archived_at = Some(at);
                }
                ControlWrite::Registration(registration) => self.registrations.push(registration),
                ControlWrite::Secret(secret) => {
                    let sealed_to = secret.sealed.iter().flat_map(|sealed| &sealed.to);
                    assert!(
                        sealed_to
                            .into_iter()
                            .all(|node| self.members.contains_key(node))
                    );
                    self.secrets.insert(secret.name.clone(), secret);
                }
                ControlWrite::Reseal { name, sealed } => {
                    assert!(sealed.to.iter().all(|node| self.members.contains_key(node)));
                    let held = self.secrets.get_mut(&name).unwrap();
                    assert!(held.sealed.is_some());
                    held.sealed = Some(sealed);
                }
            }
        }
        Some(decided.decision)
    }

    /// What the store's tables export when they hold exactly this.
    pub fn exported(&self) -> Snapshot {
        Snapshot {
            space: self.founded.then(|| Records {
                members: self.members.values().cloned().collect(),
                roots: self.roots.values().cloned().collect(),
                registrations: self.registrations.clone(),
                secrets: self.secrets.values().cloned().collect(),
            }),
            decisions: self
                .decisions
                .iter()
                .map(|(command, decision)| (*command, decision.clone()))
                .collect(),
        }
    }
}
