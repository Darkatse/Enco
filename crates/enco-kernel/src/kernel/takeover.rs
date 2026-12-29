//! The owner having this node take trees over from nodes that are out of reach: which there are, and
//! taking one over once the owner names it.
use super::*;
use crate::{AbsentNode, BeforeTakeover, SessionLookupError};
use std::collections::BTreeMap;
use tokio::task::JoinSet;

/// A node whose trees cannot come by themselves, with those that this node can take over from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HolderOutOfReach {
    /// The node.
    pub holder: Holder,
    /// How it is absent; none when it and this node are only not connected with each other.
    ///
    /// Once it is gone, a tree of it is taken over without the owner as soon as there is something
    /// to do in the tree.
    pub absence: Option<AbsentNode>,
    /// The roots of the trees, by name, at least one.
    pub roots: Vec<TakeoverCandidate>,
}

/// A root whose tree this node can take over from the node that holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeoverCandidate {
    /// The root's name.
    pub root: SessionName,
    /// The time of the last thing here, from which the tree would go on; none when nothing of it is
    /// here.
    pub until: Option<DateTime<Utc>>,
    /// What keeps this node from going on with the tree; none when nothing does.
    pub obstacle: Option<HoldObstacle>,
}

/// What came of the owner's request that this node take a tree over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Takeover {
    /// The tree was here already.
    Already,
    /// This node holds the tree now.
    Done {
        /// The node that held it.
        holder: Holder,
        /// The time of the last thing here, from which the tree goes on; none when nothing of it
        /// was here.
        until: Option<DateTime<Utc>>,
    },
}

impl Kernel {
    /// The unarchived roots whose trees this node can take over, under the nodes that hold them,
    /// which are in the order of their names.
    ///
    /// Its copies first take whatever more of those trees the connected nodes have, as they do
    /// before a takeover, so each tells where its tree would go on from. Whether the control plane
    /// decides a command of this node now, which every takeover takes, is not asked.
    pub async fn takeover_candidates(&self) -> Result<Vec<HolderOutOfReach>, KernelError> {
        let mut known = self.deps.store.sessions().await?;
        known.retain(|KnownSession { session, .. }| {
            session.parent.is_none() && session.archived_at.is_none()
        });
        // Side by side: one that a silent member holds up keeps no other waiting.
        let candidates = known
            .into_iter()
            .map(|known| candidate(Arc::clone(&self.deps), known.session))
            .collect::<JoinSet<_>>()
            .join_all()
            .await;
        let candidates: Result<Vec<_>, _> = candidates.into_iter().collect();
        let mut candidates: Vec<_> = candidates?.into_iter().flatten().collect();
        candidates.sort_by(|(.., a), (.., b)| a.root.cmp(&b.root));
        // Read once and last, so every root of a node is told under one state of that node.
        let contact = self.deps.store.contact().borrow().clone();
        let mut holders = BTreeMap::new();
        for (node, holder, root) in candidates {
            let there = holders.entry(node).or_insert_with(|| HolderOutOfReach {
                holder,
                absence: contact.absence_of(node).cloned(),
                roots: Vec::new(),
            });
            there.roots.push(root);
        }
        let mut holders: Vec<_> = holders.into_values().collect();
        holders.sort_by(|a, b| a.holder.name.cmp(&b.holder.name));
        Ok(holders)
    }

    /// Take over the tree of the root `selector` names, as the owner asks; returns the root with
    /// what came of that.
    ///
    /// This node's copy first takes whatever more of the tree the connected nodes have. The tree
    /// goes on from where the copy ends. Whatever the node that held it did after that is left out,
    /// and that node tells the root of it once it is back.
    ///
    /// Whether the tree can go on here is not asked: a Session whose profile has no reply model
    /// here says so in its next Round.
    ///
    /// `command` identifies the request, for the owner agrees to end one hold of the tree and no
    /// other. Sent again, by this node or another, it ends none, and the answer is where the tree
    /// is by then.
    ///
    /// Fails with `NotARoot` for a child, with `Archived` when the root is, with `HolderConnected`
    /// when the tree can come by itself, and with `TakenElsewhere` when another change of its
    /// holder came first.
    pub async fn take_over(
        &self,
        command: CommandId,
        selector: &str,
    ) -> Result<(SessionRef, Takeover), KernelError> {
        let root = self.find_unarchived(&lifecycle::select(selector)?).await?;
        self.ensure_root(&root, RootOnly::TakeOver).await?;
        let store = &self.deps.store;
        let came_to = match store.prepare_takeover(root.id).await? {
            BeforeTakeover::Here => Takeover::Already,
            BeforeTakeover::Connected(holder) => {
                return Err(SessionLookupError::HolderConnected {
                    root: root.name,
                    holder,
                    here: store.node().name,
                }
                .into());
            }
            BeforeTakeover::Ready {
                held,
                holder,
                until,
                ..
            } => {
                let by = TakeoverBy::Owner;
                store.take_over(command, root.id, held, by).await??;
                if let Some(elsewhere) = store.elsewhere(root.id).await? {
                    return Err(SessionLookupError::TakenElsewhere {
                        root: root.name,
                        holder: elsewhere.holder,
                    }
                    .into());
                }
                Takeover::Done { holder, until }
            }
        };
        Ok((root.reference(), came_to))
    }
}

/// `root` as one whose tree this node can take over, with the node that holds it; none when it
/// cannot: the tree is here, or can come by itself.
async fn candidate(
    deps: Arc<SessionDeps>,
    root: SessionRecord,
) -> Result<Option<(NodeId, Holder, TakeoverCandidate)>, KernelError> {
    let BeforeTakeover::Ready {
        node,
        holder,
        until,
        ..
    } = deps.store.prepare_takeover(root.id).await?
    else {
        return Ok(None);
    };
    let candidate = TakeoverCandidate {
        root: root.name,
        until,
        obstacle: deps.hold_obstacle(root.id, None).await?,
    };
    Ok(Some((node, holder, candidate)))
}
