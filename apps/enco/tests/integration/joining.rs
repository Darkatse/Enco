//! A second node joins a Space over the real link, composed as the daemon composes a node: the
//! store gives the members, the link is bound from them, and the voter runs over the link.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use enco_core::{Addresses, Member, NodeId, SecretScope};
use enco_host::{
    Following, Founder, SqliteStore, StorePaths,
    secrets::{Vault, ensure_key_pair},
};
use enco_kernel::{SecretValue, Secrets, StoreError};
use enco_link::{IrohLink, KeyFiles, Keys};
use enco_space::SPACE_VERSION;
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicU16, Ordering},
    },
    time::Duration,
};
use tempfile::TempDir;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// One node's home: its store, and its keys for secrets and for the link.
struct Home(TempDir);

impl Home {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn store(&self) -> StorePaths {
        StorePaths {
            db: self.0.path().join("enco.db"),
            blobs: self.0.path().join("blobs"),
            artifacts: self.0.path().join("artifacts"),
        }
    }

    fn link_keys(&self) -> KeyFiles {
        KeyFiles {
            identity: self.0.path().join("identity.key"),
            endpoint: self.0.path().join("endpoint.key"),
        }
    }

    /// What this home's node brings to a Space under `name`, with keys created as `enco init`
    /// creates them.
    fn founder(&self, name: &str, addresses: &[SocketAddr]) -> Founder {
        let link = Keys::ensure(&self.link_keys()).unwrap();
        Founder {
            name: name.parse().unwrap(),
            sealing_key: ensure_key_pair(&self.0.path().join("secrets.key")).unwrap(),
            identity_key: link.identity_key,
            endpoint: link.endpoint,
            addresses: Addresses::new(addresses.iter().copied()).unwrap(),
        }
    }

    async fn link(&self, own: &Member, members: watch::Receiver<Arc<[Member]>>) -> Arc<IrohLink> {
        let keys = Keys::open(&self.link_keys(), own).unwrap();
        let link = IrohLink::bind(keys, SPACE_VERSION, members);
        Arc::new(link.await.unwrap())
    }

    /// Serve as the daemon does: open the store, bind the link from its members, start the
    /// voter over the link, and open the secrets store, which follows what is applied.
    async fn serve(&self) -> Serving {
        let opened = SqliteStore::open(self.store()).await.unwrap();
        let link = self.link(opened.member(), opened.members()).await;
        let store = opened.serve(link.clone(), self.0.path().join("workspace"));
        let store = Arc::new(store.await.unwrap());
        let key_file = self.0.path().join("secrets.key");
        let vault = Arc::new(Vault::open(store.clone(), &key_file).await.unwrap());
        Serving {
            following: vault.clone().follow(),
            vault,
            link,
            store,
        }
    }
}

struct Serving {
    store: Arc<SqliteStore>,
    link: Arc<IrohLink>,
    vault: Arc<Vault>,
    following: Following,
}

impl Serving {
    async fn set(&self, value: &str) {
        let value = SecretValue::new(value.into()).unwrap();
        let set = self
            .vault
            .set("token".parse().unwrap(), value, SecretScope::Space);
        set.await.unwrap();
    }

    /// Wait until the secret this node publishes has `value`.
    async fn opens(&self, value: &str) {
        let mut published = self.vault.subscribe();
        let opened = published.wait_for(|secrets| {
            let token = secrets.get(&"token".parse().unwrap());
            token.is_some_and(|secret| secret.value.expose() == value)
        });
        within(opened).await.unwrap();
    }

    async fn stop(self) {
        self.following.shutdown().await.unwrap();
        self.link.close().await.unwrap();
        self.store.close().await.unwrap();
    }
}

/// What `step` gives, which it must within a bound no run comes near.
async fn within<T>(step: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), step)
        .await
        .unwrap()
}

/// A loopback address for a node to declare, at a port that is free and stays free until the
/// node binds it.
///
/// The ports lie below the range the system assigns from, and each is handed out once. So no
/// socket that asks the system for a port, in this process or another, takes one in between.
fn free_address() -> SocketAddr {
    static HANDED_OUT: AtomicU16 = AtomicU16::new(0);
    // Processes that run at once start apart.
    let start = u16::try_from(std::process::id() % 100).unwrap() * 100;
    loop {
        let port = 20_000 + (start + HANDED_OUT.fetch_add(1, Ordering::Relaxed)) % 10_000;
        if UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok() {
            return (Ipv4Addr::LOCALHOST, port).into();
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_joins_over_the_link_and_follows_what_the_founder_decides() {
    let (first, second) = (Home::new(), Home::new());
    let founder = || Ok::<_, StoreError>(first.founder("first", &[free_address()]));
    let founded = SqliteStore::found(&first.store(), founder).await.unwrap();
    let founder = first.serve().await;
    founder.set("before the join").await;

    // The node that joins has no record in its own store yet: it knows the founder's, as its
    // invitation would give it, and its own.
    let joining = SqliteStore::joining(&second.store()).await.unwrap();
    let Founder {
        name,
        sealing_key,
        identity_key,
        endpoint,
        addresses,
    } = second.founder("second", &[]);
    let member = Member {
        node: joining.node(),
        name,
        sealing_key,
        identity_key,
        endpoint,
        addresses,
    };
    let (_known, members) = watch::channel([founded, member.clone()].into());
    let link = second.link(&member, members).await;
    founder.vault.join(member.clone()).await.unwrap();
    let never = CancellationToken::new();
    let followed = joining.follow(link.clone(), &never);
    assert_eq!(within(followed).await.unwrap(), Some(member));
    link.close().await.unwrap();
    drop(link);

    let joined = second.serve().await;
    joined.opens("before the join").await;
    founder.set("after the join").await;
    joined.opens("after the join").await;
    let node: NodeId = joined.store.member().node;
    assert!(founder.link.standings().contains_key(&node));
    joined.stop().await;
    founder.stop().await;
}
