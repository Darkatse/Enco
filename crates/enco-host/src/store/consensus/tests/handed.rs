//! A follower's commands are decided by the leader over the link, through cuts and crashes.
//!
//! The same Turmoil harness as the seeded fault runs, driven scene by scene with fixed command
//! identities: what the driver hands a host it submits, and everything is read from what the
//! hosts report, in simulated time.
use super::{
    script::{Script, member},
    *,
};
use crate::store::JoinAs;
use enco_core::{CommandId, Creation, IfTaken, ProfileName, WorkingDir};
use enco_space::{CommandBody, Root};
use std::{
    collections::{BTreeSet, VecDeque},
    sync::Arc,
    time::Duration,
};

/// What the driver of the follower's scenes shares with the hosts: the commands each is to
/// submit, what the submits came to, and what each host's database knows.
#[derive(Default)]
struct Handed {
    /// Commands waiting to be submitted, per the host that is to submit them.
    queue: BTreeMap<&'static str, VecDeque<Command>>,
    /// What each submit returned, classified by what is known to have happened.
    results: Vec<(CommandId, Outcome)>,
    /// How far each host has applied.
    applied: BTreeMap<&'static str, Option<u64>>,
    /// Which commands each host's database holds the decision of, of the watched ones.
    decisions: BTreeMap<&'static str, BTreeMap<CommandId, bool>>,
    /// The commands whose decisions the hosts report.
    watching: BTreeSet<CommandId>,
}

/// What a submit came to, by what is known to have happened.
#[derive(Debug, Clone, PartialEq)]
enum Outcome {
    Decided,
    Unknown,
    Unavailable,
    Other,
}

impl Outcome {
    fn of(result: &Result<(), enco_kernel::SubmitError>) -> Self {
        match result {
            Ok(()) => Self::Decided,
            Err(enco_kernel::SubmitError::Control(control)) => match control.effect() {
                enco_kernel::CommandEffect::Unknown => Self::Unknown,
                enco_kernel::CommandEffect::Nothing => Self::Unavailable,
            },
            Err(enco_kernel::SubmitError::Store(_)) => Self::Other,
        }
    }
}

/// A command creating a root, its identity fixed for `drawn`.
fn root_command(drawn: u32) -> Command {
    Command {
        id: format!("{drawn:026}").parse().unwrap(),
        body: CommandBody::CreateRoot {
            root: Root::try_from(Creation {
                id: SessionId::new(),
                name: "work".parse().unwrap(),
                parent: None,
                created_at: DateTime::from_timestamp(1_700_000_000 + i64::from(drawn), 1).unwrap(),
                binding: Binding::first(NodeId::new()),
                profile: ProfileName::default(),
                working_dir: WorkingDir::new(NodeId::new(), "/work".into()).unwrap(),
            })
            .unwrap(),
            if_taken: IfTaken::Reuse,
        },
    }
}

/// Run `node` as a host that submits what the driver hands it, one command at a time, and
/// reports what its database knows.
async fn handed(
    node: Node,
    hosts: Arc<BTreeMap<NodeId, &'static str>>,
    shared: Shared<Handed>,
) -> turmoil::Result {
    let name = node.host;
    let database = store::database::open(&node.database)?;
    let id = database.node;
    let database = Ordered::new(database);
    let published = published(&database).await;
    let mut applied = published.applied();
    tokio::spawn({
        let (database, shared) = (database.clone(), shared.clone());
        async move {
            loop {
                applied.borrow_and_update();
                let watching: Vec<CommandId> =
                    shared.lock().unwrap().watching.iter().copied().collect();
                let mut decisions = BTreeMap::new();
                for watched in watching {
                    let read = move |database: &mut Database| {
                        control::is_decided(&database.connection, watched)
                    };
                    if let Ok(Ok(decided)) = database.run(read).await {
                        decisions.insert(watched, decided);
                    }
                }
                {
                    let mut shared = shared.lock().unwrap();
                    shared.applied.insert(name, *applied.borrow());
                    shared.decisions.insert(name, decisions);
                }
                if applied.changed().await.is_err() {
                    return;
                }
            }
        }
    });
    let link = Wire::listen(hosts).await?;
    let contents = contents(&node.database);
    let exchange = Exchange::new(link, id, published.nodes(), contents.clone());
    let consensus = Consensus::start(
        &database,
        id,
        node.created_to,
        exchange,
        published,
        contents,
    )
    .await?;
    loop {
        let command = shared
            .lock()
            .unwrap()
            .queue
            .entry(name)
            .or_default()
            .pop_front();
        let Some(command) = command else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let id = command.id;
        let outcome = Outcome::of(&consensus.submit(command).await);
        shared.lock().unwrap().results.push((id, outcome));
    }
}

/// Step `sim` until `met` holds on the shared state; fail the test when it never does.
fn until(
    sim: &mut turmoil::Sim<'_>,
    shared: &Shared<Handed>,
    what: &str,
    mut met: impl FnMut(&mut Handed) -> bool,
) {
    let start = sim.elapsed();
    loop {
        if met(&mut shared.lock().unwrap()) {
            return;
        }
        assert!(
            sim.elapsed() - start < Duration::from_secs(300),
            "never {what}"
        );
        sim.step().unwrap();
    }
}

/// Step `sim` until `span` of simulated time has passed since now.
fn wait(sim: &mut turmoil::Sim<'_>, span: Duration) {
    let end = sim.elapsed() + span;
    while sim.elapsed() < end {
        sim.step().unwrap();
    }
}

/// Two nodes on one simulation, `a` created to found and `b` to join, each submitting what it
/// is handed; the directory their databases live in, which must outlive the run.
fn handed_harness() -> (
    TempDir,
    Vec<(Node, NodeId)>,
    turmoil::Sim<'static>,
    Shared<Handed>,
) {
    let dir = tempfile::tempdir().unwrap();
    let created = [
        ("a", CreatedTo::Found),
        ("b", CreatedTo::Join(JoinAs::FullNode)),
    ];
    let nodes: Vec<(Node, NodeId)> = created
        .into_iter()
        .map(|(host, created_to)| {
            let database = dir.path().join(format!("{host}.db"));
            let id = store::database::open(&database).unwrap().node;
            (
                Node {
                    host,
                    database,
                    created_to,
                },
                id,
            )
        })
        .collect();
    let hosts: BTreeMap<_, _> = nodes.iter().map(|(node, id)| (*id, node.host)).collect();
    let hosts = Arc::new(hosts);
    let shared = Shared::<Handed>::default();
    let mut sim = turmoil::Builder::new()
        .simulation_duration(Duration::from_secs(3600))
        .tick_duration(Duration::from_millis(50))
        .rng_seed(1)
        .build();
    for (node, _) in &nodes {
        let (node, hosts, shared) = (node.clone(), hosts.clone(), shared.clone());
        sim.host(node.host, move || {
            handed(node.clone(), hosts.clone(), shared.clone())
        });
    }
    (dir, nodes, sim, shared)
}

/// A follower's commands are decided by the leader over the link, through cuts and crashes.
///
/// The founder `a` and the follower `b` submit commands with fixed identities as the driver
/// hands them out, scene by scene; everything is read from what the hosts report, in simulated
/// time.
#[test]
fn a_followers_commands_are_decided_by_the_leader_over_the_link() {
    let (_dir, nodes, mut sim, shared) = handed_harness();
    let mut script = Script::new(1, nodes[0].1);

    // The founder founds the Space and the follower joins it.
    let founding = Command::found(member(nodes[0].1, "first"));
    let joining = Command {
        id: script.id(),
        body: CommandBody::Join {
            member: member(nodes[1].1, "second"),
            secrets: BTreeMap::new(),
        },
    };
    give(&shared, "a", founding.clone());
    give(&shared, "a", joining.clone());
    until(
        &mut sim,
        &shared,
        "the follower holds the joining",
        |shared| decided_on(shared, "b", joining.id),
    );

    // Connected: the follower's submit is decided.
    let first = root_command(10);
    let outcome = submit_and_wait(&mut sim, &shared, "b", first);
    assert_eq!(outcome, Outcome::Decided);

    // Cut before the submit, mended five seconds later: decided well within the deadline.
    sim.partition("a", "b");
    let started = sim.elapsed();
    let outcome = {
        let second = root_command(11);
        give(&shared, "b", second.clone());
        wait(&mut sim, Duration::from_secs(5));
        sim.repair("a", "b");
        await_result(&mut sim, &shared, second.id)
    };
    assert_eq!(outcome, Outcome::Decided);
    assert!(sim.elapsed() - started < super::submit::DECISION_DEADLINE);

    // Cut for good: the decision is unknown, no earlier than the deadline.
    sim.partition("a", "b");
    let third = root_command(12);
    let started = sim.elapsed();
    give(&shared, "b", third.clone());
    let outcome = await_result(&mut sim, &shared, third.id);
    assert_eq!(outcome, Outcome::Unknown);
    assert!(sim.elapsed() - started >= super::submit::DECISION_DEADLINE);
    // Once the deadline has passed nothing more is sent: mended again, the leader still
    // holds no decision of the command.
    sim.repair("a", "b");
    wait(&mut sim, RESEND_SPAN);
    assert!(!decided_on(&mut shared.lock().unwrap(), "a", third.id));
    // The founder decides the same command under the same identity, and the follower comes
    // to hold its decision.
    give(&shared, "a", third.clone());
    until(
        &mut sim,
        &shared,
        "the third command is decided on the follower",
        |shared| decided_on(shared, "b", third.id),
    );

    // The leader down when the follower hands a command, back five seconds later: decided.
    sim.crash("a");
    let fourth = root_command(13);
    give(&shared, "b", fourth.clone());
    wait(&mut sim, Duration::from_secs(5));
    sim.bounce("a");
    let outcome = await_result(&mut sim, &shared, fourth.id);
    assert_eq!(outcome, Outcome::Decided);

    // Restarted, the follower submits a command its database has decided: decided without
    // another write, so the leader's applied index is what it was.
    sim.bounce("b");
    until(&mut sim, &shared, "the follower is back", |shared| {
        shared.applied.get("b").copied().flatten().is_some()
    });
    let applied_before = shared.lock().unwrap().applied.get("a").copied().flatten();
    // The command was submitted before in earlier scenes: only a fresh result proves this one.
    shared.lock().unwrap().results.clear();
    let outcome = submit_and_wait(&mut sim, &shared, "b", third);
    assert_eq!(outcome, Outcome::Decided);
    wait(&mut sim, RESEND_SPAN);
    assert_eq!(
        shared.lock().unwrap().applied.get("a").copied().flatten(),
        applied_before
    );

    for (node, _) in &nodes {
        sim.crash(node.host);
    }
    let snapshots: Vec<_> = nodes
        .iter()
        .map(|(node, _)| {
            let database = store::database::open(&node.database).unwrap();
            control::snapshot(&database.connection).unwrap()
        })
        .collect();
    assert_eq!(snapshots[0], snapshots[1]);
}

/// Hand `command` out for submission by `host`: it is watched from now on, and queued for the
/// host alone.
fn give(shared: &Shared<Handed>, host: &'static str, command: Command) {
    let mut shared = shared.lock().unwrap();
    shared.watching.insert(command.id);
    shared.queue.entry(host).or_default().push_back(command);
}

/// Whether `host`'s database holds the decision of the command `id`.
fn decided_on(shared: &mut Handed, host: &'static str, id: CommandId) -> bool {
    shared
        .decisions
        .get(host)
        .and_then(|decisions| decisions.get(&id))
        .copied()
        .unwrap_or(false)
}

/// Step `sim` until the submit of the command `id` settles; what it came to.
fn await_result(sim: &mut turmoil::Sim<'_>, shared: &Shared<Handed>, id: CommandId) -> Outcome {
    until(sim, shared, "the command is settled", |shared| {
        shared.results.iter().any(|(result, _)| *result == id)
    });
    shared
        .lock()
        .unwrap()
        .results
        .iter()
        .rev()
        .find(|(result, _)| *result == id)
        .map(|entry| entry.1.clone())
        .unwrap()
}

/// Hand `command` to `host` and step `sim` until its submit settles; what it came to.
fn submit_and_wait(
    sim: &mut turmoil::Sim<'_>,
    shared: &Shared<Handed>,
    host: &'static str,
    command: Command,
) -> Outcome {
    give(shared, host, command.clone());
    await_result(sim, shared, command.id)
}

/// A few resend pauses, in which a handed command that was still being sent would arrive.
const RESEND_SPAN: Duration = Duration::from_secs(5);
