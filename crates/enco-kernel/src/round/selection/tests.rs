use super::*;
use crate::test_support::*;

fn round_started() -> EntryBody {
    EntryBody::RoundStarted {
        run: RunId::new(),
        round: RoundId::new(),
        safe_mode: false,
        working_dir: WorkingDir::new(NodeId::new(), "/tmp".into()).unwrap(),
    }
}

/// An Attempt for `purpose` on the model `model` of registration 1, with the plan named `plan`.
fn start(attempt: AttemptId, purpose: AttemptPurpose, model: &str, plan: &str) -> EntryBody {
    EntryBody::AttemptStarted {
        round: RoundId::new(),
        attempt,
        purpose,
        plan: ContentHash::of(plan.as_bytes()),
        composer: code(1),
        provider: code(1),
        settings: settings(model),
    }
}

fn refused(attempt: AttemptId) -> EntryBody {
    EntryBody::AttemptSettled {
        origin: None,
        attempt,
        result: AttemptResult::Overflow {
            overflow: Overflow {
                counted: None,
                accepted: None,
                message: "too long".into(),
            },
        },
    }
}

fn combination(model: &str, provider: u64) -> Combination {
    Combination {
        settings: settings(model),
        provider: code(provider),
    }
}

/// The plans the combination turned away in the current Round, latest first.
fn refused_plans(entries: &[Entry], model: &str, provider: u64) -> Vec<ContentHash> {
    let run = OpenRun::find(entries).unwrap();
    combination(model, provider)
        .overflowed(run.latest_round.entries)
        .into_iter()
        .map(|(plan, _)| *plan)
        .collect()
}

#[test]
fn a_combinations_refusals_in_this_round_come_latest_first() {
    let [earlier, reply, summary, other] = std::array::from_fn(|_| AttemptId::new());
    let mut bodies = vec![
        EntryBody::RunStarted { run: RunId::new() },
        round_started(),
        start(earlier, AttemptPurpose::Reply, "a", "earlier"),
        refused(earlier),
        round_started(),
    ];
    // A new Round does not inherit the previous Round's refusals.
    assert!(refused_plans(&entries(bodies.clone()), "a", 1).is_empty());

    bodies.extend([
        start(reply, AttemptPurpose::Reply, "a", "reply"),
        refused(reply),
        start(summary, AttemptPurpose::Compaction, "a", "summary"),
        refused(summary),
        start(other, AttemptPurpose::Reply, "b", "other"),
        refused(other),
    ]);
    let of = |name: &str| ContentHash::of(name.as_bytes());
    let round = entries(bodies.clone());
    // Either purpose's refusal counts.
    assert_eq!(refused_plans(&round, "a", 1), [of("summary"), of("reply")]);
    assert_eq!(refused_plans(&round, "b", 1), [of("other")]);
    // Another generation behind the same settings is another combination.
    assert!(refused_plans(&round, "a", 2).is_empty());
    // A compaction does not end them; whether the transcript still holds a plan is checked apart.
    bodies.push(compacted(round[5].pos));
    assert_eq!(
        refused_plans(&entries(bodies), "a", 1),
        [of("summary"), of("reply")]
    );
}

/// How a reply is picked from `candidates` on node `mac`, where nothing runs: the code of
/// the failure, and the names of the candidates passed over.
fn picked(candidates: [CompletionEndpoint; 2]) -> (String, Vec<String>) {
    let [first, second] = candidates;
    let endpoints = Endpoints::new(first, vec![second]);
    let exports = Exports::of_idle_node("mac");
    let pick = pick(&endpoints, AttemptPurpose::Reply, &exports, &[], false);
    let passed_over = pick.passed_over.into_iter().map(|passed| passed.endpoint);
    (pick.chosen.err().unwrap().code, passed_over.collect())
}

#[test]
fn a_candidate_limited_to_other_nodes_is_no_candidate_here() {
    let cloud = || candidate("cloud", None);
    let elsewhere = || candidate("vps-local", Some(&["vps"]));
    // Ahead of a candidate of this node it is not passed over; behind one, it does not
    // stand in for why that candidate cannot be used.
    for candidates in [[elsewhere(), cloud()], [cloud(), elsewhere()]] {
        let (failure, passed_over) = picked(candidates);
        assert_eq!(failure, code::PLUGIN_UNAVAILABLE);
        assert_eq!(passed_over, ["cloud"]);
    }
}

#[test]
fn candidates_all_limited_to_other_nodes_fail_as_elsewhere() {
    let elsewhere = |name| candidate(name, Some(&["vps"]));
    let (failure, passed_over) = picked([elsewhere("vps-local"), elsewhere("vps-gpu")]);
    assert_eq!(failure, code::ENDPOINT_ELSEWHERE);
    assert!(passed_over.is_empty());
}
