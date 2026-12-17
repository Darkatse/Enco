//! What must hold of the control plane and of a node's rows after every applied batch.
use crate::{Control, Local, root::shared_names};
use enco_core::{NodeId, NodeName, SecretName, SessionId, SessionName};
use std::collections::BTreeMap;

/// One promise of a Space that the control plane, or a node's rows beside it, break.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    /// Two unarchived roots hold one name.
    NameShared {
        /// What both roots are called.
        name: SessionName,
        /// The two roots, in identity order.
        roots: [SessionId; 2],
    },
    /// An unarchived root was created to run on this node, and the node has no row for it.
    Unmaterialized {
        /// The root without a row.
        root: SessionId,
    },
    /// The node has a root row the directory does not list.
    Unlisted {
        /// The unlisted row.
        root: SessionId,
    },
    /// The row of a listed root has a parent, so the rows under it need not form a tree.
    RootUnderParent {
        /// The listed root.
        root: SessionId,
        /// The parent its row names.
        parent: SessionId,
    },
    /// The control plane archived a root, and its row on this node is not archived.
    ArchiveNotFollowed {
        /// The archived root.
        root: SessionId,
    },
    /// A root's row on this node is archived, and the control plane holds no archive of it.
    ArchivedWithoutRecord {
        /// The root archived only here.
        root: SessionId,
    },
    /// A Session's row is not archived while its parent's is.
    UnarchivedUnder {
        /// The unarchived Session.
        session: SessionId,
        /// Its archived parent.
        parent: SessionId,
    },
    /// Two members have one name.
    MemberNameShared {
        /// What both members are called.
        name: NodeName,
        /// The two members, in identity order.
        nodes: [NodeId; 2],
    },
    /// A secret holds a value whose recipients are not exactly the members now.
    ///
    /// A value is sealed to the members when it is set, and a command that changes the members
    /// carries every value sealed anew to the members it leaves.
    SecretSealedToOthers {
        /// The secret's name.
        name: SecretName,
    },
}

/// Every promise the control plane and this node's rows break.
///
/// On a founded node it is empty after every batch the node applied and aligned. It is the one
/// statement of these promises, for whatever checks a node.
pub fn violations(control: &Control, local: &Local) -> Vec<Violation> {
    let mut found: Vec<_> = shared_names(control.roots())
        .into_iter()
        .map(|(name, roots)| Violation::NameShared {
            name: name.clone(),
            roots,
        })
        .collect();
    for listing in control.roots() {
        let root = listing.root.id();
        let archived = listing.archived_at.is_some();
        let Some(row) = local.row(root) else {
            if !archived && local.created_here(&listing.root) {
                found.push(Violation::Unmaterialized { root });
            }
            continue;
        };
        if let Some(parent) = row.parent {
            found.push(Violation::RootUnderParent { root, parent });
        }
        match (archived, row.archived) {
            (true, false) => found.push(Violation::ArchiveNotFollowed { root }),
            (false, true) => found.push(Violation::ArchivedWithoutRecord { root }),
            (true, true) | (false, false) => {}
        }
    }
    for (session, row) in local.rows() {
        match row.parent {
            None if control.listing(session).is_none() => {
                found.push(Violation::Unlisted { root: session });
            }
            Some(parent) if !row.archived && local.row(parent).is_some_and(|row| row.archived) => {
                found.push(Violation::UnarchivedUnder { session, parent });
            }
            None | Some(_) => {}
        }
    }
    let mut named = BTreeMap::new();
    for member in control.members() {
        if let Some(holder) = named.insert(&member.name, member.node) {
            found.push(Violation::MemberNameShared {
                name: member.name.clone(),
                nodes: [holder, member.node],
            });
        }
    }
    let members = || control.members().map(|member| &member.node);
    for (name, state) in control.secrets() {
        if state
            .sealed_to
            .as_ref()
            .is_some_and(|sealed_to| !sealed_to.iter().eq(members()))
        {
            let name = name.clone();
            found.push(Violation::SecretSealedToOthers { name });
        }
    }
    found
}
