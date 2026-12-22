//! The one table of the actors running on this node: what starts them, finds them and forgets
//! them.
use super::{SessionDeps, SessionHandle, lock};
use crate::StoreError;
use enco_core::{SessionId, SessionRecord};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// The actors running on this node, by the Session each serves.
///
/// An actor that a failure stopped stays, and says why. One that ended because its Session is
/// archived is forgotten.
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
    /// The Session's actor, started when it has none; none once the kernel is shutting down.
    pub fn ensure_actor(self: &Arc<Self>, session: SessionRecord) -> Option<Arc<SessionHandle>> {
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

    /// The Session's actor, started when it has none and has something left to do.
    ///
    /// A Session needs an actor while it is unarchived, or while a halt waits for it. One archived
    /// that has taken its halt is done and gets none; nor does any Session once the kernel is
    /// shutting down.
    ///
    /// A Session may have a row and no actor yet: a root gets its row as this node applies the
    /// control plane, whether or not the request that created it still waits.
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
        // An archived Session gets no new halt, so one that does not wait now was taken.
        if session.archived_at.is_some() && !self.store.halt_waits(session.id).await? {
            return Ok(None);
        }
        Ok(self.ensure_actor(session))
    }

    /// Have the Session's actor, started when it has none, look at its Inbox.
    ///
    /// Whoever wrote something there does only this, whatever it wrote: the actor decides from
    /// what waits, as [`SessionHandle::wake`] says.
    ///
    /// Without one, as [`SessionDeps::actor`] says when that is, nothing is woken; what waits as
    /// the kernel shuts down is taken when the host next starts.
    pub async fn wake(self: &Arc<Self>, session: SessionId) -> Result<(), StoreError> {
        if let Some(actor) = self.actor(session).await? {
            actor.wake();
        }
        Ok(())
    }
}
