//! The one table of the trees this node holds: what begins and ends each, and starts, finds and
//! wakes their actors.
use super::{Doubt, HeldTree, SessionDeps, SessionHandle, TreeState, lock};
use crate::{ActorState, StoreError, reach::read_back};
use enco_core::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// The trees this node holds whose Sessions have actors, by the root of each.
#[derive(Default)]
pub(crate) struct HeldTrees {
    held: Mutex<HashMap<SessionId, Arc<HeldTree>>>,
    /// Held by whoever begins or ends a hold, which takes a while, so one does at a time.
    changing: tokio::sync::Mutex<()>,
}

impl HeldTrees {
    /// The tree of `root`, if any of its Sessions has had an actor in this hold.
    fn get(&self, root: SessionId) -> Option<Arc<HeldTree>> {
        lock(&self.held).get(&root).cloned()
    }

    /// Every tree there is now.
    pub fn all(&self) -> Vec<Arc<HeldTree>> {
        lock(&self.held).values().cloned().collect()
    }

    /// The Session's actor, if it has one now.
    pub fn actor(&self, session: SessionId) -> Option<Arc<SessionHandle>> {
        lock(&self.held)
            .values()
            .find_map(|tree| tree.actor(session))
    }

    /// End every hold but those `now` has, each by the root of its tree, and forget it.
    async fn end_all_but(&self, now: &HashMap<SessionId, Epoch>) {
        let _changing = self.changing.lock().await;
        let held = lock(&self.held).clone();
        for (root, tree) in held {
            if now.get(&root) != Some(&tree.epoch) {
                // It stays in the table until its actors have ended, so a shutdown waits for them.
                tree.end().await;
                lock(&self.held).remove(&root);
            }
        }
    }
}

impl SessionDeps {
    /// Whether `session` needs an actor on this node: the node holds it, and its Log has not ended.
    fn needs_actor(&self, session: &SessionRecord) -> bool {
        session.binding.node == self.store.node().id && !session.log_ended
    }

    /// The tree of `session`, which this node holds, in the hold `session` was read in or a later
    /// one, begun here when it was not.
    pub async fn tree(&self, session: &SessionRecord) -> Result<Arc<HeldTree>, StoreError> {
        let (root, epoch) = (session.root, session.binding.epoch);
        let current = |tree: &Arc<HeldTree>| tree.epoch >= epoch;
        if let Some(tree) = self.trees.get(root).filter(current) {
            return Ok(tree);
        }
        let _changing = self.trees.changing.lock().await;
        match self.trees.get(root) {
            Some(tree) if current(&tree) => return Ok(tree),
            Some(earlier) => earlier.end().await,
            None => {}
        }
        let state = match self.was_leaving_for(root).await {
            Ok(None) => TreeState::Going,
            Ok(Some(to)) => TreeState::Paused(to),
            Err(error) => TreeState::InDoubt(Doubt(format!(
                "its root's Log does not tell whether the tree went to another node: {error}"
            ))),
        };
        let tree = HeldTree::new(epoch, state, self.shutdown.child_token());
        lock(&self.trees.held).insert(root, tree.clone());
        Ok(tree)
    }

    /// The node `root` was leaving for when Enco stopped, if the change of its tree's holder may
    /// have been handed over.
    ///
    /// Its tree then stays paused until it is known what came of it.
    async fn was_leaving_for(&self, root: SessionId) -> Result<Option<NodeRef>, StoreError> {
        let store = self.store.as_ref();
        // The Log of a tree that got here ends with its root leaving as well.
        if store.arrival(root).await?.is_some() {
            return Ok(None);
        }
        let row = store.committed_session(root).await?;
        let row = row.ok_or(StoreError::UnknownSession(root))?;
        let entries = read_back(store, root, unsettled_roam_reach).await?;
        let roam = unsettled_roam(&entries, &row.reference(), store.node().id);
        Ok(roam
            .filter(|roam| roam.command.is_some())
            .map(|roam| roam.to))
    }

    /// The Session's actor, started when it has none; none when the Session needs none here, and
    /// once the kernel is shutting down.
    async fn ensure_actor(
        self: &Arc<Self>,
        session: SessionRecord,
    ) -> Result<Option<Arc<SessionHandle>>, StoreError> {
        if !self.needs_actor(&session) {
            return Ok(None);
        }
        let tree = self.tree(&session).await?;
        Ok(tree.ensure_actor(session, self))
    }

    /// The actor of the Session with this ID, as [`SessionDeps::ensure_actor`] gives it; none when
    /// there is no such Session any more.
    ///
    /// A Session that was just created has a row and no actor yet: it gets one with its first
    /// input, or here when someone needs it before.
    pub async fn actor(
        self: &Arc<Self>,
        session: SessionId,
    ) -> Result<Option<Arc<SessionHandle>>, StoreError> {
        if let Some(actor) = self.trees.actor(session) {
            return Ok(Some(actor));
        }
        match self.store.session(session).await? {
            Some(session) => self.ensure_actor(session).await,
            None => Ok(None),
        }
    }

    /// Have the Session's actor, started when it has none, look at its Inbox.
    ///
    /// The actor decides from what waits there, whatever it is, as [`SessionHandle::wake`] says.
    /// What waits as the kernel shuts down is taken when the host next starts.
    pub async fn wake(self: &Arc<Self>, session: SessionId) -> Result<(), StoreError> {
        if let Some(actor) = self.actor(session).await? {
            actor.wake();
        }
        Ok(())
    }

    /// Have an actor for exactly the Sessions that need one here, and have each look at its Inbox.
    ///
    /// The actors of a tree that this node holds no more end, and so do those of one that was
    /// elsewhere in between, which gets new ones. It makes up for every wake that did not happen,
    /// before the kernel started or since: an actor woken with nothing to take goes back to
    /// waiting.
    pub async fn update_actors(self: &Arc<Self>) -> Result<(), StoreError> {
        let known = self.store.sessions().await?.into_iter();
        let needing: Vec<_> = known
            .map(|known| known.session)
            .filter(|session| self.needs_actor(session))
            .collect();
        let holds = needing
            .iter()
            .map(|session| (session.root, session.binding.epoch));
        self.trees.end_all_but(&holds.collect()).await;
        for session in needing {
            if let Some(actor) = self.ensure_actor(session).await? {
                actor.wake();
            }
        }
        Ok(())
    }

    /// Whether a Session under `root`, whose tree this node holds, is executing a Run now.
    pub fn descendants_running(&self, root: SessionId) -> bool {
        let tree = self.trees.get(root);
        let actors = tree.iter().flat_map(|tree| tree.actors());
        actors
            .into_iter()
            .any(|actor| actor.id != root && actor.running())
    }

    /// What the actor of `session`, which this node holds, is doing now.
    pub fn state(&self, session: &SessionRecord) -> ActorState {
        let tree = self.trees.get(session.root);
        let actor = tree.as_ref().and_then(|tree| tree.actor(session.id));
        if let Some(reason) = actor.as_ref().and_then(|actor| actor.stopped()) {
            ActorState::Stopped { reason }
        } else if actor.is_some_and(|actor| actor.running()) {
            ActorState::Running
        } else if let Some(to) = tree.and_then(|tree| tree.leaving_for()) {
            ActorState::Leaving { to: to.name }
        } else if let Some(position) = self.slots.position(session.id) {
            ActorState::Waiting { position }
        } else {
            ActorState::Idle
        }
    }
}
