//! A Run: what it holds while it goes on, what cancels it, and its Rounds one after another.
use super::*;
use crate::child_slots::ChildSlot;

impl SessionActor {
    /// Go through a Run, holding a child's slot and the token that cancels the Run.
    ///
    /// A child waits for its slot first, and starts no Run when something else is to be done before
    /// it has one. The Rounds look at the Inbox themselves, so the Run also takes what arrived
    /// meanwhile.
    pub(super) async fn run(&mut self) -> Result<(), ActorStop> {
        let _slot = if self.session.parent.is_some() {
            let Some(slot) = self.wait_for_slot().await? else {
                return Ok(());
            };
            Some(slot)
        } else {
            None
        };
        let token = self.tree.stop.child_token();
        *lock(&self.handle.run_cancel) = Some(token.clone());
        let result = self.run_until_superseded(token).await;
        *lock(&self.handle.run_cancel) = None;
        result
    }

    /// Wait for a child's slot, in the order the children came.
    ///
    /// The child waits as long as a Run is what comes next for it, which it looks at again whenever
    /// it is woken. Anything else is done without a slot: the child then gives up its place, and
    /// this returns none.
    async fn wait_for_slot(&self) -> Result<Option<ChildSlot>, ActorStop> {
        let waiting = self.deps.slots.queue(self.session.id);
        let mut views = self.deps.registry.subscribe();
        loop {
            let changed = self.deps.slots.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let wake = self.handle.wake.notified();
            tokio::pin!(wake);
            wake.as_mut().enable();
            if self.tree.stop.is_cancelled() {
                return Ok(None);
            }
            let (does, _) = self.at_boundary().await?;
            match does {
                AtBoundary::StartRound(_) | AtBoundary::Consume(_) => {}
                AtBoundary::EndRun { .. }
                | AtBoundary::Supersede(_)
                | AtBoundary::Roam(_)
                | AtBoundary::Wait => return Ok(None),
            }
            let limit = self
                .deps
                .registry
                .view()
                .config
                .kernel
                .max_concurrent_children
                .get();
            if let Some(slot) = waiting.admit(limit) {
                return Ok(Some(slot));
            }
            tokio::select! {
                () = &mut changed => {},
                () = &mut wake => {},
                result = views.changed() => result.map_err(|error| KernelError::TaskFailed(error.to_string()))?,
                () = self.tree.stop.cancelled() => return Ok(None),
            }
        }
    }

    /// Execute a Run, and cancel it once a command that supersedes the inputs before it waits.
    ///
    /// The Inbox decides this, not whoever wrote the command: one the actor has taken is no longer
    /// there, so it never stops a later Run.
    async fn run_until_superseded(&mut self, token: CancellationToken) -> Result<(), ActorStop> {
        let superseded = superseded(self.deps.clone(), self.handle.clone());
        let mut run = std::pin::pin!(self.rounds(token.clone()));
        tokio::select! {
            result = &mut run => result,
            // A read that fails stops the actor, once the Run has settled its work too.
            superseded = superseded => {
                token.cancel();
                run.await?;
                superseded.map_err(ActorStop::from)
            }
        }
    }

    /// Do the Rounds of the open Run, or of a new one when none is open, until the Run has ended.
    ///
    /// It starts none when a halt or a backtrack waits, which the actor consumes between Runs, and
    /// none while the tree is leaving or about to: the Run stays open, and goes on where the tree
    /// then is.
    async fn rounds(&mut self, token: CancellationToken) -> Result<(), ActorStop> {
        loop {
            let (does, _working) = self.at_boundary().await?;
            match does {
                AtBoundary::StartRound(inputs) => self.round(&token, inputs).await?,
                AtBoundary::Consume(commands) => self.consume(commands).await?,
                AtBoundary::EndRun { run, end } => {
                    self.end_run(run, end).await?;
                    return Ok(());
                }
                AtBoundary::Supersede(_) | AtBoundary::Roam(_) | AtBoundary::Wait => return Ok(()),
            }
        }
    }
}

/// Wait until a wake finds a command that supersedes the inputs before it in the actor's Inbox.
///
/// Whoever waits looked at the Inbox before; a wake after that is kept until it is taken here.
pub(super) async fn superseded(
    deps: Arc<SessionDeps>,
    handle: Arc<SessionHandle>,
) -> Result<(), StoreError> {
    loop {
        handle.wake.notified().await;
        let pending = deps.store.pending(handle.id).await?;
        if pending.iter().any(|event| event.body.supersedes_inputs()) {
            return Ok(());
        }
    }
}
