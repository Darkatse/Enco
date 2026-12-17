//! Three nodes of one Space on a network that fails, over the store's real database, state
//! machine and voter.
//!
//! Each node is a Turmoil host with a database of its own. What is replaced is the link alone:
//! here it carries the voter's bytes over Turmoil's TCP. The founder decides a seeded run of
//! commands, among them the joining of the other two, while one of those is cut off and reached
//! again, the other crashes and returns, and the founder restarts with a command in hand that
//! was decided, and sends it again. At the end every database holds what the model holds.
use super::{
    model::Model,
    script::{Script, member},
    *,
};
use crate::{
    link::{Incoming, Link, Unreached},
    tickets::Applicant,
};
use async_trait::async_trait;
use enco_space::{Local, violations};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use std::{
    io,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::mpsc,
};
use turmoil::net::{TcpListener, TcpStream};

/// The port every host's link listens at.
const PORT: u16 = 7000;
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

/// The link of a Turmoil host: each request takes a TCP connection to the member's host.
struct Wire {
    /// The host of each member that has one.
    hosts: Arc<BTreeMap<NodeId, &'static str>>,
    incoming: tokio::sync::Mutex<mpsc::UnboundedReceiver<Incoming>>,
}

impl Wire {
    /// Listen on this host, and hand what arrives to whoever reads the link.
    async fn listen(hosts: Arc<BTreeMap<NodeId, &'static str>>) -> io::Result<Arc<Self>> {
        let listener = TcpListener::bind(("0.0.0.0", PORT)).await?;
        let (queue, incoming) = mpsc::unbounded_channel();
        // The tasks end with the host's runtime, which a crash drops whole.
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(answer(stream, queue.clone()));
            }
        });
        Ok(Arc::new(Self {
            hosts,
            incoming: tokio::sync::Mutex::new(incoming),
        }))
    }
}

/// Read one request from `stream`, and send back what the host answers; a request let go of
/// gets none.
async fn answer(mut stream: TcpStream, queue: mpsc::UnboundedSender<Incoming>) {
    let Ok(request) = read(&mut stream).await else {
        return;
    };
    let (incoming, answered) = Incoming::new(request);
    if queue.send(incoming).is_ok()
        && let Ok(answer) = answered.await
    {
        // The asking end may have gone.
        let _ = write(&mut stream, &answer).await;
    }
}

async fn write(stream: &mut TcpStream, message: &[u8]) -> io::Result<()> {
    stream.write_u32(message.len().try_into().unwrap()).await?;
    stream.write_all(message).await
}

async fn read(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut message = vec![0; stream.read_u32().await? as usize];
    stream.read_exact(&mut message).await?;
    Ok(message)
}

#[async_trait]
impl Link for Wire {
    async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        let unreached = |reason: String| Unreached { reason };
        let host = self.hosts.get(&member);
        let host = *host.ok_or_else(|| unreached(format!("member {member} has no host")))?;
        let exchange = async {
            let mut stream = TcpStream::connect((host, PORT)).await?;
            write(&mut stream, &request).await?;
            read(&mut stream).await
        };
        exchange
            .await
            .map_err(|error: io::Error| unreached(error.to_string()))
    }

    async fn incoming(&self) -> Option<Incoming> {
        self.incoming.lock().await.recv().await
    }

    async fn applicant(&self) -> Option<Applicant> {
        None
    }
}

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
    /// Whether the founder has the decision of the command in hand.
    decided: bool,
    done: usize,
    /// How often the founder started with a command in hand that its database had decided.
    sent_again_decided: u32,
}

impl Plan {
    fn new(seed: u64, [founder, second, third]: [NodeId; 3]) -> Self {
        let mut script = Script::new(seed, founder);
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

type Shared<T> = Arc<Mutex<T>>;

/// What the hosts tell the test, which cannot read a database a host holds.
#[derive(Default)]
struct Board {
    /// How far each host has applied.
    applied: BTreeMap<&'static str, Option<u64>>,
    /// How often each host started.
    starts: BTreeMap<&'static str, u32>,
}

/// One node: its host's name, its database, and what its voter starts as.
#[derive(Clone)]
struct Node {
    host: &'static str,
    database: PathBuf,
    created_to: CreatedTo,
}

/// Run `node`: its voter over its database and a link to the other hosts. With `lead`, it
/// decides the plan's commands, one after another, until the run has its number of them.
async fn host(
    node: Node,
    hosts: Arc<BTreeMap<NodeId, &'static str>>,
    board: Shared<Board>,
    lead: Option<Shared<Plan>>,
) -> turmoil::Result {
    let name = node.host;
    let (database, id) = store::database::open(&node.database)?;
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
    let link = Wire::listen(hosts).await?;
    let consensus = Consensus::start(&database, id, node.created_to, link, published).await?;
    let Some(plan) = lead else {
        return std::future::pending().await;
    };
    // A command in hand from before a crash is sent again under its identity.
    let in_hand = plan.lock().unwrap().in_hand.as_ref().map(|held| held.id);
    if let Some(command) = in_hand {
        let read = move |database: &mut Database| control::decided(&database.connection, command);
        let decided = database.run(read).await??.is_some();
        plan.lock().unwrap().sent_again_decided += u32::from(decided);
    }
    while plan.lock().unwrap().done < TARGET {
        let command = plan.lock().unwrap().next();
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
        ("b", CreatedTo::Join),
        ("c", CreatedTo::Join),
    ];
    let node = |(host, created_to)| {
        let database = dir.path().join(format!("{host}.db"));
        let (_, id) = store::database::open(&database).unwrap();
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
    let exported = plan.model.exported();
    for (node, id) in &nodes {
        let (database, _) = store::database::open(&node.database).unwrap();
        let connection = &database.connection;
        let host = node.host;
        assert_eq!(control::snapshot(connection).unwrap(), exported, "{host}");
        let local = Local::new(*id, sessions::skeleton(connection).unwrap());
        assert_eq!(violations(&plan.model.control, &local), [], "{host}");
    }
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
