//! Two nodes of one Space over a mesh, each with a kernel: the fixture for what members do
//! together.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers fail by panicking"
)]
use super::*;
use enco_host::{
    Entrant, Following, Join, JoinAs, Joining, SystemClock,
    development::{Applied, Development},
    link::Apart,
    membership::{Applicant, Membership, OwnRecord},
    secrets::Vault,
    status::give_reports,
};
use std::collections::BTreeMap;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

pub const PATIENCE: Duration = Duration::from_secs(30);

pub fn paths(root: &Path) -> StorePaths {
    StorePaths {
        home: home_at(root),
        db: root.join("enco.db"),
        blobs: root.join("blobs"),
        artifacts: root.join("artifacts"),
    }
}

fn entrant(root: &Path, name: &str) -> Entrant {
    Entrant {
        name: name.parse().unwrap(),
        kind: MemberKind::full(
            enco_host::secrets::ensure_key_pair(&root.join("secrets.key")).unwrap(),
        ),
        identity_key: IdentityKey::new(format!("identity key of {name}")),
        endpoint: EndpointId::new(format!("endpoint of {name}")),
        addresses: Addresses::new(["127.0.0.1:21000".parse().unwrap()]).unwrap(),
    }
}

/// A node with a kernel over a mesh-linked store: the pieces a scene acts on, and its home,
/// which must live until the test ends.
pub struct Node {
    pub kernel: Arc<Kernel>,
    pub store: Arc<FullNodeStore>,
    pub development: Arc<Development>,
    pub membership: Arc<Membership>,
    pub own_record: OwnRecord,
    pub vault: Arc<Vault>,
    pub following: Following,
    /// Keeps unedited Space units in this node's home in step with accepted registrations.
    pub home_following: Following,
    /// Holds the commands that go on after the calls that started them.
    pub background: Arc<BackgroundCommands>,
    /// Answers what the other nodes ask this one about Sessions, and runs the calls they send.
    pub answering: Following,
    /// Gives the other members this node's report.
    pub reporting: Following,
    /// What the node loads code with: a scene inserts the bytes a plugin it registers has.
    pub runtime: Arc<ScriptedRuntime>,
    link: Arc<MeshLink>,
    home: TempDir,
}

impl Node {
    /// The node's home directory.
    pub fn root(&self) -> &Path {
        self.home.path()
    }

    /// Wait until this node has applied the control plane as far as `other` has.
    pub async fn follows(&self, other: &Node) {
        let there = *other.store.applied().borrow();
        let mut applied = self.store.applied();
        let reached = applied.wait_for(|here| *here >= there);
        tokio::time::timeout(PATIENCE, reached)
            .await
            .unwrap()
            .unwrap();
    }

    /// The node's status page, read as `self_status` and `enco status` read it.
    pub async fn status(&self) -> enco_host::status::Status {
        current_status(
            self.root(),
            &self.development,
            &self.kernel,
            &self.store,
            &self.background,
        )
        .await
    }

    /// Shut the node down; its home, which outlives it.
    pub async fn stop(self) -> TempDir {
        self.home_following.shutdown().await.unwrap();
        self.kernel.shutdown().await.unwrap();
        drop(self.kernel);
        self.answering.shutdown().await.unwrap();
        self.reporting.shutdown().await.unwrap();
        self.background.shutdown().await.unwrap();
        self.following.shutdown().await.unwrap();
        self.link.close().await;
        self.store.close().await.unwrap();
        self.home
    }
}

/// Register what the home of `node` holds beyond what is registered.
pub async fn apply(node: &Node) -> Applied {
    node.development
        .apply(
            node.kernel.registry(),
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap()
}

/// Write `document` as the `config.toml` of `node`.
pub fn write_configuration(node: &Node, document: &serde_json::Value) {
    let text = toml::to_string(document).unwrap();
    std::fs::write(node.root().join("config.toml"), text).unwrap();
}

/// Wait until `node` has applied what `other` has and has tried to follow the latest registration;
/// how it then stands.
///
/// The node tries by itself, and publishes what it runs after a try that leaves it behind as well.
pub async fn caught_up(node: &Node, other: &Node) -> RegistryStatus {
    node.follows(other).await;
    let registry = node.kernel.registry();
    let latest = node.store.control_plane().await.unwrap().registration;
    let mut views = registry.subscribe();
    let tried = async {
        loop {
            views.borrow_and_update();
            let status = registry.status().await.unwrap();
            let stayed = status.behind.as_ref().map(|behind| behind.latest);
            if Some(status.followed) == latest || stayed == latest {
                return status;
            }
            views.changed().await.unwrap();
        }
    };
    tokio::time::timeout(PATIENCE, tried).await.unwrap()
}

/// Wait until `node` has applied what `other` has and a pass of its home following has ended
/// for that registration.
pub async fn home_followed(node: &Node, other: &Node) {
    node.follows(other).await;
    let latest = node.store.control_plane().await.unwrap().registration;
    let mut tried = node.development.tried();
    tokio::time::timeout(PATIENCE, tried.wait_for(|at| *at >= latest))
        .await
        .unwrap()
        .unwrap();
}

/// Open the home at `root`, serve its store over the mesh, and start its vault and kernel.
pub async fn start(mesh: &Mesh, home: TempDir, provider: Arc<dyn Provider>) -> Node {
    let runtime = factory_runtime(fixture(provider, ScriptedProvider::new(vec![])));
    start_with(mesh, home, runtime).await
}

/// As [`start`], loading code with `runtime`.
pub async fn start_with(mesh: &Mesh, home: TempDir, runtime: Arc<ScriptedRuntime>) -> Node {
    start_on(mesh, home, runtime, FACTORY_BYTES).await
}

/// As [`start_with`], on a host that ships `factory` as the fixture's factory code.
pub async fn start_on(
    mesh: &Mesh,
    home: TempDir,
    runtime: Arc<ScriptedRuntime>,
    factory: &'static [u8],
) -> Node {
    let root = home.path();
    let opened = SpaceStore::open(paths(root)).await.unwrap();
    let node = opened.member().node;
    let link = mesh.link(node);
    let store = full_store(opened, link.clone(), root).await;
    let vault = Arc::new(
        Vault::open(store.clone(), &root.join("secrets.key"))
            .await
            .unwrap(),
    );
    let membership = Arc::new(Membership::new(
        store.clone(),
        vault.clone(),
        link.clone(),
        Arc::new(SystemClock),
    ));
    let own_record = OwnRecord::new(store.space().clone(), link.clone());
    let following = vault.clone().follow();
    let deps = registry_deps(store.clone(), runtime.clone(), factory);
    let (development, registry) = open_home(root, store.clone(), deps, configuration()).await;
    let home_following = development.clone().follow(registry.clone());
    let development_tools = Some(development.clone());
    let background = background_commands(&store, root);
    let deps = kernel_deps_with(
        root,
        store.clone(),
        registry,
        None,
        development_tools,
        background.clone(),
    );
    let deps = KernelDeps {
        clock: runtime_clock(),
        ..deps.await
    };
    let kernel = Arc::new(Kernel::start(deps).await.unwrap());
    let answering = enco_host::answer_questions(kernel.clone(), &store);
    let reporting = give_reports(
        store.space().clone(),
        Some(kernel.registry().clone()),
        machine(),
    );
    Node {
        kernel,
        store,
        development,
        membership,
        own_record,
        vault,
        following,
        home_following,
        background,
        answering,
        reporting,
        runtime,
        link,
        home,
    }
}

/// Have `founder` make the node of `root` a member under `name`; its store has not heard of it.
pub async fn admitted(founder: &Node, root: &Path, name: &str) -> Joining {
    admit(founder, root, name, JoinAs::FullNode).await
}

/// As [`admitted`], for a node that joins as `join_as`.
async fn admit(founder: &Node, root: &Path, name: &str, join_as: JoinAs) -> Joining {
    let entrant = |join_as| {
        let full = entrant(root, name);
        Ok::<_, enco_host::OpenStoreError>(match join_as {
            JoinAs::FullNode => full,
            JoinAs::Witness => Entrant {
                kind: MemberKind::Witness,
                ..full
            },
        })
    };
    let paths = paths(root);
    let joining = SpaceStore::joining(&paths, join_as, entrant).await.unwrap();
    let joining = match joining {
        Join::Underway(joining) => joining,
        Join::Joined(_) => panic!("the store has not joined yet"),
    };
    let member = joining.own().clone();
    let issued = founder.membership.issue_ticket().await.unwrap();
    let (applicant, answered) = Applicant::new(issued.ticket.secret(), member);
    founder.membership.join(applicant).await;
    answered.await.unwrap().unwrap();
    joining
}

/// Have the node of `root` join `founder`'s Space under `name`; its store is not open yet.
pub async fn join(mesh: &Mesh, founder: &Node, root: &Path, name: &str) {
    follow(mesh, admitted(founder, root, name).await).await;
}

/// Have the node of `root` join `founder`'s Space as a witness under `name`; its store is not open
/// yet.
pub async fn join_as_witness(mesh: &Mesh, founder: &Node, root: &Path, name: &str) {
    follow(mesh, admit(founder, root, name, JoinAs::Witness).await).await;
}

/// Have the node of `joining`, which is a member, take the Space's log until it holds its record.
async fn follow(mesh: &Mesh, joining: Joining) {
    let never = CancellationToken::new();
    let link = mesh.link(joining.own().node);
    let followed = joining.follow(link, &never);
    tokio::time::timeout(PATIENCE, followed)
        .await
        .unwrap()
        .unwrap();
}

/// Found a Space in a new home and start its node.
pub async fn founded(mesh: &Mesh, provider: Arc<dyn Provider>) -> Node {
    let runtime = factory_runtime(fixture(provider, ScriptedProvider::new(vec![])));
    founded_with(mesh, runtime).await
}

/// As [`founded`], loading code with `runtime`.
pub async fn founded_with(mesh: &Mesh, runtime: Arc<ScriptedRuntime>) -> Node {
    let home = tempfile::tempdir().unwrap();
    let entrant = entrant(home.path(), "first");
    SpaceStore::found(&paths(home.path()), || {
        Ok::<_, enco_host::OpenStoreError>(entrant)
    })
    .await
    .unwrap();
    start_with(mesh, home, runtime).await
}

/// Found a Space on the first node, join the second to it, and start a kernel on each.
pub async fn two_nodes(
    first_provider: Arc<dyn Provider>,
    second_provider: Arc<dyn Provider>,
) -> (Mesh, Node, Node) {
    let mesh = Mesh::default();
    let first = founded(&mesh, first_provider).await;
    let second_home = tempfile::tempdir().unwrap();
    join(&mesh, &first, second_home.path(), "second").await;
    let second = start(&mesh, second_home, second_provider).await;
    (mesh, first, second)
}

/// The Log of `session` as `node` has it; none while the node has no such Session.
///
/// A child is there once the commit that created it has come, and one that was created in a fork
/// goes with it.
pub async fn log_if_known(node: &Node, session: SessionId) -> Option<Vec<Entry>> {
    match node.store.log(session, None).await {
        Err(StoreError::UnknownSession(_)) => None,
        log => Some(log.unwrap()),
    }
}

/// Every Session `node` knows with its Log, which both nodes have alike once the first followed.
pub async fn known(node: &Node) -> BTreeMap<SessionId, (SessionRecord, Vec<Entry>)> {
    let mut known = BTreeMap::new();
    for KnownSession { session, .. } in node.store.sessions().await.unwrap() {
        if let Some(log) = log_if_known(node, session.id).await {
            known.insert(session.id, (session, log));
        }
    }
    known
}

/// Wait until `copy` knows every Session as `holder` does.
///
/// The holder may still be at work, so both are read again after each change to the copy: between
/// two reads, the copy may go past any one state of the holder.
pub async fn followed(copy: &Node, holder: &Node) {
    let mut changes = copy.store.log_changes();
    let reached = async {
        while known(copy).await != known(holder).await {
            changes.next().await;
        }
    };
    tokio::time::timeout(PATIENCE, reached).await.unwrap();
}

/// Part both ways the nodes ask each other.
pub fn part(mesh: &Mesh, first: &Node, second: &Node) {
    let (a, b) = (first.store.member().node, second.store.member().node);
    mesh.part(a, b, Apart::Dialing { failed: None });
    mesh.part(b, a, Apart::Dialing { failed: None });
}

/// Mend both ways again.
pub fn mend(mesh: &Mesh, first: &Node, second: &Node) {
    let (a, b) = (first.store.member().node, second.store.member().node);
    mesh.mend(a, b);
    mesh.mend(b, a);
}
