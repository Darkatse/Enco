//! The replica's storage against openraft's own checks, its state machine against a model, and
//! three replicas on a network that fails.
mod absences;
mod faults;
mod handed;
mod model;
mod newest;
mod reference;
mod scene;
mod script;
mod voting;

use super::{log::Log, machine::Machine, *};
use crate::{
    clock::RuntimeClock,
    link::{Apart, Incoming, Link, LinkState, Unlinked, Unreached},
    membership::Applicant,
    store::{self, contact, lookup, roots, sessions, test_link::TestLink},
};
use async_trait::async_trait;
use enco_core::*;
use enco_kernel::SessionLookupError;
use enco_space::{Command, CommandBody, Root};
use openraft::{
    RaftSnapshotBuilder, StorageError,
    storage::RaftStateMachine,
    testing::log::{StoreBuilder, Suite},
    type_config::alias::SnapshotOf,
};
use std::{io, path::PathBuf, sync::Arc, time::Duration};
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{mpsc, watch},
    time::Instant,
};
use turmoil::net::{TcpListener, TcpStream};

/// openraft's checks number the members of the groups they build.
impl From<u64> for ReplicaId {
    fn from(number: u64) -> Self {
        Self {
            node: format!("{number:026}").parse().unwrap(),
            joined: 1,
        }
    }
}

/// A database with the store's schema and nothing in it, and the node it belongs to.
fn fresh() -> (TempDir, Ordered<Database>, NodeId) {
    let dir = tempfile::tempdir().unwrap();
    let database = store::database::open(&dir.path().join("enco.db")).unwrap();
    let node = database.node;
    (dir, Ordered::new(database), node)
}

/// The content of the node whose database is at `database`, in directories beside it.
fn contents(database: &std::path::Path) -> Arc<store::content::Contents> {
    let beside = |kind: &str| database.with_extension(kind);
    Arc::new(store::content::Contents::new(&store::StorePaths {
        home: Home::new(database.parent().unwrap().into()).unwrap(),
        db: database.to_owned(),
        blobs: beside("blobs"),
        artifacts: beside("artifacts"),
    }))
}

/// The state machine over `database`, with what it publishes and the control plane it holds read
/// from there.
async fn machine(database: &Ordered<Database>) -> Machine {
    let load = |database: &mut Database| control::load(&mut database.connection);
    let record = database.run(load).await.unwrap().unwrap();
    Machine::new(
        Storage::over(database.clone()).0,
        published(database).await,
        record,
    )
}

/// What `database` holds now, as its store would publish it.
async fn published(database: &Ordered<Database>) -> Published {
    let read = |database: &mut Database| Published::read(&mut database.connection);
    database.run(read).await.unwrap().unwrap()
}

/// The record `node` founds a Space with: named `mac`, it declares no address, and its keys are
/// text the store does not read.
fn founder(node: NodeId) -> Member {
    Member {
        node,
        name: "mac".parse().unwrap(),
        kind: MemberKind::full(SealingKey::new("key of mac".into())),
        identity_key: IdentityKey::new("identity key of mac".into()),
        endpoint: EndpointId::new("endpoint of mac".into()),
        addresses: Default::default(),
        relay: None,
    }
}

struct Fresh;

impl StoreBuilder<TypeConfig, Log, Machine, TempDir> for Fresh {
    async fn build(&self) -> Result<(TempDir, Log, Machine), StorageError<TypeConfig>> {
        let (dir, database, _) = fresh();
        let (storage, _) = Storage::over(database.clone());
        let machine = machine(&database).await;
        Ok((dir, Log::new(storage), machine))
    }
}

// The checks wait a second after each purge, for stores that purge in the background.
#[tokio::test(start_paused = true)]
async fn the_replicas_storage_passes_openrafts_checks() {
    Suite::test_all(Fresh).await.unwrap();
}

/// The control plane of `database` as it is now, with the position it reflects.
async fn snapshot(
    database: &Ordered<Database>,
) -> SnapshotOf<TypeConfig, Vec<control::TableWrite>> {
    let mut machine = machine(database).await;
    machine
        .get_snapshot_builder()
        .await
        .build_snapshot()
        .await
        .unwrap()
}

/// The lease of a node that just started.
fn lease() -> Arc<OwnLease> {
    Arc::new(OwnLease::new(RuntimeClock::start()))
}

/// Every Session row of `database` in identity order, each with the inputs waiting for it.
async fn rows(database: &Ordered<Database>) -> Vec<(SessionRecord, Vec<Event>)> {
    let read = |database: &mut Database| {
        let mut rows = sessions::all(&database.connection)?;
        rows.sort_by_key(|row| row.id);
        rows.into_iter()
            .map(|row| {
                let pending = sessions::pending(&database.connection, row.id)?;
                Ok((row, pending))
            })
            .collect::<Result<_, StoreError>>()
    };
    database.run(read).await.unwrap().unwrap()
}

/// A command that gives `name` a new root created to run on `node`.
fn create(name: &str, node: NodeId) -> (SessionId, Command) {
    let id = SessionId::new();
    let root = Root::try_from(Creation {
        id,
        name: name.parse().unwrap(),
        parent: None,
        created_at: Utc::now(),
        binding: Binding::first(node),
        profile: ProfileName::default(),
        working_dir: WorkingDir::new(node, "/work".into()).unwrap(),
    })
    .unwrap();
    let body = CommandBody::CreateRoot {
        root,
        if_taken: IfTaken::Suffix,
    };
    let command = Command {
        id: CommandId::new(),
        body,
    };
    (id, command)
}

#[tokio::test]
async fn an_archived_root_is_found_archived_on_the_node_that_never_gave_it_a_row() {
    let (applied_dir, applied, node) = fresh();
    let published = published(&applied).await;
    let contents = contents(&applied_dir.path().join("enco.db"));
    let exchange = Exchange::new(
        Arc::new(Unlinked),
        node,
        published.clone(),
        contents.clone(),
    );
    let consensus = Consensus::start(
        &applied,
        node,
        CreatedTo::Found,
        exchange,
        published,
        contents,
        lease(),
    )
    .await
    .unwrap();
    consensus
        .submit(Command::found(founder(node)))
        .await
        .unwrap();
    let (root, create) = create("work", node);
    let request = create.id;
    let archive = Command {
        id: CommandId::new(),
        body: CommandBody::ArchiveRoot {
            root,
            at: Utc::now(),
        },
    };
    for command in [create, archive] {
        consensus.submit(command).await.unwrap();
    }
    consensus.stop().await.unwrap();
    let taken = snapshot(&applied).await;

    // The node meets the root already archived, so the root gets no row there.
    let (_late_dir, late, _) = fresh();
    let mut machine = machine(&late).await;
    machine
        .install_snapshot(&taken.meta, taken.snapshot)
        .await
        .unwrap();
    assert!(rows(&late).await.is_empty());
    let name: SessionName = "work".parse().unwrap();
    let selectors = [root.into(), name.clone().into()];
    let read = move |database: &mut Database| {
        let connection = &database.connection;
        let given = roots::given(connection, request)?;
        let found = selectors.map(|selector| lookup::look_up(connection, &selector));
        Ok::<_, StoreError>((given, found))
    };
    let (given, found) = late.run(read).await.unwrap().unwrap();
    assert_eq!(given, root);
    for found in found {
        assert!(matches!(
            found.unwrap(),
            Err(SessionLookupError::Archived(archived)) if archived.name == name && archived.ids.is_empty()
        ));
    }
}

#[tokio::test]
async fn dropping_consensus_over_a_live_link_releases_the_database_without_stop() {
    let (dir, database, node) = fresh();
    let published = published(&database).await;
    let contents = contents(&dir.path().join("enco.db"));
    let (link, _keep_open) = TestLink::answering(Vec::new());
    let exchange = Exchange::new(link, node, published.clone(), contents.clone());
    let consensus = Consensus::start(
        &database,
        node,
        CreatedTo::Found,
        exchange,
        published,
        contents,
        lease(),
    )
    .await
    .unwrap();
    consensus
        .submit(Command::found(founder(node)))
        .await
        .unwrap();
    let released = consensus.released.clone();
    drop((database, consensus));
    tokio::time::timeout(Duration::from_secs(5), released.cancelled())
        .await
        .expect("dropping consensus must stop serving and release storage");
    let reopened = store::database::open(&dir.path().join("enco.db"))
        .unwrap()
        .node;
    assert_eq!(reopened, node);
}

/// The port every host's link listens at.
const PORT: u16 = 7000;
/// How long the link takes to see that a member is out of reach, as a real link does to see that a
/// direct connection is lost. Until then the member counts as connected.
const LOST_AFTER: Duration = Duration::from_secs(15);

/// How often the link tries whether it reaches each member, and how long a try may take.
const PROBE_INTERVAL: Duration = Duration::from_millis(500);

/// The link of a Turmoil host: each request takes a TCP connection to the member's host.
///
/// Two hosts connect only while each has a record of the other, as over a real link. It knows which
/// members it reaches from trying each again and again, as a real link knows it from the
/// connections it holds. One that reaches this host is reached as well, for a real connection
/// serves both of its ends.
struct Wire {
    /// The host of each member that has one.
    hosts: Arc<BTreeMap<NodeId, &'static str>>,
    incoming: tokio::sync::Mutex<mpsc::UnboundedReceiver<Incoming>>,
    /// When a try last reached each member, or was made by it; none for one that has not been tried.
    reached: Shared<BTreeMap<NodeId, Option<Instant>>>,
}

impl Wire {
    /// Listen on this host, and hand what arrives from the members among `nodes` to whoever reads
    /// the link.
    async fn listen(
        hosts: Arc<BTreeMap<NodeId, &'static str>>,
        nodes: watch::Receiver<Arc<KnownNodes>>,
    ) -> io::Result<Arc<Self>> {
        let listener = TcpListener::bind(("0.0.0.0", PORT)).await?;
        let (queue, incoming) = mpsc::unbounded_channel();
        let (senders, known) = (Arc::clone(&hosts), nodes.clone());
        let reached = Shared::<BTreeMap<NodeId, Option<Instant>>>::default();
        let reaches = reached.clone();
        // The tasks end with the host's runtime, which a crash drops whole.
        tokio::spawn(async move {
            while let Ok((stream, address)) = listener.accept().await {
                let host = turmoil::reverse_lookup(address.ip());
                let from = senders
                    .iter()
                    .find(|(_, name)| host.as_deref() == Some(name));
                if let Some((from, _)) = from
                    && is_known(*from, &known)
                {
                    reaches.lock().unwrap().insert(*from, Some(Instant::now()));
                    tokio::spawn(answer(*from, stream, queue.clone()));
                }
            }
        });
        for (&member, &host) in hosts.iter() {
            tokio::spawn(probe(member, host, nodes.clone(), reached.clone()));
        }
        Ok(Arc::new(Self {
            hosts,
            incoming: tokio::sync::Mutex::new(incoming),
            reached,
        }))
    }

    /// Wait until the connection that a request was lost on is seen to be gone: the member is
    /// reached anew, or [`LOST_AFTER`] has passed.
    async fn until_lost(&self, member: NodeId) {
        let since = Instant::now();
        let gone = || match self.reached.lock().unwrap().get(&member) {
            Some(Some(reached)) => *reached > since || reached.elapsed() >= LOST_AFTER,
            Some(None) | None => true,
        };
        while !gone() {
            tokio::time::sleep(PROBE_INTERVAL).await;
        }
    }
}

/// Whether `member` is among the members of `nodes`; every one is while there is none, for a node
/// that joins is given the members by the one that has it join.
fn is_known(member: NodeId, nodes: &watch::Receiver<Arc<KnownNodes>>) -> bool {
    let members = &nodes.borrow().members;
    members.is_empty() || members.iter().any(|known| known.node == member)
}

/// A connection to `host`, which says so when it takes one.
async fn connect(host: &str) -> io::Result<TcpStream> {
    let mut stream = TcpStream::connect((host, PORT)).await?;
    stream.read_u8().await?;
    Ok(stream)
}

/// Keep in `reached` when `member`, which runs on `host`, was last reached.
async fn probe(
    member: NodeId,
    host: &'static str,
    nodes: watch::Receiver<Arc<KnownNodes>>,
    reached: Shared<BTreeMap<NodeId, Option<Instant>>>,
) {
    loop {
        let tried = async {
            match is_known(member, &nodes) {
                true => connect(host).await.is_ok(),
                false => false,
            }
        };
        let tried = tokio::time::timeout(PROBE_INTERVAL, tried).await;
        let now = matches!(tried, Ok(true)).then(Instant::now);
        {
            let mut reached = reached.lock().unwrap();
            let last = reached.entry(member).or_default();
            *last = now.or(*last);
        }
        tokio::time::sleep(PROBE_INTERVAL).await;
    }
}

/// Read one request of the member `from` from `stream`, and send back what the host answers; a
/// request let go of gets none.
async fn answer(from: NodeId, mut stream: TcpStream, queue: mpsc::UnboundedSender<Incoming>) {
    if stream.write_u8(1).await.is_err() {
        return;
    }
    let Ok(request) = read(&mut stream).await else {
        return;
    };
    let (incoming, answered) = Incoming::new(from, request);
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
    /// Nothing is sent to a member that is seen to be out of reach. A request to one that is not
    /// reached any more, and not seen to be, goes unanswered until it is.
    async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        if let Some(LinkState::Apart(apart)) = self.states().remove(&member) {
            return Err(Unreached::Apart(Some(apart)));
        }
        let unanswered = |reason: String| Unreached::Unanswered { reason };
        let host = self.hosts.get(&member);
        let host = *host.ok_or_else(|| unanswered(format!("member {member} has no host")))?;
        let exchange = async {
            let mut stream = connect(host).await?;
            write(&mut stream, &request).await?;
            read(&mut stream).await
        };
        let answer: io::Result<_> = tokio::select! {
            answer = exchange => answer,
            () = tokio::time::sleep(LOST_AFTER) => Err(io::ErrorKind::TimedOut.into()),
        };
        match answer {
            Ok(answer) => Ok(answer),
            Err(error) => {
                self.until_lost(member).await;
                Err(unanswered(error.to_string()))
            }
        }
    }

    async fn incoming(&self) -> Option<Incoming> {
        self.incoming.lock().await.recv().await
    }

    fn states(&self) -> BTreeMap<NodeId, LinkState> {
        let state = |reached: &Option<Instant>| match reached {
            Some(reached) if reached.elapsed() < LOST_AFTER => LinkState::Connected,
            _ => LinkState::Apart(Apart::Dialing { failed: None }),
        };
        let reached = self.reached.lock().unwrap();
        reached
            .iter()
            .map(|(member, at)| (*member, state(at)))
            .collect()
    }

    fn relays(&self) -> BTreeMap<NodeId, crate::link::RelayState> {
        Unlinked.relays()
    }

    fn unserved(&self, own: &Member) -> crate::link::Unserved {
        Unlinked.unserved(own)
    }

    fn relay_pass(&self, expires_at: DateTime<Utc>) -> crate::membership::RelayPass {
        Unlinked.relay_pass(expires_at)
    }

    async fn relay_record(
        &self,
        url: RelayUrl,
        current: Option<&Relay>,
    ) -> Result<Relay, crate::link::RelayCertError> {
        Unlinked.relay_record(url, current).await
    }

    async fn applicant(&self) -> Option<Applicant> {
        None
    }

    async fn removed(&self) {
        std::future::pending().await
    }
}

type Shared<T> = Arc<std::sync::Mutex<T>>;

/// One node: its host's name, its database, and what its replica starts as.
#[derive(Clone)]
struct Node {
    host: &'static str,
    database: PathBuf,
    created_to: CreatedTo,
}
