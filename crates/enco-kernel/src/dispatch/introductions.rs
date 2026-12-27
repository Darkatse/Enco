//! Calls to a node that the model does not know yet: they do not run, and it introduces itself.
use super::*;
use crate::phrase::not_connected;
use std::collections::HashSet;

impl SessionActor {
    /// Ask each node that `calls` name and `plan` does not introduce to introduce itself; the calls
    /// to it then do not run.
    ///
    /// The model wrote `calls` in reply to `plan`, so it did not know those nodes. Returns what
    /// they said, as the Log records it; none is asked any more once `token` is cancelled.
    pub(super) async fn ask_for_introductions(
        &self,
        plan: &ContextPlan,
        calls: &mut [Proposed<'_>],
        token: &CancellationToken,
    ) -> Vec<EntryBody> {
        let known = introduced_by(plan, self.tail.entries());
        let here = self.deps.store.node().name;
        let to_ask = |call: &Proposed<'_>| {
            let node = call.other_node()?;
            (!known.contains(&node.id)).then(|| node.clone())
        };
        let mut introduced = Vec::new();
        // Once a node was asked, no call to it is left to run, so each is asked once.
        while let Some(node) = calls.iter().find_map(to_ask) {
            let asking = self.deps.remote_nodes.introduction(node.id);
            let answer = token.run_until_cancelled(asking).await;
            let answer = answer.unwrap_or(Err(IntroductionError::NoAnswer));
            let failure = not_introduced(&here, &node.name, &answer);
            for call in calls.iter_mut() {
                if call.other_node().is_some_and(|other| other.id == node.id) {
                    call.prepared = Err(failure.clone());
                }
            }
            let said = answer.map(|introduction| EntryBody::NodeIntroduced { introduction });
            introduced.extend(said);
        }
        introduced
    }
}

/// The nodes that `plan` introduces to the model; `entries` hold every fact it sends.
fn introduced_by(plan: &ContextPlan, entries: &[Entry]) -> HashSet<NodeId> {
    let sent = plan.items.iter().filter_map(|item| match item {
        PlanItem::Log { pos, .. } => {
            let at = entries.binary_search_by_key(pos, |entry| entry.pos).ok()?;
            Some(&entries[at].body)
        }
        PlanItem::Message(_) => None,
    });
    let introduced = sent.filter_map(EntryBody::introduced);
    introduced.map(|node| node.id).collect()
}

/// Why a call does not run on `there`, which the model did not know as it wrote the call.
///
/// The Session is on `here`; `answer` is what came of asking `there` to introduce itself.
fn not_introduced(
    here: &NodeName,
    there: &NodeName,
    answer: &Result<Introduction, IntroductionError>,
) -> Failure {
    let reason = match answer {
        Ok(_) => format!(
            "you have not seen yet what `{there}` is like. A note on it comes right after these results. Once you have read it, make this call again, changed if need be."
        ),
        Err(IntroductionError::NotConnected) => not_connected(here, there),
        Err(IntroductionError::NoAnswer) => {
            format!("`{there}` gave no answer when asked what it is like")
        }
    };
    Failure {
        code: code::TOOL_REFUSED.into(),
        message: format!("not executed: {reason}"),
        retryable: true,
    }
}
