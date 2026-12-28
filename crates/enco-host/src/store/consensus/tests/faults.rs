//! Three nodes of one Space on a network that fails, over the store's real database, state
//! machine and replica.
//!
//! Each node is a Turmoil host with a database of its own. What is replaced is the link alone: here
//! it carries the replica's bytes over Turmoil's TCP. The founder decides a seeded run of commands,
//! among them the joining of the other two, while one of those is cut off and reached again, the
//! other crashes and returns, and the founder restarts with a command in hand that was decided, and
//! sends it again. At the end every database holds what a model holds that is given the commands of
//! the log.
use super::{
    super::shapes::Payload,
    model::Model,
    script::{Script, member},
    *,
};
use crate::store::JoinAs;
use enco_space::{CommandBody, violations};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// How many commands a run decides.
const TARGET: usize = 30;
/// After how many decided commands each fault happens.
const CUT: usize = 5;
const CRASH: usize = 10;
const RETURN: usize = 14;
const MEND: usize = 18;
const RESTART: usize = 24;
/// The simulated time no run comes near; one that reaches it is stuck.
const STUCK: Duration = Duration::from_secs(120);
/// How long the founder holds a decided command before it takes the next.
const PACE: Duration = Duration::from_millis(30);
/// The commands of a run and the model they are decided on, one command at a time.
///
/// A command is handed out again until it is finished, as to a founder that crashed holding it.
struct Plan {
    /// The founding, and the joining of the two other nodes, which come first.
    first: std::vec::IntoIter<Command>,
    script: Script,
    model: Model,
    sent: Vec<Command>,
    in_hand: Option<Command>,
    /// How much of the content the script drew the founder holds.
    held: usize,
    /// Whether the founder has the decision of the command in hand.
    decided: bool,
    done: usize,
    /// How often the founder started with a command in hand that its database had decided.
    sent_again_decided: u32,
}

impl Plan {
    fn new(seed: u64, [founder, second, third]: [NodeId; 3]) -> Self {
        let mut script = Script::new(seed, founder);
        // Their hosts are to hold what the founder decides until the run ends.
        script.kept = [second, third].into();
        // The founder decides the commands by itself, whoever else is there.
        script.names_voters = false;
        let mut join = |node, name| Command {
            id: script.id(),
            body: CommandBody::Join {
                member: member(node, name),
                secrets: BTreeMap::new(),
            },
        };
        let first = vec![
            Command::found(member(founder, "first")),
            join(second, "second"),
            join(third, "third"),
        ];
        Self {
            first: first.into_iter(),
            script,
            model: Model::new(),
            sent: Vec::new(),
            in_hand: None,
            held: 0,
            decided: false,
            done: 0,
            sent_again_decided: 0,
        }
    }

    fn next(&mut self) -> Command {
        let Self {
            first,
            script,
            model,
            sent,
            ..
        } = self;
        let next = || first.next().unwrap_or_else(|| script.command(model, sent));
        self.in_hand.get_or_insert_with(next).clone()
    }

    fn finish(&mut self) {
        let command = self.in_hand.take().unwrap();
        self.model.apply(&command);
        self.sent.push(command);
        self.decided = false;
        self.done += 1;
    }
}

/// What the hosts tell the test, which cannot read a database a host holds.
#[derive(Default)]
struct Board {
    /// How far each host has applied.
    applied: BTreeMap<&'static str, Option<u64>>,
    /// How often each host started.
    starts: BTreeMap<&'static str, u32>,
}

/// Run `node`: its replica over its database and a link to the other hosts. With `lead`, it
/// decides the plan's commands, one after another, until the run has its number of them.
async fn host(
    node: Node,
    hosts: Arc<BTreeMap<NodeId, &'static str>>,
    board: Shared<Board>,
    lead: Option<Shared<Plan>>,
) -> turmoil::Result {
    let name = node.host;
    let database = store::database::open(&node.database)?;
    let id = database.node;
    let database = Ordered::new(database);
    *board.lock().unwrap().starts.entry(name).or_default() += 1;
    let published = published(&database).await;
    let mut applied = published.applied();
    tokio::spawn({
        let board = board.clone();
        async move {
            loop {
                let reached = *applied.borrow_and_update();
                board.lock().unwrap().applied.insert(name, reached);
                if applied.changed().await.is_err() {
                    return;
                }
            }
        }
    });
    let link = Wire::listen(hosts, published.newest_nodes()).await?;
    let contents = contents(&node.database);
    let exchange = Exchange::new(link, id, published.clone(), contents.clone());
    let consensus = Consensus::start(
        &database,
        id,
        node.created_to,
        exchange,
        published,
        contents.clone(),
        lease(),
    )
    .await?;
    let Some(plan) = lead else {
        return std::future::pending().await;
    };
    // A command in hand from before a crash is sent again under its identity.
    let in_hand = plan.lock().unwrap().in_hand.as_ref().map(|held| held.id);
    if let Some(command) = in_hand {
        let read =
            move |database: &mut Database| control::is_decided(&database.connection, command);
        let decided = database.run(read).await??;
        plan.lock().unwrap().sent_again_decided += u32::from(decided);
    }
    while plan.lock().unwrap().done < TARGET {
        let (command, content) = {
            let mut plan = plan.lock().unwrap();
            let command = plan.next();
            (command, plan.script.content[plan.held..].to_vec())
        };
        // The founder proposes the commands, so it holds what they name.
        for (kind, bytes) in &content {
            contents.put(*kind, bytes).await?;
        }
        plan.lock().unwrap().held += content.len();
        consensus.submit(command).await?;
        plan.lock().unwrap().decided = true;
        tokio::time::sleep(PACE).await;
        plan.lock().unwrap().finish();
    }
    std::future::pending().await
}

/// Three databases, each created once so that its node has an identity; the first is the
/// founder's.
fn nodes(dir: &TempDir) -> Vec<(Node, NodeId)> {
    let created = [
        ("a", CreatedTo::Found),
        ("b", CreatedTo::Join(JoinAs::FullNode)),
        ("c", CreatedTo::Join(JoinAs::FullNode)),
    ];
    let node = |(host, created_to)| {
        let database = dir.path().join(format!("{host}.db"));
        let id = store::database::open(&database).unwrap().node;
        let node = Node {
            host,
            database,
            created_to,
        };
        (node, id)
    };
    created.into_iter().map(node).collect()
}

/// One run. With `chaos`, a host is also crashed and started again at steps drawn from the
/// seed: the founder at times with a command in hand.
fn run(seed: u64, chaos: bool) {
    let dir = tempfile::tempdir().unwrap();
    let nodes = nodes(&dir);
    let ids = [nodes[0].1, nodes[1].1, nodes[2].1];
    let hosts: BTreeMap<_, _> = nodes.iter().map(|(node, id)| (*id, node.host)).collect();
    let hosts = Arc::new(hosts);
    let board = Shared::<Board>::default();
    let plan = Arc::new(Mutex::new(Plan::new(seed, ids)));
    let mut sim = turmoil::Builder::new()
        .simulation_duration(Duration::from_secs(3600))
        .rng_seed(seed)
        .build();
    for (position, (node, _)) in nodes.iter().enumerate() {
        let (node, hosts, board) = (node.clone(), hosts.clone(), board.clone());
        let lead = (position == 0).then(|| plan.clone());
        sim.host(node.host, move || {
            host(node.clone(), hosts.clone(), board.clone(), lead.clone())
        });
    }
    let mut dice = StdRng::seed_from_u64(seed);
    let mut stage = 0;
    loop {
        sim.step().unwrap();
        let (done, decided) = {
            let plan = plan.lock().unwrap();
            (plan.done, plan.decided)
        };
        assert!(
            sim.elapsed() < STUCK,
            "stuck at stage {stage} after {done} commands: applied {:?}",
            board.lock().unwrap().applied
        );
        if chaos && done < TARGET && dice.random_range(0..150) == 0 {
            let host = *["a", "b", "c"].get(dice.random_range(0..3)).unwrap();
            if sim.is_host_running(host) {
                sim.bounce(host);
            }
        }
        match stage {
            0 if done >= CUT => sim.partition("a", "b"),
            1 if done >= CRASH => sim.crash("c"),
            2 if done >= RETURN => sim.bounce("c"),
            3 if done >= MEND => sim.repair("a", "b"),
            // The founder holds the decision and has not taken the next command.
            4 if done >= RESTART && decided => sim.bounce("a"),
            5 if done >= TARGET => {
                let board = board.lock().unwrap();
                let reached = |host| board.applied.get(host).copied().flatten();
                if reached("a").is_some()
                    && ["b", "c"].iter().all(|host| reached(host) == reached("a"))
                {
                    break;
                }
                continue;
            }
            _ => continue,
        }
        stage += 1;
    }
    if !chaos {
        let board = board.lock().unwrap();
        let starts = BTreeMap::from([("a", 2), ("b", 1), ("c", 2)]);
        assert_eq!(board.starts, starts);
    }
    // A crash drops a host's runtime, and with it the hold on its database.
    for (node, _) in &nodes {
        sim.crash(node.host);
    }
    let plan = plan.lock().unwrap();
    assert!(plan.sent_again_decided >= 1);
    // Whoever leads has a member recorded as absent while it is cut off, and the member itself that
    // it is back, so more was decided than the founder was given. The log has all of it.
    let decided = decided(&nodes[0].0.database);
    let given = |command: &Command| decided.iter().any(|decided| decided.id == command.id);
    assert!(plan.sent.iter().all(given));
    let mut model = Model::new();
    for command in &decided {
        model.apply(command);
    }
    let exported = model.exported();
    for (node, id) in &nodes {
        let database = store::database::open(&node.database).unwrap();
        let connection = &database.connection;
        let host = node.host;
        assert_eq!(control::snapshot(connection).unwrap(), exported, "{host}");
        let sessions = sessions::node_sessions(connection).unwrap();
        let found = violations(&model.control, *id, &sessions);
        assert_eq!(found, [], "{host}");
    }
}

/// The commands that the replica over the database at `path` has applied, in the order of its log.
fn decided(path: &std::path::Path) -> Vec<Command> {
    let database = store::database::open(path).unwrap();
    let connection = &database.connection;
    let applied = machine::applied(connection).unwrap().unwrap().index();
    let mut entries = connection
        .prepare("SELECT payload FROM consensus_log WHERE log_index <= ? ORDER BY log_index")
        .unwrap();
    let payloads = entries.query_map([applied.cast_signed()], |row| row.get::<_, String>(0));
    let payloads = payloads
        .unwrap()
        .map(|payload| serde_json::from_str(&payload.unwrap()).unwrap());
    let commands = payloads.filter_map(|payload| match payload {
        Payload::Command(command) => Some(*command),
        _ => None,
    });
    commands.collect()
}

#[test]
fn three_nodes_hold_what_the_founder_decided_after_a_cut_a_crash_and_a_restart() {
    run(1, false);
}

#[test]
fn three_nodes_hold_what_the_founder_decided_after_crashes_at_drawn_steps() {
    std::thread::scope(|scope| {
        for seed in 0..6 {
            scope.spawn(move || run(seed, true));
        }
    });
}
