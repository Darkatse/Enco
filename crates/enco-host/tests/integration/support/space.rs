//! Two nodes of one Space over a mesh, each with a kernel: the fixture for what members do
//! together.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers fail by panicking"
)]
use super::*;
use enco_host::{
    Entrant, Following, Join, Joining, SystemClock,
    development::{Applied, Development},
    membership::{Applicant, Membership},
    secrets::Vault,
};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

pub const PATIENCE: Duration = Duration::from_secs(30);

pub fn paths(root: &Path) -> StorePaths {
    StorePaths {
        db: root.join("enco.db"),
        blobs: root.join("blobs"),
        artifacts: root.join("artifacts"),
    }
}

fn entrant(root: &Path, name: &str) -> Entrant {
    Entrant {
        name: name.parse().unwrap(),
        sealing_key: enco_host::secrets::ensure_key_pair(&root.join("secrets.key")).unwrap(),
        identity_key: IdentityKey::new(format!("identity key of {name}")),
        endpoint: EndpointId::new(format!("endpoint of {name}")),
        addresses: Addresses::new(["127.0.0.1:21000".parse().unwrap()]).unwrap(),
    }
}

/// A node with a kernel over a mesh-linked store: the pieces a scene acts on, and its home,
/// which must live until the test ends.
pub struct Node {
    pub kernel: Kernel,
    pub store: Arc<SqliteStore>,
    pub development: Arc<Development>,
    pub membership: Arc<Membership>,
    pub vault: Arc<Vault>,
    pub following: Following,
    /// Keeps unedited Space units in this node's home in step with accepted registrations.
    pub home_following: Following,
    /// Gives the node's report to the others that ask for it.
    pub reporting: Following,
    /// What the node loads code with: a scene inserts the bytes a plugin it registers has.
    pub runtime: Arc<ScriptedRuntime>,
    home: TempDir,
}

impl Node {
    /// The node's home directory.
    pub fn root(&self) -> &Path {
        self.home.path()
    }

    /// Wait until this node has applied the control plane as far as `other` has.
    pub async fn follows(&self, other: &Node) {
        let control = other.store.control_plane().await.unwrap();
        let mut applied = self.store.applied();
        let reached = async {
            loop {
                applied.borrow_and_update();
                if self.store.control_plane().await.unwrap() == control {
                    return;
                }
                applied.changed().await.unwrap();
            }
        };
        tokio::time::timeout(PATIENCE, reached).await.unwrap();
    }

    /// The node's status page, read as `self_status` and `enco status` read it.
    pub async fn status(&self) -> enco_host::status::Status {
        current_status(self.root(), &self.development, &self.kernel, &self.store).await
    }

    /// Shut the node down; its home, which outlives it.
    pub async fn stop(self) -> TempDir {
        self.home_following.shutdown().await.unwrap();
        self.kernel.shutdown().await.unwrap();
        drop(self.kernel);
        self.reporting.shutdown().await.unwrap();
        self.following.shutdown().await.unwrap();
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

/// Wait until `node` has applied what `other` has and has tried to catch up; how it then
/// stands.
///
/// The node tries by itself, which nothing announces when it stays behind, so the scene asks
/// for a try of its own: that one has ended when this returns.
pub async fn caught_up(node: &Node, other: &Node) -> RegistryStatus {
    node.follows(other).await;
    let _stayed = catch_up(node.kernel.registry()).await;
    node.kernel.registry().status().await.unwrap()
}

/// Wait until `node` runs the configuration `registration` brought, by its own try.
///
/// No other try is asked for, as [`caught_up`] does: two at once may each call a service that the
/// node comes to use.
pub async fn runs(node: &Node, registration: RegistrationId) {
    let mut views = node.kernel.registry().subscribe();
    let runs = views.wait_for(|view| view.config.registration == registration);
    tokio::time::timeout(PATIENCE, runs).await.unwrap().unwrap();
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
    let opened = SqliteStore::open(paths(root)).await.unwrap();
    let node = opened.member().node;
    let link = mesh.link(node);
    let store = Arc::new(
        opened
            .serve(link.clone(), root.join("workspace"))
            .await
            .unwrap(),
    );
    let vault = Arc::new(
        Vault::open(store.clone(), &root.join("secrets.key"))
            .await
            .unwrap(),
    );
    let membership = Arc::new(Membership::new(
        store.clone(),
        vault.clone(),
        link,
        Arc::new(SystemClock),
    ));
    let following = vault.clone().follow();
    let deps = registry_deps(store.clone(), runtime.clone(), factory);
    let (development, registry) = open_home(root, store.clone(), deps, configuration()).await;
    let home_following = development.clone().follow(registry.clone());
    let reporting = enco_host::status::answer(store.clone(), registry.clone());
    let deps = kernel_deps(
        root,
        store.clone(),
        registry,
        None,
        Some(development.clone()),
    )
    .await;
    let kernel = Kernel::start(deps).await.unwrap();
    Node {
        kernel,
        store,
        development,
        membership,
        vault,
        following,
        home_following,
        reporting,
        runtime,
        home,
    }
}

/// Have `founder` make the node of `root` a member under `name`; its store has not heard of it.
pub async fn admitted(founder: &Node, root: &Path, name: &str) -> Joining {
    let joining = SqliteStore::joining(&paths(root), || {
        Ok::<_, enco_host::OpenStoreError>(entrant(root, name))
    })
    .await
    .unwrap();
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
    let joining = admitted(founder, root, name).await;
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
    SqliteStore::found(&paths(home.path()), || {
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
