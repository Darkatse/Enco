//! A root leaving for another node with its tree, a step at a time.
//!
//! The tree pauses, the root records that it leaves, the other node gets all there is of the tree
//! and says that it can hold it, and the holder of the tree changes.
//!
//! The tree goes on here only once it is certain that it did not leave, so no two nodes ever start
//! a Round in it.
use super::{run::superseded, *};
use crate::HolderChangeOutcome;

/// What came of a root that was to leave.
enum Departure {
    /// This hold of the tree has ended, or the kernel shuts down: nothing more is done in it here.
    HoldEnded,
    /// The tree is still here: a halt or a backtrack that waits supersedes the roam.
    Superseded,
    /// The tree is still here, for this reason.
    Failed(RoamFailure),
}

/// The roam that `session`, which the node `holder` holds, is to carry out by the end of its Log,
/// `entries`; none unless it is a root.
pub(super) fn unsettled_roam_of(
    session: &SessionRecord,
    entries: &[Entry],
    holder: NodeId,
) -> Option<UnsettledRoam> {
    let is_root = session.parent.is_none();
    is_root
        .then(|| unsettled_roam(entries, &session.reference(), holder))
        .flatten()
}

impl SessionActor {
    /// The roam this Session is to carry out, by the end of its Log; none unless it is a root.
    pub(crate) fn unsettled_roam(&self) -> Option<UnsettledRoam> {
        let here = self.deps.store.node().id;
        unsettled_roam_of(&self.session, self.tail.entries(), here)
    }

    /// Carry out `roam`, or record why the tree is still here and have it go on.
    ///
    /// A failure of the store stops the root, and [`HeldTree::root_failed`] says what becomes of
    /// the tree.
    pub(super) async fn roam(&mut self, roam: UnsettledRoam) -> Result<(), ActorStop> {
        match self.leave(&roam).await? {
            Departure::HoldEnded => return Ok(()),
            Departure::Superseded => {}
            Departure::Failed(failure) => {
                let failed = self.roam_failed(roam, failure);
                self.commit(vec![failed], None).await?;
            }
        }
        self.tree.resume();
        Ok(())
    }

    /// Pause the tree and take it to where `roam` leads, unless something stands in the way.
    ///
    /// That is asked before the tree pauses, so that it does not pause for nothing.
    ///
    /// Until the change of holder is handed over, a command that supersedes the inputs before it
    /// supersedes the roam as well. After that the tree stays paused until it is certain what came
    /// of it.
    async fn leave(&mut self, roam: &UnsettledRoam) -> Result<Departure, ActorStop> {
        let (root, to) = (self.session.id, roam.to.id);
        let (tree, store) = (self.tree.clone(), self.deps.store.clone());
        let obstacle = store.roam_obstacle(root, to);
        let Some(obstacle) = tree.stop.run_until_cancelled(obstacle).await else {
            return Ok(Departure::HoldEnded);
        };
        if let Some(obstacle) = obstacle? {
            return Ok(Departure::Failed(obstacle.into()));
        }
        let mut superseded = std::pin::pin!(superseded(self.deps.clone(), self.handle.clone()));
        tokio::select! {
            () = tree.pause(roam.to.clone()) => {}
            waits = &mut superseded => return Ok(waits.map(|()| Departure::Superseded)?),
            () = tree.stop.cancelled() => return Ok(Departure::HoldEnded),
        }
        let command = CommandId::new();
        let started = EntryBody::RoamStarted {
            to: roam.to.clone(),
            by: roam.by.clone(),
            command,
        };
        self.commit(vec![started], None).await?;
        tokio::select! {
            unprepared = store.prepare_holder(root, to) => if let Some(failure) = unprepared? {
                return Ok(Departure::Failed(failure));
            },
            waits = &mut superseded => return Ok(waits.map(|()| Departure::Superseded)?),
            () = tree.stop.cancelled() => return Ok(Departure::HoldEnded),
        }
        let cause = HolderChangeCause::Roam {
            by: roam.by.clone(),
        };
        let changed = store.change_holder(command, root, tree.epoch, to, cause);
        self.departure(changed).await
    }

    /// Settle `roam`, which Enco stopped in the middle of, and have the tree go on if it is still
    /// here.
    ///
    /// Returns the entry that says so, unless something supersedes the roam. While what came of it
    /// cannot be known, for the control plane is out of reach, this waits.
    pub(crate) async fn settle_interrupted_roam(
        &self,
        roam: UnsettledRoam,
    ) -> Result<Option<EntryBody>, ActorStop> {
        if let Some(command) = roam.command {
            let withdrawn = self.deps.store.withdraw_holder_change(command);
            let departure = self.departure(withdrawn).await?;
            if let Departure::HoldEnded = departure {
                return Ok(None);
            }
            self.tree.resume();
            if let Departure::Superseded = departure {
                return Ok(None);
            }
        }
        // Whatever kept the change from being made, the tree would have left without the restart.
        Ok(Some(self.roam_failed(roam, RoamFailure::Restarted)))
    }

    /// What `change`, the outcome of a change of holder once it is certain, says of the tree.
    async fn departure(
        &self,
        change: impl Future<Output = Result<HolderChangeOutcome, StoreError>>,
    ) -> Result<Departure, ActorStop> {
        let Some(outcome) = self.tree.stop.run_until_cancelled(change).await else {
            return Ok(Departure::HoldEnded);
        };
        Ok(match outcome? {
            HolderChangeOutcome::HoldEnded => Departure::HoldEnded,
            // The halt that the archive brings waits for the root.
            HolderChangeOutcome::RootArchived => Departure::Superseded,
            HolderChangeOutcome::Unchanged(failure) => Departure::Failed(failure),
        })
    }

    /// The entry that says that the tree is still here, for the reason `failure`.
    fn roam_failed(&self, roam: UnsettledRoam, failure: RoamFailure) -> EntryBody {
        EntryBody::RoamFailed {
            from: self.deps.store.node(),
            to: roam.to,
            by: roam.by,
            failure,
        }
    }
}
