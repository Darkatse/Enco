//! A tree of Sessions this node holds, for as long as this hold of it lasts: its actors, and
//! whether it stands still because its root is leaving.
use super::{SessionDeps, SessionHandle, lock};
use enco_core::{Epoch, NodeRef, SessionId, SessionRecord};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// A tree this node holds, in one hold of it.
///
/// The next hold is another value, with actors of its own: one that went on from an earlier hold
/// would not know that the tree was elsewhere in between.
pub(crate) struct HeldTree {
    /// Which hold of the tree this is.
    pub epoch: Epoch,
    /// Cancelled once this hold ended, or the kernel shuts down.
    ///
    /// Whatever an actor of the tree waits for, it waits for this as well, and then ends.
    pub stop: CancellationToken,
    /// The actors, by the Session each serves.
    ///
    /// One that a failure stopped stays, and says why. One that ended with its Session's Log is
    /// forgotten.
    actors: Mutex<HashMap<SessionId, Arc<SessionHandle>>>,
    activity: watch::Sender<Activity>,
}

/// What goes on in a tree.
struct Activity {
    state: TreeState,
    /// How many things are being done that may write to the tree, besides the root leaving.
    working: usize,
}

/// Whether anything may be done in a tree.
pub(crate) enum TreeState {
    /// Its Sessions go on.
    Going,
    /// Its root is leaving for this node: no Round starts, and it pauses once nothing is being
    /// done.
    Pausing(NodeRef),
    /// Nothing is done in it, but for its root leaving for this node.
    Paused(NodeRef),
    /// Nothing is done in it any more in this hold: no one here can tell whether its root left, and
    /// another node may be going on with it.
    InDoubt(Doubt),
}

/// Why no one here can tell whether the root of a tree left.
#[derive(Clone)]
pub(crate) struct Doubt(pub String);

/// Why nothing was begun in a tree.
pub(crate) enum NotBegun {
    /// This hold of it ended, or the kernel shuts down.
    HoldEnded,
    /// No one here can tell whether its root left.
    InDoubt(Doubt),
}

/// Something being done that may write to a tree, until this is dropped: the tree does not pause
/// before that.
pub(crate) struct Working(Arc<HeldTree>);

impl Drop for Working {
    fn drop(&mut self) {
        self.0
            .activity
            .send_modify(|activity| activity.working -= 1);
    }
}

impl HeldTree {
    /// The tree in its hold `epoch`, as `state` says it stands and without actors yet, until
    /// `stop`.
    pub fn new(epoch: Epoch, state: TreeState, stop: CancellationToken) -> Arc<Self> {
        Arc::new(Self {
            epoch,
            stop,
            actors: Mutex::default(),
            activity: watch::Sender::new(Activity { state, working: 0 }),
        })
    }

    /// The actor of `session`, if it has one now.
    pub fn actor(&self, session: SessionId) -> Option<Arc<SessionHandle>> {
        lock(&self.actors).get(&session).cloned()
    }

    /// Every actor there is now.
    pub fn actors(&self) -> Vec<Arc<SessionHandle>> {
        lock(&self.actors).values().cloned().collect()
    }

    /// The actor of `session`, started when it has none; none once this hold ended.
    pub fn ensure_actor(
        self: &Arc<Self>,
        session: SessionRecord,
        deps: &Arc<SessionDeps>,
    ) -> Option<Arc<SessionHandle>> {
        let mut actors = lock(&self.actors);
        // Asked under the lock, so whoever takes the actors after it cancelled the token takes
        // every one of them.
        if self.stop.is_cancelled() {
            return None;
        }
        let start = || SessionHandle::start(session.clone(), self.clone(), deps.clone());
        Some(actors.entry(session.id).or_insert_with(start).clone())
    }

    pub(super) fn forget(&self, session: SessionId) {
        lock(&self.actors).remove(&session);
    }

    /// End this hold here, and wait until its actors have ended.
    pub async fn end(&self) {
        self.stop.cancel();
        for actor in self.actors() {
            actor.ended.cancelled().await;
        }
    }

    /// Begin something that may write to the tree, once the tree is not paused.
    pub async fn begin(self: &Arc<Self>) -> Result<Working, NotBegun> {
        let mut activity = self.activity.subscribe();
        loop {
            if self.stop.is_cancelled() {
                return Err(NotBegun::HoldEnded);
            }
            activity.mark_unchanged();
            if let Some(working) = self.try_begin().map_err(NotBegun::InDoubt)? {
                return Ok(working);
            }
            // The sender is this tree's own, so only a change or the end of the hold ends the wait.
            let _ = self.stop.run_until_cancelled(activity.changed()).await;
        }
    }

    /// As [`HeldTree::begin`], but none while the tree is paused.
    ///
    /// It begins in a hold that has ended, too: a Run that is cancelled then writes how it ended.
    pub fn try_begin(self: &Arc<Self>) -> Result<Option<Working>, Doubt> {
        let mut begun = Ok(None);
        self.activity
            .send_if_modified(|activity| match &activity.state {
                TreeState::Going | TreeState::Pausing(_) => {
                    activity.working += 1;
                    begun = Ok(Some(Working(self.clone())));
                    true
                }
                TreeState::Paused(_) => false,
                TreeState::InDoubt(doubt) => {
                    begun = Err(doubt.clone());
                    false
                }
            });
        begun
    }

    /// The node its root is leaving for; none when the root is not leaving.
    pub fn leaving_for(&self) -> Option<NodeRef> {
        match &self.activity.borrow().state {
            TreeState::Going | TreeState::InDoubt(_) => None,
            TreeState::Pausing(to) | TreeState::Paused(to) => Some(to.clone()),
        }
    }

    /// Start no Round in the tree from now on, as its root is leaving for `to`, and pause it once
    /// nothing is being done in it.
    pub async fn pause(&self, to: NodeRef) {
        self.activity
            .send_modify(|activity| activity.state = TreeState::Pausing(to.clone()));
        let mut activity = self.activity.subscribe();
        // The sender is this tree's own, so the wait ends only once nothing is being done.
        while !self.try_pause(&to) {
            let _ = activity.changed().await;
        }
    }

    /// Pause the tree if nothing is being done in it; whether it did.
    fn try_pause(&self, to: &NodeRef) -> bool {
        self.activity.send_if_modified(|activity| {
            let still = activity.working == 0;
            if still {
                activity.state = TreeState::Paused(to.clone());
            }
            still
        })
    }

    /// Have the tree go on, now that it is certain that its root did not leave.
    pub fn resume(&self) {
        self.set_state(TreeState::Going);
    }

    /// Say what becomes of the tree now that a failure stopped its root for `reason`.
    ///
    /// Only the root finds out what comes of its leaving. A tree that has paused for it is in doubt
    /// from here on; one that has not yet goes on, for nothing of the leaving was done.
    pub fn root_failed(&self, reason: &str) {
        let state = match &self.activity.borrow().state {
            TreeState::Going | TreeState::InDoubt(_) => return,
            TreeState::Pausing(_) => TreeState::Going,
            TreeState::Paused(to) => TreeState::InDoubt(Doubt(format!(
                "its root stopped as the tree was leaving for `{}`: {reason}",
                to.name
            ))),
        };
        self.set_state(state);
    }

    /// Have the tree be in `state`, and every actor look at what it may do now.
    fn set_state(&self, state: TreeState) {
        self.activity.send_modify(|activity| activity.state = state);
        for actor in self.actors() {
            actor.wake();
        }
    }
}
