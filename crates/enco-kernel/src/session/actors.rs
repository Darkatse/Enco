//! The one table of the actors running on this node: what starts them, finds them and forgets
//! them.
use super::{SessionDeps, SessionHandle, lock};
use crate::{Located, StoreError};
use enco_core::{SessionId, SessionRecord};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// The actors running on this node, by the Session each serves.
///
/// An actor that a failure stopped stays, and says why. One that ended with its Session's Log is
/// forgotten.
#[derive(Default)]
pub(crate) struct Actors(Mutex<HashMap<SessionId, Arc<SessionHandle>>>);

impl Actors {
    /// The Session's actor, if it has one now.
    pub fn get(&self, session: SessionId) -> Option<Arc<SessionHandle>> {
        lock(&self.0).get(&session).cloned()
    }

    /// Every actor there is now.
    pub fn all(&self) -> Vec<Arc<SessionHandle>> {
        lock(&self.0).values().cloned().collect()
    }

    pub(super) fn forget(&self, session: SessionId) {
        lock(&self.0).remove(&session);
    }
}

impl SessionDeps {
    /// Whether `session` needs an actor on this node: the node holds it, and its Log has not ended.
    fn needs_actor(&self, session: &SessionRecord) -> bool {
        session.binding.node == self.store.node().id && !session.log_ended
    }

    /// The Session's actor, started when it has none; none when the Session needs none here, and
    /// once the kernel is shutting down.
    fn ensure_actor(self: &Arc<Self>, session: SessionRecord) -> Option<Arc<SessionHandle>> {
        if !self.needs_actor(&session) {
            return None;
        }
        let mut actors = lock(&self.actors.0);
        // Asked under the lock, so a shutdown that takes the actors after it cancelled the token
        // takes every one of them.
        if self.shutdown.is_cancelled() {
            return None;
        }
        Some(
            actors
                .entry(session.id)
                .or_insert_with(|| SessionHandle::start(session, self.clone()))
                .clone(),
        )
    }

    /// The actor of the Session with this ID, as [`SessionDeps::ensure_actor`] gives it.
    ///
    /// A Session that was just created has a row and no actor yet: it gets one with its first
    /// input, or here when someone needs it before.
    pub async fn actor(
        self: &Arc<Self>,
        session: SessionId,
    ) -> Result<Option<Arc<SessionHandle>>, StoreError> {
        if let Some(actor) = self.actors.get(session) {
            return Ok(Some(actor));
        }
        let session = self
            .store
            .session(session)
            .await?
            .ok_or(StoreError::UnknownSession(session))?;
        Ok(self.ensure_actor(session))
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

    /// Have the actor of every Session that needs one here, started when it has none, look at its
    /// Inbox.
    ///
    /// It makes up for every wake that did not happen, before the kernel started or since: an
    /// actor woken with nothing to take goes back to waiting.
    pub async fn wake_all(self: &Arc<Self>) -> Result<(), StoreError> {
        let known = self.store.sessions().await?.into_iter();
        for actor in known
            .filter_map(Located::here)
            .filter_map(|session| self.ensure_actor(session))
        {
            actor.wake();
        }
        Ok(())
    }
}
