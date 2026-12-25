//! What a Session does at a Round boundary, decided in one place from its Log and its Inbox.
//!
//! The actor asks between Runs and the Run asks between Rounds; both only carry out the answer.
//! Recovery does not ask: a Run the process stopped in the middle of was interrupted, whatever
//! waits.
use super::*;
use crate::{open_run::OpenRun, transcript::backtracked_to_input};
use std::num::NonZeroU32;

/// What a Session does at a Round boundary, within a Run or between two.
pub(super) enum AtBoundary {
    /// End the open Run; whatever waits is taken after that.
    EndRun { run: RunId, end: RunEnd },
    /// Between Runs, consume a halt or a backtrack with everything before it, whose inputs are not
    /// answered.
    Supersede(Vec<Event>),
    /// Consume the commands that take effect here, on their own: the inputs stay as they were, and the
    /// next Round finds the commands applied.
    Consume(Vec<Event>),
    /// Start a Round that takes these inputs, in the open Run or as the first of a new one.
    StartRound(Vec<Event>),
    /// Between Runs, wait until something arrives.
    Wait,
}

impl AtBoundary {
    /// Decide from the end of the Log, what waits in the Inbox, in its order, and the most Rounds a
    /// Run may have now.
    fn decide(entries: &[Entry], pending: Vec<Event>, max_rounds: NonZeroU32) -> Self {
        match OpenRun::find(entries) {
            Some(run) => Self::within_run(&run, pending, max_rounds),
            None => Self::between_runs(entries, pending),
        }
    }

    fn within_run(run: &OpenRun, pending: Vec<Event>, max_rounds: NonZeroU32) -> Self {
        if let Some(end) = ending(run, &pending, max_rounds) {
            return Self::EndRun { run: run.id, end };
        }
        let (mut commands, inputs) = commands_and_inputs(pending);
        // One acting on the conversation waits until the Run has ended.
        commands.retain(|command| command.body.command_on() == Some(CommandOn::Session));
        if commands.is_empty() {
            Self::StartRound(inputs)
        } else {
            Self::Consume(commands)
        }
    }

    fn between_runs(entries: &[Entry], mut pending: Vec<Event>) -> Self {
        let superseding = |event: &Event| event.body.supersedes_inputs();
        if let Some(last) = pending.iter().rposition(superseding) {
            pending.truncate(last + 1);
            return Self::Supersede(pending);
        }
        let (commands, inputs) = commands_and_inputs(pending);
        if !commands.is_empty() {
            Self::Consume(commands)
        } else if inputs.is_empty() && !backtracked_to_input(entries) {
            Self::Wait
        } else {
            Self::StartRound(inputs)
        }
    }
}

/// How `run` ends at this boundary; none when it goes on.
fn ending(run: &OpenRun, pending: &[Event], max_rounds: NonZeroU32) -> Option<RunEnd> {
    // The latest command that stops the Run says how it ends, whatever its Rounds came to.
    let stopped = pending
        .iter()
        .rev()
        .find_map(|event| event.body.stops_run_as());
    if stopped.is_some() {
        return stopped;
    }
    let spent = run.rounds >= max_rounds.get() as usize;
    match run.latest_round.end {
        // Only an input keeps a Run that answered going; a command starts no Round.
        Some(RoundEnd::Replied | RoundEnd::ReplySkipped)
            if pending.iter().all(|event| event.body.is_command()) =>
        {
            Some(RunEnd::Completed)
        }
        Some(RoundEnd::Replied | RoundEnd::ReplySkipped | RoundEnd::ToolsSettled) => {
            spent.then_some(RunEnd::BudgetExhausted)
        }
        // A failure on the normal path gets the next Round in safe mode, if one remains.
        Some(RoundEnd::Failed { failure, .. }) => {
            (run.latest_round.safe_mode || spent).then(|| RunEnd::Failed {
                failure: failure.clone(),
            })
        }
        Some(RoundEnd::Cancelled) => Some(RunEnd::Cancelled),
        // A Round without an end was cut off.
        Some(RoundEnd::Interrupted) | None => Some(RunEnd::Interrupted),
    }
}

fn commands_and_inputs(pending: Vec<Event>) -> (Vec<Event>, Vec<Event>) {
    pending
        .into_iter()
        .partition(|event| event.body.is_command())
}

impl SessionActor {
    /// What to do at the boundary where the Log ends, with what waits in the Inbox now.
    pub(super) async fn at_boundary(&self) -> Result<AtBoundary, StoreError> {
        let pending = self.deps.store.pending(self.session.id).await?;
        let max_rounds = self.deps.registry.view().config.kernel.max_rounds_per_run;
        Ok(AtBoundary::decide(self.tail.entries(), pending, max_rounds))
    }

    /// Record that the Session took `events` from its Inbox outside a Round.
    pub(super) async fn consume(&mut self, events: Vec<Event>) -> Result<(), StoreError> {
        let consumed = events
            .into_iter()
            .map(|event| EntryBody::EventConsumed { event })
            .collect();
        self.commit(consumed, None).await
    }

    /// Record how the open Run ended.
    pub(super) async fn end_run(&mut self, run: RunId, end: RunEnd) -> Result<(), StoreError> {
        self.commit(vec![EntryBody::RunEnded { run, end }], None)
            .await
    }
}
