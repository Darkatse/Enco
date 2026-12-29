//! Following Sessions: which ones, their Logs projected for views and epilogues, and the child
//! Sessions found in them.
//!
//! A Session whose Log has ended, or that is no more, is let go of.
use super::*;
use crate::limits::CHANNEL_ACTIVITY_LINE_CHARS;
use enco_kernel::{
    ChannelActivity, ChannelActivityEpilogue, ChannelToolActivity, ChannelToolState, one_line,
    required_arguments,
};
use serde_json::Map;
use std::collections::{HashMap, hash_map::Entry as PlanEntry};

/// What the connection knows of one followed Session from its Log.
#[derive(Default)]
pub(super) struct Observation {
    /// How far the Log was read, and where replies go there.
    pub cursor: Cursor,
    /// Set for a Session found as a child in its parent's Log.
    pub child_of: Option<ChildOf>,
    /// Why nothing more comes from the Log to show or to deliver; none while more may.
    pub over: Option<Over>,
    pub runs: BTreeMap<RunId, ObservedRun>,
    current: Option<RunId>,
}
/// Why nothing more comes from a Session's Log.
#[derive(Clone, Copy)]
pub(super) enum Over {
    /// It ended with the entry at this position.
    Ended(LogPos),
    /// This node has no such Session: another took the tree over from before it was created, or the
    /// copy of the tree here does not go as far yet.
    Gone,
}
/// The parent a child Session works for, and the child's full name.
pub(super) struct ChildOf {
    pub parent: SessionId,
    pub name: SessionName,
}

pub(super) struct ObservedRun {
    pub id: RunId,
    pub started: DateTime<Utc>,
    pub ended: Option<(LogPos, ChannelActivityEpilogue)>,
    reply_attempt: Option<AttemptId>,
    pending_excerpt: String,
    rounds: u32,
    unsent: bool,
    excerpt: String,
    plan: Option<ContentHash>,
    proposed: BTreeMap<CallId, Map<String, Value>>,
    tools: Vec<ObservedTool>,
}
struct ObservedTool {
    call: CallId,
    activity: ChannelToolActivity,
    arguments: Option<(ContentHash, Map<String, Value>)>,
}

impl Connection {
    /// Read on in the Logs that `change` names, of the Sessions this connection delivers for.
    ///
    /// Those are found by their Logs. The connection need not have given them an input itself: a
    /// node that was apart from this one may have, and the input comes here with the Session's
    /// tree, whenever that does.
    pub(super) async fn logs_changed(&mut self, change: SessionChange) -> Result<(), ChannelError> {
        let changed: Vec<_> = match change {
            SessionChange::One(session) if self.state.followed.contains_key(&session) => {
                vec![session]
            }
            SessionChange::One(_) => self.follow_new(change).await?,
            SessionChange::Any => {
                self.follow_new(change).await?;
                self.state.followed.keys().copied().collect()
            }
        };
        for session in changed {
            self.observe(session).await?;
        }
        Ok(())
    }

    /// Deliver from now on for the Sessions that `among` names, too, as far as they are to be
    /// followed; return those that were not before.
    async fn follow_new(&mut self, among: SessionChange) -> Result<Vec<SessionId>, ChannelError> {
        let mut new = self.store.sessions_to_follow(&self.account, among).await?;
        new.retain(|session| !self.state.followed.contains_key(session));
        if !new.is_empty() {
            self.follow(&new).await?;
        }
        Ok(new)
    }

    /// Deliver for `sessions`, too, from the beginning of their Logs.
    async fn follow(&mut self, sessions: &[SessionId]) -> Result<(), ChannelError> {
        let mut state = self.state.clone();
        for session in sessions {
            state.followed.insert(*session, Cursor::default());
        }
        self.commit(state, None).await
    }

    /// Read what `session`'s Log got since it was last read, and the Logs of the children it names,
    /// for what to show.
    ///
    /// What they hold to deliver is read by the next [`Connection::next_delivery`]. Of a Session
    /// that this node does not have, nothing is shown any more.
    pub(super) async fn observe(&mut self, session: SessionId) -> Result<(), ChannelError> {
        let mut pending = std::collections::VecDeque::from([session]);
        while let Some(session) = pending.pop_front() {
            self.dirty.insert(session);
            let observation = self.observations.entry(session).or_default();
            let restoring = observation.cursor.processed.is_none();
            let mut children = Vec::new();
            let Some(entries) = observation.cursor.read_on(&self.kernel, session).await? else {
                observation.over = Some(Over::Gone);
                observation.runs.clear();
                continue;
            };
            for entry in entries {
                if let EntryBody::ToolCallSettled {
                    result:
                        StoredOutcome {
                            outcome: Settlement::Ok,
                            ..
                        },
                    action: Some(CallAction::Delegated(delegated)),
                    ..
                } = &entry.body
                {
                    children.push(delegated.target.session());
                }
                observation.apply(entry);
            }
            // Runs already projected before a restart need no new view without a saved card.
            let delivered = self.state.delivered_through(session);
            if restoring {
                observation.runs.retain(|id, run| {
                    run.ended
                        .as_ref()
                        .is_none_or(|(pos, _)| Some(*pos) > delivered)
                        || self.state.activity.contains_key(id)
                });
            }
            for child in children {
                if !self.state.followed.contains_key(&child.id) {
                    // One that is archived or gone is not shown any more. If it still has something
                    // to deliver here, it took an input from this account and is found by that.
                    let known = unless_gone(self.kernel.session(child.id).await)?;
                    if known.is_none_or(|child| child.archived_at.is_some()) {
                        continue;
                    }
                    self.follow(&[child.id]).await?;
                }
                self.observations.entry(child.id).or_default().child_of = Some(ChildOf {
                    parent: session,
                    name: child.name,
                });
                pending.push_back(child.id);
            }
        }
        Ok(())
    }

    /// Whether `session` has no Run left to show, no card left to end and no reply left to deliver
    /// here.
    pub(super) fn finished(&self, session: SessionId) -> bool {
        self.observations
            .get(&session)
            .is_some_and(|observation| observation.runs.is_empty())
            && !self
                .state
                .activity
                .values()
                .any(|card| card.session == session)
            && !self.dirty.contains(&session)
            && self
                .in_flight
                .as_ref()
                .is_none_or(|flight| flight.delivery.session != session)
    }

    /// Let go of the Sessions finished here from whose Logs nothing more comes, once any
    /// conversation opened for them is put away.
    ///
    /// One still bound to them is closed first (`conversation_requests`); one the owner bound
    /// elsewhere stays theirs.
    pub(super) async fn retire(&mut self) -> Result<(), ChannelError> {
        let retiring: Vec<_> = self
            .observations
            .iter()
            .filter_map(|(session, observation)| Some((*session, observation.over?)))
            .filter(|(session, _)| {
                !self.views.conversation_busy.contains(session)
                    && self.finished(*session)
                    && !matches!(
                        self.state.children.get(session),
                        Some(Appearance::Shown(target)) if self.state.routes.get(target) == Some(session)
                    )
            })
            .collect();
        for (session, over) in retiring {
            let mut state = self.state.clone();
            state.children.remove(&session);
            state.followed.remove(&session);
            let handled = match over {
                Over::Ended(end) => Some(Handled::Session { id: session, end }),
                // It may still come here, with something to deliver.
                Over::Gone => None,
            };
            self.commit(state, handled).await?;
            self.observations.remove(&session);
        }
        Ok(())
    }
}

impl Observation {
    fn apply(&mut self, entry: enco_core::Entry) {
        self.cursor.processed = Some(entry.pos);
        self.over = entry.body.ends_log().then_some(Over::Ended(entry.pos));
        if entry.body.taken_over_at().is_some() {
            // One whose end the Log does not have goes no further than here.
            for run in self.runs.values_mut().filter(|run| run.ended.is_none()) {
                run.end(entry.pos, entry.at, RunEnd::Interrupted);
            }
        }
        match entry.body {
            EntryBody::EventConsumed { event } => {
                if let Some(destination) = event.reply_destination() {
                    self.cursor.destination = Some(destination);
                }
            }
            EntryBody::RunStarted { run } => {
                self.current = Some(run);
                self.runs.insert(
                    run,
                    ObservedRun {
                        id: run,
                        started: entry.at,
                        ended: None,
                        reply_attempt: None,
                        pending_excerpt: String::new(),
                        rounds: 0,
                        unsent: false,
                        excerpt: String::new(),
                        plan: None,
                        proposed: BTreeMap::new(),
                        tools: Vec::new(),
                    },
                );
            }
            EntryBody::RunEnded { run, end } => {
                if let Some(run) = self.runs.get_mut(&run) {
                    run.end(entry.pos, entry.at, end);
                }
            }
            _ => {
                if let Some(run) = self.current.and_then(|id| self.runs.get_mut(&id)) {
                    run.apply(entry);
                }
            }
        }
    }
}

impl ObservedRun {
    fn apply(&mut self, entry: enco_core::Entry) {
        match entry.body {
            EntryBody::AttemptStarted {
                purpose,
                attempt,
                plan,
                ..
            } => {
                self.reply_attempt = (purpose == AttemptPurpose::Reply).then_some(attempt);
                if purpose == AttemptPurpose::Reply {
                    self.plan = Some(plan);
                    self.pending_excerpt.clear();
                }
            }
            EntryBody::AttemptSettled {
                attempt,
                result: AttemptResult::Completed { message, .. },
                ..
            } if self.reply_attempt == Some(attempt) => {
                let texts = message.parts.iter().filter_map(|part| match part {
                    Part::Text { text } => Some(text.as_str()),
                    _ => None,
                });
                let mut lines = texts.flat_map(str::lines);
                let first = lines.find(|line| !line.trim().is_empty());
                self.pending_excerpt = one_line(first, CHANNEL_ACTIVITY_LINE_CHARS);
                self.proposed = message
                    .tool_calls()
                    .filter_map(|call| match Arguments::parse(&call.arguments) {
                        Arguments::Object(arguments) => Some((call.id, arguments)),
                        Arguments::Invalid { .. } => None,
                    })
                    .collect();
            }
            EntryBody::RoundStarted { .. } => {
                self.rounds += 1;
                self.reply_attempt = None;
                self.pending_excerpt.clear();
            }
            EntryBody::RoundEnded { end, .. } => {
                if matches!(end, RoundEnd::Replied | RoundEnd::ReplySkipped) {
                    self.unsent = end == RoundEnd::ReplySkipped;
                    self.excerpt = std::mem::take(&mut self.pending_excerpt);
                }
            }
            EntryBody::ToolCallStarted {
                call,
                tool,
                executor,
                ..
            } => {
                let arguments = self.plan.zip(self.proposed.remove(&call));
                self.tools.push(ObservedTool {
                    call,
                    arguments,
                    activity: ChannelToolActivity {
                        name: tool,
                        node: match executor {
                            Executor::Remote { node } => Some(node.name),
                            Executor::Local { .. } => None,
                        },
                        state: ChannelToolState::Running,
                        argument: String::new(),
                    },
                });
                let excess = self
                    .tools
                    .len()
                    .saturating_sub(crate::limits::CHANNEL_ACTIVITY_TOOLS);
                self.tools.drain(..excess);
            }
            EntryBody::ToolCallSettled {
                call,
                result: StoredOutcome { outcome, .. },
                ..
            } => {
                if let Some(tool) = self.tools.iter_mut().find(|tool| tool.call == call) {
                    tool.activity.state = match outcome {
                        Settlement::Ok => ChannelToolState::Ok,
                        Settlement::Failed { .. } => ChannelToolState::Failed,
                        Settlement::Unknown { .. } => ChannelToolState::Unknown,
                    };
                }
            }
            _ => {}
        }
    }

    /// Note that it ended as `end` says, at the entry at `pos`.
    fn end(&mut self, pos: LogPos, at: DateTime<Utc>, end: RunEnd) {
        let epilogue = ChannelActivityEpilogue {
            elapsed_seconds: elapsed(self.started, at),
            rounds: self.rounds,
            end,
            unsent: self.unsent,
            excerpt: self.excerpt.clone(),
        };
        self.ended = Some((pos, epilogue));
    }

    pub(super) async fn view(
        &mut self,
        kernel: &Kernel,
        plans: &mut HashMap<ContentHash, ContextPlan>,
        now: DateTime<Utc>,
    ) -> Result<ChannelActivity, ChannelError> {
        fill_arguments(kernel, plans, self).await?;
        Ok(ChannelActivity {
            elapsed_seconds: elapsed(self.started, now),
            tools: self
                .tools
                .iter()
                .map(|tool| tool.activity.clone())
                .collect(),
        })
    }
}

fn elapsed(start: DateTime<Utc>, end: DateTime<Utc>) -> u32 {
    u32::try_from((end - start).num_seconds().max(0)).unwrap_or(u32::MAX)
}

/// Fill in the argument that a view shows of each of the Run's tools, before the first view that
/// shows the tool; `plans` keeps each plan read once per refresh.
async fn fill_arguments(
    kernel: &Kernel,
    plans: &mut HashMap<ContentHash, ContextPlan>,
    run: &mut ObservedRun,
) -> Result<(), ChannelError> {
    for tool in &mut run.tools {
        let Some((hash, arguments)) = tool.arguments.take() else {
            continue;
        };
        let plan = match plans.entry(hash) {
            PlanEntry::Occupied(entry) => entry.into_mut(),
            PlanEntry::Vacant(entry) => entry.insert(kernel.plan(&hash).await?),
        };
        let given = required_arguments(plan, &tool.activity.name, &arguments);
        let first = given.first().map(AsRef::as_ref);
        tool.activity.argument = one_line(first, CHANNEL_ACTIVITY_LINE_CHARS);
    }
    Ok(())
}
