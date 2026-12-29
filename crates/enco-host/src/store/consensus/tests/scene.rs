//! Nodes of one Space on a Turmoil network, driven scene by scene: the driver hands a host the
//! commands it is to submit, and reads everything from what the hosts report, in simulated time.
use super::*;
use enco_core::CommandId;
use enco_kernel::Contact;
use openraft::type_config::async_runtime::WatchReceiver;
use std::collections::{BTreeSet, VecDeque};

/// What the driver of the scenes shares with the hosts: the commands each is to submit, what the
/// submits came to, and what each host's replica knows.
#[derive(Default)]
pub(super) struct Told {
    /// Commands waiting to be submitted, per the host that is to submit them.
    queue: BTreeMap<&'static str, VecDeque<Command>>,
    /// What each submit returned, classified by what is known to have happened.
    results: Vec<(CommandId, Outcome)>,
    /// How far each host has applied.
    pub(super) applied: BTreeMap<&'static str, Option<u64>>,
    /// Which commands each host's database holds the decision of, of the watched ones.
    decisions: BTreeMap<&'static str, BTreeSet<CommandId>>,
    /// The commands whose decisions the hosts report.
    watching: BTreeSet<CommandId>,
    /// Whose votes count, as each host has applied it.
    quorums: BTreeMap<&'static str, Quorums>,
    /// Which members each host's link is connected with, itself included.
    pub(super) connected: BTreeMap<&'static str, BTreeSet<NodeId>>,
    /// Why no command is taken from each host, as its status would say; none while they are.
    pub(super) unavailable: BTreeMap<&'static str, Option<String>>,
    /// The nodes that each host has read are absent.
    pub(super) absent: BTreeMap<&'static str, BTreeSet<NodeId>>,
    /// When each host was confirmed, by the time of the simulation.
    pub(super) confirmed: BTreeMap<&'static str, Vec<Duration>>,
    /// Which nodes are in contact, as each host tells.
    pub(super) contact: BTreeMap<&'static str, Contact>,
    /// The hosts that began to lead, in order.
    pub(super) led: Vec<&'static str>,
    /// The hosts that lead now.
    pub(super) leading: BTreeSet<&'static str>,
}

/// What a submit came to, by what is known to have happened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Outcome {
    Decided,
    Unknown,
    Nothing,
    Fault,
}

impl Outcome {
    fn of(result: &Result<(), enco_kernel::SubmitError>) -> Self {
        match result {
            Ok(()) => Self::Decided,
            Err(enco_kernel::SubmitError::Control(control)) => match control.effect() {
                enco_kernel::CommandEffect::Unknown => Self::Unknown,
                enco_kernel::CommandEffect::Nothing => Self::Nothing,
            },
            Err(enco_kernel::SubmitError::Store(_)) => Self::Fault,
        }
    }
}

/// Run `node` as a host that submits what the driver hands it, one command at a time, and
/// reports what its replica knows.
async fn host(
    node: Node,
    hosts: Arc<BTreeMap<NodeId, &'static str>>,
    told: Shared<Told>,
) -> turmoil::Result {
    let name = node.host;
    let database = store::database::open(&node.database)?;
    let id = database.node;
    let database = Ordered::new(database);
    let published = published(&database).await;
    tokio::spawn(report(
        name,
        database.clone(),
        published.clone(),
        told.clone(),
    ));
    let link = Wire::listen(hosts, published.newest_nodes()).await?;
    let contents = contents(&node.database);
    let exchange = Exchange::new(link.clone(), id, published.clone(), contents.clone());
    let lease = lease();
    let (in_contact, _watching) =
        contact::start(id, database.clone(), published.applied(), lease.clone());
    tokio::spawn(report_contact(name, in_contact.contact, told.clone()));
    tokio::spawn(report_confirmed(name, lease.clone(), told.clone()));
    let consensus = Consensus::start(
        &database,
        id,
        node.created_to,
        exchange,
        published,
        contents,
        lease,
    )
    .await?;
    let replica = consensus.replica.clone();
    tokio::spawn(report_leading(name, replica.clone(), told.clone()));
    tokio::spawn(report_links(name, link, replica, told.clone()));
    loop {
        let command = {
            let mut told = told.lock().unwrap();
            told.queue.entry(name).or_default().pop_front()
        };
        let Some(command) = command else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let id = command.id;
        let outcome = Outcome::of(&consensus.submit(command).await);
        told.lock().unwrap().results.push((id, outcome));
    }
}

/// Tell what the database of the host `name` holds, whenever its replica applied more.
async fn report(
    name: &'static str,
    database: Ordered<Database>,
    published: Published,
    told: Shared<Told>,
) {
    let mut applied = published.applied();
    loop {
        let reached = *applied.borrow_and_update();
        let watching = told.lock().unwrap().watching.clone();
        let decided = move |database: &mut Database| {
            let connection = &database.connection;
            let decided = watching.into_iter().filter_map(|command| {
                let decided = control::is_decided(connection, command);
                decided
                    .map(|decided| decided.then_some(command))
                    .transpose()
            });
            decided.collect::<Result<BTreeSet<_>, _>>()
        };
        let decided = database.run(decided).await.unwrap().unwrap();
        {
            let mut told = told.lock().unwrap();
            told.applied.insert(name, reached);
            told.decisions.insert(name, decided);
            let nodes = published.applied_nodes();
            told.quorums.insert(name, nodes.borrow().quorums.clone());
            let absent = nodes.borrow().absent.keys().copied().collect();
            told.absent.insert(name, absent);
        }
        if applied.changed().await.is_err() {
            return;
        }
    }
}

/// Tell which members the `link` of the host `name` is connected with, and why its `replica` takes
/// no command then.
async fn report_links(name: &'static str, link: Arc<Wire>, replica: Replica, told: Shared<Told>) {
    loop {
        let links = link.states();
        let unavailable = replica.unavailable(&links).map(|why| why.to_string());
        let connected = links.into_iter();
        let connected = connected.filter(|(_, state)| *state == LinkState::Connected);
        let connected = connected.map(|(member, _)| member).collect();
        {
            let mut told = told.lock().unwrap();
            told.connected.insert(name, connected);
            told.unavailable.insert(name, unavailable);
        }
        tokio::time::sleep(PROBE_INTERVAL).await;
    }
}

/// Tell whenever the host `name`, whose `lease` this is, is confirmed.
async fn report_confirmed(name: &'static str, lease: Arc<OwnLease>, told: Shared<Told>) {
    let mut confirmed = lease.confirmed();
    while confirmed.changed().await.is_ok() {
        let at = turmoil::sim_elapsed().unwrap();
        let mut told = told.lock().unwrap();
        told.confirmed.entry(name).or_default().push(at);
    }
}

/// Tell which nodes the host `name` says are in contact, whenever that changes.
async fn report_contact(
    name: &'static str,
    mut contact: watch::Receiver<Contact>,
    told: Shared<Told>,
) {
    loop {
        let now = contact.borrow_and_update().clone();
        told.lock().unwrap().contact.insert(name, now);
        if contact.changed().await.is_err() {
            return;
        }
    }
}

/// Tell whenever the host `name` begins to lead and no longer does.
async fn report_leading(name: &'static str, replica: Replica, told: Shared<Told>) {
    let mut roles = replica.raft.server_metrics();
    loop {
        let leads = roles.borrow_and_update().state.is_leader();
        {
            let mut told = told.lock().unwrap();
            if !leads {
                told.leading.remove(name);
            } else if told.leading.insert(name) {
                told.led.push(name);
            }
        }
        if roles.changed().await.is_err() {
            return;
        }
    }
}

/// The nodes of one Space on a network the driver cuts and mends.
pub(super) struct Scene {
    pub(super) sim: turmoil::Sim<'static>,
    pub(super) told: Shared<Told>,
    nodes: Vec<(Node, NodeId)>,
    /// Holds the databases, which outlive a crash of their hosts.
    _dir: TempDir,
}

impl Scene {
    /// Hosts created to do what `created` says, by name.
    pub(super) fn of(created: &[(&'static str, CreatedTo)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let node = |&(host, created_to)| {
            let database = dir.path().join(format!("{host}.db"));
            let id = store::database::open(&database).unwrap().node;
            let node = Node {
                host,
                database,
                created_to,
            };
            (node, id)
        };
        let nodes: Vec<_> = created.iter().map(node).collect();
        let hosts: BTreeMap<_, _> = nodes.iter().map(|(node, id)| (*id, node.host)).collect();
        let hosts = Arc::new(hosts);
        let told = Shared::<Told>::default();
        let mut sim = turmoil::Builder::new()
            .simulation_duration(Duration::from_secs(3600))
            .tick_duration(Duration::from_millis(50))
            .rng_seed(1)
            .build();
        for (node, _) in &nodes {
            let (node, hosts, told) = (node.clone(), hosts.clone(), told.clone());
            sim.host(node.host, move || {
                host(node.clone(), hosts.clone(), told.clone())
            });
        }
        Self {
            sim,
            told,
            nodes,
            _dir: dir,
        }
    }

    /// The node that runs on `host`.
    pub(super) fn node(&self, host: &str) -> NodeId {
        let mut nodes = self.nodes.iter();
        nodes.find(|(node, _)| node.host == host).unwrap().1
    }

    /// Step until `met` holds of what the hosts told; fail the test when it never does.
    pub(super) fn until(&mut self, what: &str, mut met: impl FnMut(&Told) -> bool) {
        let start = self.sim.elapsed();
        while !met(&self.told.lock().unwrap()) {
            let waited = self.sim.elapsed() - start;
            assert!(waited < Duration::from_secs(300), "never {what}");
            self.sim.step().unwrap();
        }
    }

    /// Step until `span` of simulated time has passed since now.
    pub(super) fn wait(&mut self, span: Duration) {
        let end = self.sim.elapsed() + span;
        while self.sim.elapsed() < end {
            self.sim.step().unwrap();
        }
    }

    /// Cut `host` off from every other one.
    pub(super) fn cut_off(&self, host: &str) {
        for (other, _) in self.nodes.iter().filter(|(node, _)| node.host != host) {
            self.sim.partition(host, other.host);
        }
    }

    /// Have `host` reach every other one again.
    pub(super) fn mend(&self, host: &str) {
        for (other, _) in self.nodes.iter().filter(|(node, _)| node.host != host) {
            self.sim.repair(host, other.host);
        }
    }

    /// Crash `host`, which then leads no more and is connected with no one, until it is bounced.
    pub(super) fn crash(&mut self, host: &str) {
        self.sim.crash(host);
        let mut told = self.told.lock().unwrap();
        told.leading.remove(host);
        told.connected.remove(host);
    }

    /// Hand `command` out for submission by `host`: it is watched from now on.
    pub(super) fn give(&self, host: &'static str, command: Command) {
        let mut told = self.told.lock().unwrap();
        told.watching.insert(command.id);
        told.queue.entry(host).or_default().push_back(command);
    }

    /// Step until the submit of the command `id` settles; what it came to.
    pub(super) fn result(&mut self, id: CommandId) -> Outcome {
        let settled = |told: &Told| {
            let mut results = told.results.iter().rev();
            results
                .find(|(result, _)| *result == id)
                .map(|entry| entry.1)
        };
        self.until("settled the command", |told| settled(told).is_some());
        settled(&self.told.lock().unwrap()).unwrap()
    }

    /// Hand `command` to `host` and step until its submit settles; what it came to, and how long it
    /// took.
    pub(super) fn submit(&mut self, host: &'static str, command: Command) -> (Outcome, Duration) {
        let (id, start) = (command.id, self.sim.elapsed());
        self.told.lock().unwrap().results.clear();
        self.give(host, command);
        (self.result(id), self.sim.elapsed() - start)
    }

    /// Whether `host`'s database holds the decision of the command `id`.
    pub(super) fn holds(&self, host: &str, id: CommandId) -> bool {
        self.told.lock().unwrap().holds(host, id)
    }

    /// Step until exactly the nodes of `voters` vote, as each of `hosts` has applied it.
    pub(super) fn until_voting(&mut self, voters: &[&str], hosts: &[&str]) {
        let voters = voters.iter().map(|host| self.node(host)).collect();
        self.until("saw the voters change", |told| {
            let voting = |host: &&str| {
                let quorums = told.quorums.get(*host);
                quorums.is_some_and(|quorums| quorums.settled_on(&voters))
            };
            hosts.iter().all(voting)
        });
    }

    /// Step until every host is connected with every other one.
    pub(super) fn until_connected(&mut self) {
        let nodes: BTreeSet<_> = self.nodes.iter().map(|(_, node)| *node).collect();
        self.until("connected every host", |told| {
            told.connected.len() == nodes.len()
                && told.connected.values().all(|connected| *connected == nodes)
        });
    }

    /// Crash every host, and read what the control plane's tables of each hold.
    pub(super) fn end(mut self) -> Vec<Vec<control::TableWrite>> {
        for (node, _) in &self.nodes {
            self.sim.crash(node.host);
        }
        let held = |(node, _): &(Node, NodeId)| {
            let database = store::database::open(&node.database).unwrap();
            control::snapshot(&database.connection).unwrap()
        };
        self.nodes.iter().map(held).collect()
    }
}

impl Told {
    /// Whether `host`'s database holds the decision of the command `id`.
    pub(super) fn holds(&self, host: &str, id: CommandId) -> bool {
        let decided = self.decisions.get(host);
        decided.is_some_and(|decided| decided.contains(&id))
    }
}
