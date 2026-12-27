//! What must hold of the control plane and of a node's Sessions after every applied batch.
use crate::{
    Control, MemberRecord, MemberState, NodeSession, NodeSessions, root::shared_names,
    sessions::keeps_trees,
};
use enco_core::{Event, NodeId, SecretName, SessionId, SessionName};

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
    /// A Session has a row on this node, which has no trees: it is no member yet, or a witness.
    Misplaced {
        /// The Session with the row.
        session: SessionId,
    },
    /// An unarchived root has no row on this node, which is or was a full node.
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
    /// This node holds an archived Session that was not given the halt its archive brings.
    ArchivedWithoutHalt {
        /// The Session without its halt.
        session: SessionId,
    },
    /// The archive of a child took a Session's parent, and not the Session.
    UnarchivedUnder {
        /// The Session it did not take.
        session: SessionId,
        /// Its archived parent.
        parent: SessionId,
    },
    /// A secret holds a value whose recipients are not exactly the full nodes now.
    ///
    /// A value is sealed to the full nodes when it is set, and a command that changes who they are
    /// carries every value sealed anew to those it leaves.
    SecretRecipientsMismatch {
        /// The secret's name.
        name: SecretName,
    },
    /// The Space is founded and no member votes, so no further command is ever decided.
    NoVoter,
}

/// Every promise the control plane and this node's Sessions break.
///
/// It is empty after every batch the node applied and aligned. It is the one
/// statement of these promises, for whatever checks a node; what the control plane's tables keep
/// themselves, [`Control::fold`] keeps.
pub fn violations(control: &Control, node: NodeId, sessions: &NodeSessions) -> Vec<Violation> {
    let mut found: Vec<_> = shared_names(control.roots())
        .into_iter()
        .map(|(name, roots)| Violation::NameShared {
            name: name.clone(),
            roots,
        })
        .collect();
    let keeps_trees = keeps_trees(control, node);
    for record in control.roots() {
        let root = record.root.id();
        match sessions.session(root) {
            None if keeps_trees && record.archived_at.is_none() => {
                found.push(Violation::Unmaterialized { root });
            }
            Some(NodeSession {
                parent: Some(parent),
                ..
            }) => {
                found.push(Violation::RootUnderParent {
                    root,
                    parent: *parent,
                });
            }
            None | Some(_) => {}
        }
    }
    for (session, entry) in sessions.sessions() {
        if !keeps_trees {
            found.push(Violation::Misplaced { session });
        }
        let held_and_archived = control.root(entry.root).is_some_and(|record| {
            record.held_by(node)
                && (entry.archived_with_child.is_some() || record.archived_at.is_some())
        });
        let has_archive_halt =
            entry.log_ended || entry.waiting_halts.iter().any(Event::is_archive_halt);
        if held_and_archived && !has_archive_halt {
            found.push(Violation::ArchivedWithoutHalt { session });
        }
        match entry.parent {
            None if control.root(session).is_none() => {
                found.push(Violation::Unlisted { root: session });
            }
            Some(parent)
                if entry.archived_with_child.is_none()
                    && sessions
                        .session(parent)
                        .is_some_and(|parent| parent.archived_with_child.is_some()) =>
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
    let full_nodes = control.full_nodes();
    for secret in control.secrets() {
        if secret
            .sealed
            .as_ref()
            .is_some_and(|sealed| sealed.to != full_nodes)
        {
            found.push(Violation::SecretRecipientsMismatch {
                name: secret.name.clone(),
            });
        }
    }
    found
}
