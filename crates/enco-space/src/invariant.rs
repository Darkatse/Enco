//! What must hold of the control plane and of a node's Sessions after every applied batch.
use crate::{Control, MemberRecord, MemberState, NodeSessions, root::shared_names};
use enco_core::{SecretName, SessionId, SessionName};

/// One promise of a Space that the control plane, or a node's Sessions beside it, break.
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
    /// A secret holds a value whose recipients are not exactly the members now.
    ///
    /// A value is sealed to the members when it is set, and a command that changes the members
    /// carries every value sealed anew to the members it leaves.
    SecretRecipientsMismatch {
        /// The secret's name.
        name: SecretName,
    },
    /// The Space is founded and no member votes, so no further command is ever decided.
    NoVoter,
}

/// Every promise the control plane and this node's Sessions break.
///
/// On a founded node it is empty after every batch the node applied and aligned. It is the one
/// statement of these promises, for whatever checks a node; what the control plane's tables keep
/// themselves, [`Control::fold`] keeps.
pub fn violations(control: &Control, sessions: &NodeSessions) -> Vec<Violation> {
    let mut found: Vec<_> = shared_names(control.roots())
        .into_iter()
        .map(|(name, roots)| Violation::NameShared {
            name: name.clone(),
            roots,
        })
        .collect();
    for record in control.roots() {
        let root = record.root.id();
        let archived = record.archived_at.is_some();
        let Some(entry) = sessions.session(root) else {
            if !archived && sessions.created_here(&record.root) {
                found.push(Violation::Unmaterialized { root });
            }
            continue;
        };
        if let Some(parent) = entry.parent {
            found.push(Violation::RootUnderParent { root, parent });
        }
        match (archived, entry.archived) {
            (true, false) => found.push(Violation::ArchiveNotFollowed { root }),
            (false, true) => found.push(Violation::ArchivedWithoutRecord { root }),
            (true, true) | (false, false) => {}
        }
    }
    for (session, entry) in sessions.sessions() {
        match entry.parent {
            None if control.root(session).is_none() => {
                found.push(Violation::Unlisted { root: session });
            }
            Some(parent)
                if !entry.archived && sessions.session(parent).is_some_and(|p| p.archived) =>
            {
                found.push(Violation::UnarchivedUnder { session, parent });
            }
            None | Some(_) => {}
        }
    }
    let votes = |record: &MemberRecord| record.state == MemberState::Voting;
    if control.is_founded() && !control.member_records().any(votes) {
        found.push(Violation::NoVoter);
    }
    let members = || control.members().map(|member| &member.node);
    for secret in control.secrets() {
        if secret
            .sealed
            .as_ref()
            .is_some_and(|sealed| !sealed.to.iter().eq(members()))
        {
            found.push(Violation::SecretRecipientsMismatch {
                name: secret.name.clone(),
            });
        }
    }
    found
}
