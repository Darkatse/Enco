//! What a Session does at a Round boundary, decided in one place from its Log, its Inbox and
//! whether its tree is about to pause.
//!
//! The actor asks between Runs and the Run asks between Rounds; both only carry out the answer. An
//! actor that starts does not ask what to do about a Run that was cut off: it was interrupted,
//! whatever waits.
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
    /// Consume the commands that take effect here, on their own: the inputs stay as they were, and
    /// the next Round finds the commands applied.
    Consume(Vec<Event>),
    /// Leave for another node with the whole tree, as the root was asked to or decided itself. What
    /// waits is taken there.
    Roam(UnsettledRoam),
    /// Start a Round that takes these inputs, in the open Run or as the first of a new one.
    StartRound(Vec<Event>),
    /// Wait until something arrives, or until the tree goes on.
    Wait,
}

impl AtBoundary {
    /// Decide from the end of the Log, what waits in the Inbox, in its order, and the most Rounds a
    /// Run may have now.
    ///
    /// `roam` is what the root is to carry out, and `pausing` says that it is leaving.
    ///
    /// The root leaves only once everything else is done that is done at a boundary. While it waits
    /// for the rest of its tree, that is all the others do: a Session above may be waiting for one
    /// below to stop.
    fn decide(
        entries: &[Entry],
        pending: Vec<Event>,
        max_rounds: NonZeroU32,
        roam: Option<UnsettledRoam>,
        pausing: bool,
    ) -> Self {
        let does = match OpenRun::find(entries) {
            Some(run) => Self::within_run(&run, pending, max_rounds),
            None => Self::between_runs(entries, pending),
        };
        match (does, roam) {
            (Self::StartRound(_) | Self::Wait, Some(roam)) => Self::Roam(roam),
            (Self::StartRound(_), None) if pausing => Self::Wait,
            (does, _) => does,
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

/// Whether an input among `waiting`, in their order, has the Session start a Run once the commands
/// before it have taken effect: one that none of them supersedes.
pub(crate) fn has_it_go_on(waiting: &[Event]) -> bool {
    let latest_first = waiting.iter().rev();
    let mut stand = latest_first.take_while(|event| !event.body.supersedes_inputs());
    stand.any(|event| !event.body.is_command())
}

/// Whether `session`, which another node holds, would do anything next where it goes on: by its Log
/// as this node has it, and what waits for it here.
pub(crate) async fn would_act(
    deps: &SessionDeps,
    session: &SessionRecord,
) -> Result<bool, StoreError> {
    let store = deps.store.as_ref();
    let tail = LogTail::read(store, session.id).await?;
    let pending = store.pending(session.id).await?;
    let max_rounds = deps.registry.view().config.kernel.max_rounds_per_run;
    let roam = unsettled_roam_of(session, tail.entries(), session.binding.node);
    let does = AtBoundary::decide(tail.entries(), pending, max_rounds, roam, false);
    Ok(!matches!(does, AtBoundary::Wait))
}

impl SessionActor {
    /// What to do at the boundary where the Log ends, with what waits in the Inbox now, and what
    /// keeps the tree from pausing while it is done.
    ///
    /// In a paused tree nothing is done, so there is nothing to hold. Fails in one that is in
    /// doubt.
    pub(super) async fn at_boundary(&self) -> Result<(AtBoundary, Option<Working>), ActorStop> {
        // Begun before it is decided, so the tree does not pause in between.
        let Some(working) = self.tree.try_begin()? else {
            return Ok((AtBoundary::Wait, None));
        };
        let pending = self.deps.store.pending(self.session.id).await?;
        let max_rounds = self.deps.registry.view().config.kernel.max_rounds_per_run;
        let pausing = self.tree.leaving_for().is_some();
        let roam = self.unsettled_roam();
        let does = AtBoundary::decide(self.tail.entries(), pending, max_rounds, roam, pausing);
        Ok((does, Some(working)))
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
