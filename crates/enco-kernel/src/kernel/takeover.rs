//! The owner having this node take a tree over from one that is out of reach.
use super::*;
use crate::{AbsentNode, BeforeTakeover};

/// What came of the owner's request to take a tree over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Takeover {
    /// The tree is here already.
    Already,
    /// It can be taken over, and was not: the owner has yet to confirm it.
    Unconfirmed {
        /// The node that holds it.
        holder: Holder,
        /// The time of the last thing here that the tree would go on from; none when nothing of it
        /// is here.
        until: Option<DateTime<Utc>>,
        /// How that node is absent; none when the two nodes are only not connected with each other.
        ///
        /// Once it is gone, the tree is taken over without the owner as soon as there is something
        /// to do in it.
        absence: Option<AbsentNode>,
    },
    /// This node holds the tree now.
    Done,
}

impl Kernel {
    /// Take over the tree of the root `selector` names, once the owner `confirmed` it; returns the
    /// root with what came of that.
    ///
    /// Confirmed or not, this node's copy first takes whatever more of the tree the connected nodes
    /// have. The tree goes on from where the copy ends. Whatever the node that held it did after
    /// that is left out, and that node tells the root of it once it is back.
    ///
    /// Whether the tree can go on here is not asked: a Session whose profile has no reply model
    /// here says so in its next Round.
    ///
    /// Fails with `NotARoot` for a child, with `Archived` when the root is, with `HolderConnected`
    /// when the tree can come by itself, and with `TakenElsewhere` when another change of its
    /// holder came first.
    pub async fn take_over(
        &self,
        selector: &str,
        confirmed: bool,
    ) -> Result<(SessionRef, Takeover), KernelError> {
        let root = self.find_unarchived(&lifecycle::select(selector)?).await?;
        self.ensure_root(&root, RootOnly::TakeOver).await?;
        let store = &self.deps.store;
        let came_to = match store.prepare_takeover(root.id).await? {
            BeforeTakeover::Here => Takeover::Already,
            BeforeTakeover::Connected(holder) => {
                return Err(KernelError::HolderConnected {
                    root: root.name,
                    holder,
                    here: store.node().name,
                });
            }
            BeforeTakeover::Ready { holder, until, .. } if !confirmed => {
                // The tree may have come to another holder since the root was found.
                let node = self.session(root.id).await?.binding.node;
                let absence = store.contact().borrow().absence_of(node).cloned();
                Takeover::Unconfirmed {
                    holder,
                    until,
                    absence,
                }
            }
            BeforeTakeover::Ready { held, .. } => {
                store.take_over(root.id, held, TakeoverBy::Owner).await??;
                if let Some(elsewhere) = store.elsewhere(root.id).await? {
                    return Err(KernelError::TakenElsewhere {
                        root: root.name,
                        holder: elsewhere.holder,
                    });
                }
                Takeover::Done
            }
        };
        Ok((root.reference(), came_to))
    }
}
