use super::context::Measured;
use crate::{open_run::OpenRun, round::RoundError, session::SessionActor, *};
use enco_core::*;
use std::collections::HashMap;

/// The endpoint a purpose uses now, and the code currently behind it.
pub(super) struct Choice<'p> {
    pub endpoint: &'p CompletionEndpoint,
    pub export: Export<dyn Provider>,
}

impl Choice<'_> {
    /// The combination this choice sends its requests to.
    pub fn combination(&self) -> Combination {
        Combination {
            settings: self.endpoint.endpoint.settings.clone(),
            provider: self.export.code,
        }
    }
}

/// One purpose's first usable candidate, or why none is usable, with the candidates passed over.
struct Pick<'p> {
    chosen: Result<Choice<'p>, Failure>,
    passed_over: Vec<PassedOver>,
}

/// Both purposes picked against one view, so the composer may need either.
pub(super) struct Selection<'p> {
    reply: Pick<'p>,
    compaction: Pick<'p>,
}

impl<'p> Selection<'p> {
    pub fn choose(&self, purpose: AttemptPurpose) -> Result<&Choice<'p>, RoundError> {
        let pick = match purpose {
            AttemptPurpose::Reply => &self.reply,
            AttemptPurpose::Compaction => &self.compaction,
        };
        pick.chosen
            .as_ref()
            .map_err(|failure| RoundError::Failed(failure.clone()))
    }
}

impl SessionActor {
    /// Pick both purposes against the latest view and what this Run's Log says of this node.
    pub(super) fn select<'p>(&self, profile: &'p Profile, safe_mode: bool) -> Selection<'p> {
        let view = self.deps.registry.view();
        let run = OpenRun::find(self.tail.entries());
        let entries = run.map(|run| run.entries_here()).unwrap_or_default();
        let pick = |endpoints, purpose| pick(endpoints, purpose, &view.exports, entries, safe_mode);
        Selection {
            reply: pick(&profile.reply, AttemptPurpose::Reply),
            compaction: pick(&profile.compaction, AttemptPurpose::Compaction),
        }
    }

    /// Each purpose's target, built from the facts of the combination serving it; the Round fails
    /// when no reply candidate is usable.
    ///
    /// The reply target carries the measurement only when its combination took it, and every
    /// target carries the latest plan its combination turned away in this Round that `transcript`
    /// still holds, whichever purpose that plan was for.
    pub(super) async fn targets(
        &self,
        selection: &Selection<'_>,
        measured: Option<&Measured>,
        transcript: &Transcript,
    ) -> Result<(ReplyTarget, Option<CompactionTarget>), RoundError> {
        let choice = selection.choose(AttemptPurpose::Reply)?;
        let combination = choice.combination();
        let reply = ReplyTarget {
            budget: choice.endpoint.budget,
            accepts: choice.endpoint.accepts.clone(),
            passed_over: selection.reply.passed_over.clone(),
            previous_usage: measured
                .filter(|measured| measured.combination == combination)
                .map(|measured| measured.usage.clone()),
            overflowed: self.overflowed(&combination, transcript).await?,
        };
        let compaction = match selection.choose(AttemptPurpose::Compaction) {
            Ok(choice) => Some(CompactionTarget {
                budget: choice.endpoint.budget,
                overflowed: self.overflowed(&choice.combination(), transcript).await?,
            }),
            Err(_) => None,
        };
        Ok((reply, compaction))
    }

    /// The latest plan `combination` turned away in this Round that `transcript` still holds; a
    /// new Round composes for the configured window again.
    ///
    /// A plan whose Log items a compaction has since summarized can no longer be measured against
    /// the conversation, so an earlier refusal stands in for it. The plans are read back from the
    /// store; one that cannot be read stops the Session, as any store failure does.
    async fn overflowed(
        &self,
        combination: &Combination,
        transcript: &Transcript,
    ) -> Result<Option<Overflowed>, RoundError> {
        let run = OpenRun::find(self.tail.entries());
        let round = run.map(|run| run.latest_round.entries).unwrap_or_default();
        for (plan, overflow) in combination.overflowed(round) {
            let plan = self.deps.store.plan(plan).await?;
            if crate::plan::held(&plan, transcript) {
                return Ok(Some(Overflowed {
                    plan,
                    overflow: overflow.clone(),
                }));
            }
        }
        Ok(None)
    }
}

/// The first candidate in effect on this node, in configured order, whose code resolves and
/// whose combination is not exhausted.
///
/// When none is usable, the latest recorded failure explains why, or else the last
/// unavailability; when the owner limits every candidate to other nodes, that does.
fn pick<'p>(
    endpoints: &'p Endpoints,
    purpose: AttemptPurpose,
    exports: &Exports,
    entries: &[Entry],
    safe_mode: bool,
) -> Pick<'p> {
    let mut passed_over = Vec::new();
    let mut latest: Option<(Option<LogPos>, Failure)> = None;
    for endpoint in exports.candidates(endpoints) {
        match assess(endpoint, purpose, exports, entries, safe_mode) {
            Ok(choice) => {
                return Pick {
                    chosen: Ok(choice),
                    passed_over,
                };
            }
            Err(failure) => {
                passed_over.push(PassedOver {
                    endpoint: endpoint.endpoint.name.clone(),
                    failure: failure.1.clone(),
                });
                if latest.as_ref().is_none_or(|(at, _)| failure.0 >= *at) {
                    latest = Some(failure);
                }
            }
        }
    }
    let failure = match latest {
        Some((_, failure)) => failure,
        None => exports.elsewhere(endpoints.iter().map(|candidate| &candidate.endpoint)),
    };
    Pick {
        chosen: Err(failure),
        passed_over,
    }
}

/// A candidate's current code, unless its combination is exhausted in this Run. A failure
/// carries the position of its record; a current unavailability has none.
fn assess<'p>(
    endpoint: &'p CompletionEndpoint,
    purpose: AttemptPurpose,
    exports: &Exports,
    entries: &[Entry],
    safe_mode: bool,
) -> Result<Choice<'p>, (Option<LogPos>, Failure)> {
    let export = exports
        .completion(&endpoint.endpoint, safe_mode)
        .map_err(|failure| (None, failure))?;
    let choice = Choice { endpoint, export };
    match choice.combination().exhausted(purpose, entries) {
        Some((pos, failure)) => Err((Some(pos), failure)),
        None => Ok(choice),
    }
}

/// The call parameters and exact Provider code a model request goes to.
///
/// Requests to one combination count tokens the same way and meet the same service limits, and
/// each purpose has one attempt allowance on it.
#[derive(Clone, PartialEq)]
pub(super) struct Combination {
    pub settings: ProviderSettings,
    pub provider: CodeRef,
}

impl Combination {
    /// Whether `body` starts an Attempt on this combination.
    fn took(&self, body: &EntryBody) -> bool {
        matches!(
            body,
            EntryBody::AttemptStarted { settings, provider, .. }
                if *settings == self.settings && *provider == self.provider
        )
    }

    /// Exhausted for `purpose` when, in any Round of the Run, its last Attempt for that purpose
    /// failed or was unusable.
    fn exhausted(&self, purpose: AttemptPurpose, run: &[Entry]) -> Option<(LogPos, Failure)> {
        let mut started = HashMap::new();
        let mut rounds = HashMap::new();
        for entry in run {
            match &entry.body {
                EntryBody::AttemptStarted {
                    attempt,
                    round,
                    purpose: started_for,
                    ..
                } if *started_for == purpose && self.took(&entry.body) => {
                    started.insert(*attempt, *round);
                }
                EntryBody::AttemptSettled {
                    attempt, result, ..
                } => {
                    if let Some(round) = started.remove(attempt) {
                        rounds.insert(round, (entry.pos, result.failure(purpose)));
                    }
                }
                _ => {}
            }
        }
        rounds
            .into_values()
            .filter_map(|(pos, failure)| Some((pos, failure?)))
            .max_by_key(|(pos, _)| *pos)
    }

    /// The plans of the Attempts in `entries` that this combination turned away as too large,
    /// for either purpose, latest first, with what the service said.
    fn overflowed<'e>(&self, entries: &'e [Entry]) -> Vec<(&'e ContentHash, &'e Overflow)> {
        let mut plans = HashMap::new();
        let mut refused = Vec::new();
        for entry in entries {
            match &entry.body {
                EntryBody::AttemptStarted { attempt, plan, .. } if self.took(&entry.body) => {
                    plans.insert(*attempt, plan);
                }
                EntryBody::AttemptSettled {
                    attempt,
                    result: AttemptResult::Overflow { overflow },
                    ..
                } => {
                    if let Some(plan) = plans.get(attempt) {
                        refused.push((*plan, overflow));
                    }
                }
                _ => {}
            }
        }
        refused.reverse();
        refused
    }
}

#[cfg(test)]
mod tests;
