//! A second node joins a Space through the store and the secrets store: it comes to hold the
//! control plane, opens every secret, and follows what the founder goes on to decide.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::Mesh;
use enco_core::{
    Addresses, EndpointId, IdentityKey, Member, NodeId, SealingKey, SecretName, SecretScope,
};
use enco_host::{
    Following, Founder, SqliteStore, StorePaths,
    secrets::{JoinRefused, SealError, Vault, VaultError, ensure_key_pair},
};
use enco_kernel::{OpenSecrets, SecretValue, SecretVersion, Secrets, Store, StoreError};
use enco_space::SPACE_VERSION;
use rusqlite::Connection;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

/// How long a test waits for what must happen before it fails; no test waits it out.
const PATIENCE: Duration = Duration::from_secs(30);

/// One node's home: its store and the key it receives secrets with.
struct Home(TempDir);

impl Home {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn paths(&self) -> StorePaths {
        StorePaths {
            db: self.0.path().join("enco.db"),
            blobs: self.0.path().join("blobs"),
            artifacts: self.0.path().join("artifacts"),
        }
    }

    fn key_file(&self) -> PathBuf {
        self.0.path().join("secrets.key")
    }

    /// What the node named `name` brings to a Space: the key it receives secrets with, and
    /// keys for the link that are text the host does not read.
    fn founder(&self, name: &str) -> Founder {
        Founder {
            name: name.parse().unwrap(),
            sealing_key: ensure_key_pair(&self.key_file()).unwrap(),
            identity_key: IdentityKey::new(format!("identity key of {name}")),
            endpoint: EndpointId::new(format!("endpoint of {name}")),
            addresses: Addresses::default(),
        }
    }

    /// The record of this home's node `node` under `name`.
    fn member(&self, node: NodeId, name: &str) -> Member {
        let Founder {
            name,
            sealing_key,
            identity_key,
            endpoint,
            addresses,
        } = self.founder(name);
        Member {
            node,
            name,
            sealing_key,
            identity_key,
            endpoint,
            addresses,
        }
    }

    /// Open the store, start its voter over `mesh`, and open its secrets store, which follows
    /// what the store applies.
    async fn serve(&self, mesh: &Mesh) -> Serving {
        let opened = SqliteStore::open(self.paths()).await.unwrap();
        let link = mesh.link(opened.member().node);
        let store = opened.serve(link, self.0.path().join("workspace"));
        let store = Arc::new(store.await.unwrap());
        let key_file = self.key_file();
        let vault = Vault::open(store.clone(), &key_file).await.unwrap();
        let vault = Arc::new(vault);
        let following = vault.clone().follow();
        Serving {
            store,
            vault,
            following,
        }
    }
}

/// A node that serves: its store with its voter running, and its secrets store.
struct Serving {
    store: Arc<SqliteStore>,
    vault: Arc<Vault>,
    following: Following,
}

impl Serving {
    async fn set(&self, name: &str, value: &str) -> Result<SecretVersion, VaultError> {
        let value = SecretValue::new(value.into()).unwrap();
        let set = self.vault.set(secret(name), value, SecretScope::Space);
        set.await
    }

    /// Wait until the set this node publishes resolves `name` to `value`.
    async fn opens(&self, name: &str, value: Option<&str>) {
        let mut published = self.vault.subscribe();
        let name = secret(name);
        let resolved = |secrets: &Arc<OpenSecrets>| {
            secrets.get(&name).map(|secret| secret.value.expose()) == value
        };
        let opened = published.wait_for(resolved);
        tokio::time::timeout(PATIENCE, opened)
            .await
            .unwrap()
            .unwrap();
    }

    async fn stop(self) {
        self.following.shutdown().await.unwrap();
        self.store.close().await.unwrap();
    }
}

fn secret(name: &str) -> SecretName {
    name.parse().unwrap()
}

/// Found the Space of `home` with its node named `first`.
async fn found(home: &Home) -> Member {
    let (paths, founder) = (home.paths(), || Ok::<_, StoreError>(home.founder("first")));
    SqliteStore::found(&paths, founder).await.unwrap()
}

/// Have the store of `home`, whose node has joined the Space, take the Space's log.
async fn follow(home: &Home, mesh: &Mesh) -> Option<Member> {
    let joining = SqliteStore::joining(&home.paths()).await.unwrap();
    let (link, never) = (mesh.link(joining.node()), CancellationToken::new());
    let followed = joining.follow(link, &never);
    tokio::time::timeout(PATIENCE, followed)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn a_node_that_joins_holds_the_control_plane_and_opens_every_secret() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh).await;
    founder.set("token", "before the join").await.unwrap();
    // A removed secret holds no value to seal to the new member.
    founder.set("gone", "removed").await.unwrap();
    let removed = founder.vault.remove(secret("gone"), SecretScope::Space);
    removed.await.unwrap();

    let node = SqliteStore::joining(&second.paths()).await.unwrap().node();
    let member = second.member(node, "second");
    founder.vault.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh).await, Some(member.clone()));

    let joined = second.serve(&mesh).await;
    joined.opens("token", Some("before the join")).await;
    // What the founder decides from now on reaches the node that joined, sealed to both.
    founder.set("token", "after the join").await.unwrap();
    joined.opens("token", Some("after the join")).await;
    let removed = founder.vault.remove(secret("token"), SecretScope::Space);
    removed.await.unwrap();
    joined.opens("token", None).await;
    let control = founder.store.control_plane().await.unwrap();
    assert_eq!(joined.store.control_plane().await.unwrap(), control);
    assert_eq!(control.members.len(), 2);

    // The node that joined does not vote, and so takes no command.
    assert!(joined.set("token", "from the second").await.is_err());
    assert_eq!(founder.store.control_plane().await.unwrap(), control);

    // Joining it again changes nothing; another record of it, and its name for another node,
    // are refused.
    founder.vault.join(member.clone()).await.unwrap();
    let renamed = founder.vault.join(second.member(node, "third")).await;
    let differs = JoinRefused::MemberDiffers { node };
    assert!(matches!(renamed, Err(VaultError::Join(refused)) if refused == differs));
    let namesake = founder
        .vault
        .join(second.member(NodeId::new(), "second"))
        .await;
    let taken = JoinRefused::NameTaken {
        name: member.name.clone(),
    };
    assert!(matches!(namesake, Err(VaultError::Join(refused)) if refused == taken));
    assert_eq!(
        founder.store.control_plane().await.unwrap().members,
        control.members
    );

    joined.stop().await;
    founder.stop().await;
}

#[tokio::test]
async fn a_join_cut_short_is_refused_until_it_is_taken_up_again() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh).await;

    // The node gives up before it has joined the Space: its store holds no record of it.
    let joining = SqliteStore::joining(&second.paths()).await.unwrap();
    let node = joining.node();
    let given_up = CancellationToken::new();
    given_up.cancel();
    let followed = joining.follow(mesh.link(node), &given_up);
    assert_eq!(followed.await.unwrap(), None);

    // That store neither serves nor founds a Space of its own.
    let opened = SqliteStore::open(second.paths()).await;
    assert!(matches!(opened, Err(StoreError::JoinUnfinished)));
    let paths = second.paths();
    let refounded = || Ok::<_, StoreError>(second.founder("second"));
    let founded = SqliteStore::found(&paths, refounded).await;
    assert!(matches!(founded, Err(StoreError::JoinUnfinished)));
    // And a store that founded a Space does not join another.
    founder.stop().await;
    let joining = SqliteStore::joining(&first.paths()).await;
    assert!(matches!(joining, Err(StoreError::CreatedToFound)));

    // Taken up again, the join is finished by the same node.
    let founder = first.serve(&mesh).await;
    let member = second.member(node, "second");
    founder.vault.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh).await, Some(member.clone()));
    // A store that holds its node's record follows no further and starts no voter.
    assert_eq!(follow(&second, &Mesh::default()).await, Some(member));
    second.serve(&mesh).await.stop().await;
    founder.stop().await;
}

#[tokio::test]
async fn a_node_whose_sealing_key_cannot_be_read_does_not_join() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh).await;

    // No secret holds a value, so nothing is sealed anew, and the key is read all the same.
    let member = Member {
        sealing_key: SealingKey::new("not a key".into()),
        ..second.member(NodeId::new(), "second")
    };
    let joined = founder.vault.join(member.clone()).await;
    assert!(
        matches!(joined, Err(VaultError::Seal(SealError::Key { node, .. })) if node == member.node)
    );
    assert_eq!(
        founder.store.control_plane().await.unwrap().members.len(),
        1
    );

    founder.stop().await;
}

// Several workers, as the daemon has. On one, the voter has said why it stopped before the node
// that follows it runs again, and none of this could fail.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_fails_to_apply_what_it_takes_says_why_and_lets_go_of_its_store() {
    for _ in 0..8 {
        let mesh = Mesh::default();
        let (first, second) = (Home::new(), Home::new());
        found(&first).await;
        let founder = first.serve(&mesh).await;
        let joining = SqliteStore::joining(&second.paths()).await.unwrap();
        let node = joining.node();
        let db = Connection::open(second.paths().db).unwrap();
        db.execute_batch("CREATE TRIGGER reject_member BEFORE INSERT ON members BEGIN SELECT RAISE(FAIL, 'members unavailable'); END").unwrap();
        let joined = founder.vault.join(second.member(node, "second"));
        joined.await.unwrap();

        // The voter takes the log, fails to apply it, and says what failed.
        let never = CancellationToken::new();
        let followed = joining.follow(mesh.link(node), &never);
        let followed = tokio::time::timeout(PATIENCE, followed).await.unwrap();
        assert!(
            matches!(&followed, Err(StoreError::ControlPlaneStopped { reason })
                if reason.contains("members unavailable")),
            "{followed:?}"
        );
        // It has ended and let go of the database by now: the store opens again.
        SqliteStore::joining(&second.paths()).await.unwrap();
        founder.stop().await;
    }
}

#[tokio::test]
async fn a_store_whose_space_has_another_version_does_not_join() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh).await;
    let node = SqliteStore::joining(&second.paths()).await.unwrap().node();
    let member = second.member(node, "second");
    founder.vault.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh).await, Some(member));
    founder.stop().await;

    // The store holds its node's record, so following it would start no voter.
    let db = Connection::open(second.paths().db).unwrap();
    let other = SPACE_VERSION.0 + 1;
    db.execute("UPDATE space SET version = ?", [other]).unwrap();
    let joining = SqliteStore::joining(&second.paths()).await;
    assert!(matches!(
        joining,
        Err(StoreError::SpaceVersion { found, expected })
            if found == other && expected == SPACE_VERSION.0
    ));
}
