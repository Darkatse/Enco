//! How commands about root Sessions and who holds their trees are decided.
use super::{ControlWrite, Founded};
use crate::{
    ArchiveRootRejection, Archived, ChangeHolderRejection, CreateRootRejection, HolderChange,
    Outcome, Root, RootRecord,
};
use enco_core::{
    DateTime, Epoch, HolderChangeCause, IfTaken, NodeId, SessionId, SessionName, TakeoverBy, Utc,
};
use std::collections::BTreeMap;

impl Founded {
    pub(super) fn create_root(
        &self,
        root: &Root,
        if_taken: IfTaken,
    ) -> Outcome<SessionId, CreateRootRejection> {
        if self.roots.contains_key(&root.id()) {
            return Outcome::Rejected(CreateRootRejection::AlreadyExists);
        }
        let named = self.active_names();
        let root = match (named.get(root.name()), if_taken) {
            (None, _) => root.clone(),
            (Some(taken), IfTaken::Reuse) => {
                return Outcome::Accepted {
                    value: *taken,
                    writes: Vec::new(),
                };
            }
            (Some(_), IfTaken::Suffix) => {
                // The names are finite, so some number is free.
                let mut number = 2;
                while named.contains_key(&root.name().numbered(number)) {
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

    pub(super) fn archive_root(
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

    pub(super) fn change_holder(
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
            && !self.is_away_in(now.node, *absence)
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

    /// The active names, each with the root that has it.
    fn active_names(&self) -> BTreeMap<&SessionName, SessionId> {
        self.roots
            .values()
            .filter_map(|record| Some((record.active_name()?, record.root.id())))
            .collect()
    }
}
