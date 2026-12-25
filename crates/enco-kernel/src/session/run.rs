//! A Run: what it holds while it goes on, what cancels it, and its Rounds one after another.
use super::*;

impl SessionActor {
    /// Go through a Run, holding a child's slot and the token that cancels the Run.
    ///
    /// A child waits for its slot first, and starts no Run when a halt or a backtrack arrives before
    /// it. The Rounds look at the Inbox themselves, so the Run also takes what arrived meanwhile.
    pub(super) async fn run(&mut self) -> Result<(), ActorStop> {
        let _permit = if self.session.parent.is_some() {
            let Some(permit) = self.child_permit().await? else {
                return Ok(());
            };
            Some(permit)
        } else {
            None
        };
        let token = self.deps.shutdown.child_token();
        *lock(&self.handle.run_cancel) = Some(token.clone());
        let result = self.run_until_superseded(token).await;
        *lock(&self.handle.run_cancel) = None;
        result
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
    /// It starts none when a halt or a backtrack waits, which the actor consumes between Runs.
    async fn rounds(&mut self, token: CancellationToken) -> Result<(), ActorStop> {
        loop {
            match self.at_boundary().await? {
                AtBoundary::StartRound(inputs) => self.round(&token, inputs).await?,
                AtBoundary::Consume(commands) => self.consume(commands).await?,
                AtBoundary::EndRun { run, end } => {
                    self.end_run(run, end).await?;
                    return Ok(());
                }
                AtBoundary::Supersede(_) | AtBoundary::Wait => return Ok(()),
            }
        }
    }
}

/// Wait until a wake finds a command that supersedes the inputs before it in the actor's Inbox.
///
/// The Run looks at its Inbox itself as it starts; a wake after that is kept until it is taken
/// here.
async fn superseded(deps: Arc<SessionDeps>, handle: Arc<SessionHandle>) -> Result<(), StoreError> {
    loop {
        handle.wake.notified().await;
        if deps.inputs_superseded(handle.id).await? {
            return Ok(());
        }
    }
}
