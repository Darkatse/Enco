//! A second node joins a Space with a ticket, through the store and the secrets store: it
//! comes to hold the control plane, opens every secret, and follows what the founder goes on
//! to decide.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers fail by panicking"
)]
use crate::support::{Mesh, MeshLink, full_store, has_stopped, home_at, misses};
use enco_core::{
    Addresses, EndpointId, IdentityKey, Member, MemberKind, NodeId, RelayUrl, Scope, SealingKey,
    SecretName,
};
use enco_host::{
    Entrant, Following, FullNodeStore, Join, JoinAs, Joining, SpaceStore, StorePaths, SystemClock,
    link::{Apart, DialFailure},
    membership::{
        Applicant, Declaration, IssueError, JoinRefused, Membership, OwnRecord, Refusal,
        TicketRefused,
    },
    secrets::{Vault, VaultError, ensure_key_pair},
};
use enco_kernel::{
    Clock, Missing, OpenSecrets, SecretValue, SecretVersion, Secrets, Store, StoreError,
    Unavailable,
};
use enco_space::{RelayChange, SPACE_VERSION};
use rusqlite::Connection;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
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
            home: home_at(self.0.path()),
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
    fn entrant(&self, name: &str) -> Entrant {
        Entrant {
            name: name.parse().unwrap(),
            kind: MemberKind::full(ensure_key_pair(&self.key_file()).unwrap()),
            identity_key: IdentityKey::new(format!("identity key of {name}")),
            endpoint: EndpointId::new(format!("endpoint of {name}")),
            // Text only: the tests' links never dial. A ticket names it, so it is not empty.
            addresses: Addresses::new(["127.0.0.1:21000".parse().unwrap()]).unwrap(),
        }
    }

    /// The record of this home's node `node` under `name`.
    fn member(&self, node: NodeId, name: &str) -> Member {
        self.entrant(name).member(node)
    }

    /// Keep the database as it is now, for a node that is killed before it applies any more.
    fn keep(&self) -> PathBuf {
        let db = self.paths().db;
        let kept = db.with_file_name("kept.db");
        let now = Connection::open(&db).unwrap();
        now.execute("VACUUM INTO ?", [kept.to_str().unwrap()])
            .unwrap();
        kept
    }

    /// Have the node, which has stopped, been killed after it stored the last entries of the log
    /// and before it applied them: `kept` holds the entries, and nothing else follows them.
    fn kill_before_applying(&self, kept: PathBuf) {
        let db = self.paths().db;
        let left = Connection::open(&kept).unwrap();
        left.execute("ATTACH ? AS stored", [db.to_str().unwrap()])
            .unwrap();
        left.execute_batch(
            "INSERT INTO main.consensus_log SELECT * FROM stored.consensus_log
             WHERE log_index > (SELECT max(log_index) FROM main.consensus_log);
             DETACH stored;",
        )
        .unwrap();
        drop(left);
        std::fs::rename(kept, db).unwrap();
    }

    /// Open the store, start its replica over `mesh`, and open its secrets store, which follows
    /// what the store applies; `Membership`'s clock is `clock`.
    async fn serve(&self, mesh: &Mesh, clock: Arc<dyn Clock>) -> Serving {
        let opened = SpaceStore::open(self.paths()).await.unwrap();
        let link = mesh.link(opened.member().node);
        let store = full_store(opened, link.clone(), self.0.path()).await;
        let key_file = self.key_file();
        let vault = Vault::open(store.clone(), &key_file).await.unwrap();
        let vault = Arc::new(vault);
        let own_record = OwnRecord::new(store.space().clone(), link.clone());
        let membership = Membership::new(store.clone(), vault.clone(), link.clone(), clock);
        let membership = Arc::new(membership);
        let following = vault.clone().follow();
        Serving {
            link,
            store,
            vault,
            membership,
            own_record,
            following,
        }
    }
}

/// A clock the test sets.
struct TestClock(Mutex<chrono::DateTime<chrono::Utc>>);

impl Clock for TestClock {
    fn now(&self) -> chrono::DateTime<chrono::Utc> {
        *self.0.lock().unwrap()
    }
}

impl TestClock {
    fn start() -> Arc<Self> {
        Arc::new(Self(Mutex::new(chrono::Utc::now())))
    }

    fn set(&self, at: chrono::DateTime<chrono::Utc>) {
        *self.0.lock().unwrap() = at;
    }
}

/// The clock of a serving node that no test sets: the system's.
fn system_clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock)
}

/// A node that serves: its store with its replica running, and its secrets store.
struct Serving {
    link: Arc<MeshLink>,
    store: Arc<FullNodeStore>,
    vault: Arc<Vault>,
    membership: Arc<Membership>,
    own_record: OwnRecord,
    following: Following,
}

impl Serving {
    async fn set(&self, name: &str, value: &str) -> Result<SecretVersion, VaultError> {
        let value = SecretValue::new(value.into()).unwrap();
        let set = self.vault.set(secret(name), value, Scope::Space);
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

    /// Have `member` join through a ticket this node issues, as the daemon has applicants join.
    async fn join(&self, member: Member) -> Result<Arc<[Member]>, Refusal> {
        let issued = self.membership.issue_ticket().await.unwrap();
        self.present(issued.ticket.secret(), member).await
    }

    /// Present `secret` with the record `member`, as a node that holds the ticket does; the
    /// answer the host gives.
    async fn present(
        &self,
        secret: &enco_host::membership::TicketSecret,
        member: Member,
    ) -> Result<Arc<[Member]>, Refusal> {
        let (applicant, answered) = Applicant::new(secret, member);
        self.membership.join(applicant).await;
        answered.await.unwrap()
    }

    async fn stop(self) {
        self.following.shutdown().await.unwrap();
        self.link.close().await;
        self.store.close().await.unwrap();
    }
}

fn secret(name: &str) -> SecretName {
    name.parse().unwrap()
}

/// Found the Space of `home` with its node named `first`.
async fn found(home: &Home) -> Member {
    let (paths, entrant) = (home.paths(), || {
        Ok::<_, enco_host::OpenStoreError>(home.entrant("first"))
    });
    SpaceStore::found(&paths, entrant).await.unwrap()
}

/// The `Joining` of the store of `home`, which has not joined yet, entering under `name`.
async fn underway(home: &Home, name: &str) -> Joining {
    let paths = home.paths();
    let joining = SpaceStore::joining(&paths, JoinAs::FullNode, |_| {
        Ok::<_, enco_host::OpenStoreError>(home.entrant(name))
    });
    match joining.await.unwrap() {
        Join::Underway(joining) => joining,
        Join::Joined(_) => panic!("the store has not joined yet"),
    }
}

/// Have the store of `home`, whose node has joined the Space, take the Space's log.
async fn follow(home: &Home, mesh: &Mesh, name: &str) -> Option<Member> {
    let paths = home.paths();
    let joining = SpaceStore::joining(&paths, JoinAs::FullNode, |_| {
        Ok::<_, enco_host::OpenStoreError>(home.entrant(name))
    });
    let joining = match joining.await.unwrap() {
        // A store that holds its node's record already starts no replica.
        Join::Joined(member) => return Some(member),
        Join::Underway(joining) => joining,
    };
    let (link, never) = (mesh.link(joining.own().node), CancellationToken::new());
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
    let founder = first.serve(&mesh, system_clock()).await;
    founder.set("token", "before the join").await.unwrap();
    // A removed secret holds no value to seal to the new member.
    founder.set("gone", "removed").await.unwrap();
    let removed = founder.vault.remove(secret("gone"), Scope::Space);
    removed.await.unwrap();

    // The store is held exclusively until it is dropped, so the node's record is read here
    // and following opens it again.
    let member = underway(&second, "second").await.own().clone();
    let node = member.node;
    founder.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh, "second").await, Some(member.clone()));

    let joined = second.serve(&mesh, system_clock()).await;
    joined.opens("token", Some("before the join")).await;
    // What the founder decides from now on reaches the node that joined, sealed to both.
    founder.set("token", "after the join").await.unwrap();
    joined.opens("token", Some("after the join")).await;
    let removed = founder.vault.remove(secret("token"), Scope::Space);
    removed.await.unwrap();
    joined.opens("token", None).await;
    let control = founder.store.control_plane().await.unwrap();
    assert_eq!(joined.store.control_plane().await.unwrap(), control);
    assert_eq!(control.members.len(), 2);

    // The node that joined does not lead, and has a command decided all the same: it hands it
    // to the founder, and reads the decision in its own database.
    joined.set("token", "from the second").await.unwrap();
    founder.opens("token", Some("from the second")).await;
    assert_eq!(
        joined.store.control_plane().await.unwrap().members,
        founder.store.control_plane().await.unwrap().members
    );

    // Joining it again changes nothing; another record of it, and its name for another node,
    // are refused.
    founder.join(member.clone()).await.unwrap();
    let renamed = founder.join(second.member(node, "third")).await;
    let differs = Refusal::Join(JoinRefused::MemberDiffers { node });
    assert!(matches!(renamed, Err(refused) if refused == differs));
    let namesake = founder.join(second.member(NodeId::new(), "second")).await;
    let taken = Refusal::Join(JoinRefused::NameTaken {
        name: member.name.clone(),
    });
    assert!(matches!(namesake, Err(refused) if refused == taken));
    assert_eq!(
        founder.store.control_plane().await.unwrap().members,
        control.members
    );

    // A ticket the member that does not lead issues joins a third node through it, and that
    // node opens every secret; all three hold the same control plane.
    let third = Home::new();
    let member3 = underway(&third, "third").await.own().clone();
    joined.join(member3.clone()).await.unwrap();
    assert_eq!(follow(&third, &mesh, "third").await, Some(member3));
    let third = third.serve(&mesh, system_clock()).await;
    third.opens("token", Some("from the second")).await;
    let planes = [
        founder.store.control_plane().await.unwrap(),
        joined.store.control_plane().await.unwrap(),
        third.store.control_plane().await.unwrap(),
    ];
    assert_eq!(planes[0].members.len(), 3);
    assert!(planes.windows(2).all(|pair| pair[0] == pair[1]));

    third.stop().await;
    joined.stop().await;
    founder.stop().await;
}

#[tokio::test]
async fn a_join_cut_short_is_refused_until_it_is_taken_up_again() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;

    // The node gives up before it has joined the Space: its store holds no record of it.
    let joining = underway(&second, "second").await;
    let node = joining.own().node;
    let given_up = CancellationToken::new();
    given_up.cancel();
    let followed = joining.follow(mesh.link(node), &given_up);
    assert_eq!(followed.await.unwrap(), None);

    // That store neither serves nor founds a Space of its own.
    let opened = SpaceStore::open(second.paths()).await;
    assert!(matches!(
        opened,
        Err(enco_host::OpenStoreError::JoinUnfinished)
    ));
    let paths = second.paths();
    let entrant = || Ok::<_, enco_host::OpenStoreError>(second.entrant("second"));
    let founded = SpaceStore::found(&paths, entrant).await;
    assert!(matches!(
        founded,
        Err(enco_host::OpenStoreError::JoinUnfinished)
    ));
    // And a store that founded a Space does not join another; it does not even ask the entrant.
    founder.stop().await;
    let unnamed = |_| {
        Err(enco_host::OpenStoreError::Store(StoreError::backend(
            "no name is given",
        )))
    };
    let joining = SpaceStore::joining(&first.paths(), JoinAs::FullNode, unnamed).await;
    assert!(matches!(
        joining,
        Err(enco_host::OpenStoreError::CreatedToFound)
    ));

    // Taken up again, the join is finished by the same node.
    let founder = first.serve(&mesh, system_clock()).await;
    let member = second.member(node, "second");
    founder.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh, "second").await, Some(member.clone()));
    // A store that holds its node's record follows no further and starts no replica, and
    // joining it answers the record without asking the entrant.
    assert_eq!(
        follow(&second, &Mesh::default(), "second").await,
        Some(member.clone())
    );
    let joined = SpaceStore::joining(&second.paths(), JoinAs::FullNode, unnamed)
        .await
        .unwrap();
    assert!(matches!(joined, Join::Joined(held) if held == member));
    // And it founds no Space of its own.
    let paths = second.paths();
    let entrant = || Ok::<_, enco_host::OpenStoreError>(second.entrant("second"));
    let founded = SpaceStore::found(&paths, entrant).await;
    assert!(matches!(
        founded,
        Err(enco_host::OpenStoreError::CreatedToJoin)
    ));
    second.serve(&mesh, system_clock()).await.stop().await;
    founder.stop().await;
}

#[tokio::test]
async fn a_node_whose_sealing_key_cannot_be_read_does_not_join() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;

    // No secret holds a value, so nothing is sealed anew, and the key is read all the same.
    let member = Member {
        kind: MemberKind::full(SealingKey::new("not a key".into())),
        ..second.member(NodeId::new(), "second")
    };
    let joined = founder.join(member.clone()).await;
    assert!(matches!(&joined, Err(Refusal::Unable { .. })), "{joined:?}");
    assert_eq!(
        founder.store.control_plane().await.unwrap().members.len(),
        1
    );

    founder.stop().await;
}

// Several workers, as the daemon has. On one, the replica has said why it stopped before the
// node that follows it runs again, and none of this could fail.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_fails_to_apply_what_it_takes_says_why_and_lets_go_of_its_store() {
    for _ in 0..8 {
        let mesh = Mesh::default();
        let (first, second) = (Home::new(), Home::new());
        found(&first).await;
        let founder = first.serve(&mesh, system_clock()).await;
        let joining = underway(&second, "second").await;
        let node = joining.own().node;
        let db = Connection::open(second.paths().db).unwrap();
        db.execute_batch("CREATE TRIGGER reject_member BEFORE INSERT ON members BEGIN SELECT RAISE(FAIL, 'members unavailable'); END").unwrap();
        let joined = founder.join(second.member(node, "second"));
        joined.await.unwrap();

        // The replica takes the log, fails to apply it, and says what failed.
        let never = CancellationToken::new();
        let followed = joining.follow(mesh.link(node), &never);
        let followed = tokio::time::timeout(PATIENCE, followed).await.unwrap();
        assert!(
            matches!(&followed, Err(enco_host::OpenStoreError::Store(StoreError::Backend(reason)))
                if reason.contains("members unavailable")),
            "{followed:?}"
        );
        // It has ended and let go of the database by now: the store opens again.
        underway(&second, "second").await;
        founder.stop().await;
    }
}

#[tokio::test]
async fn a_store_whose_space_has_another_version_does_not_join() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;
    // The store is held exclusively until it is dropped, so the node's record is read here
    // and following opens it again.
    let member = underway(&second, "second").await.own().clone();
    founder.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh, "second").await, Some(member));
    founder.stop().await;

    // The store holds its node's record, so following it would start no replica.
    let db = Connection::open(second.paths().db).unwrap();
    let other = SPACE_VERSION.0 + 1;
    db.execute("UPDATE space SET version = ?", [other]).unwrap();
    let entrant = |_| Ok::<_, enco_host::OpenStoreError>(second.entrant("second"));
    let joining = SpaceStore::joining(&second.paths(), JoinAs::FullNode, entrant).await;
    assert!(matches!(
        joining,
        Err(enco_host::OpenStoreError::SpaceVersion { found, expected })
            if found == other && expected == SPACE_VERSION.0
    ));
}

#[tokio::test]
async fn the_first_node_to_use_a_ticket_joins_and_only_it_can_use_it() {
    let mesh = Mesh::default();
    let (first, second, third) = (Home::new(), Home::new(), Home::new());
    let clock = TestClock::start();
    found(&first).await;
    let founder = first.serve(&mesh, clock.clone()).await;
    let issued = founder.membership.issue_ticket().await.unwrap();

    let member = underway(&second, "second").await.own().clone();
    let members = founder
        .present(issued.ticket.secret(), member.clone())
        .await
        .unwrap();
    assert_eq!(members.len(), 2);
    assert!(members.contains(&member));

    // Another node with the same ticket is refused, and the members are unchanged.
    let other = underway(&third, "third").await.own().clone();
    let answered = founder.present(issued.ticket.secret(), other).await;
    assert_eq!(answered, Err(Refusal::Ticket(TicketRefused::UsedByAnother)));
    assert_eq!(
        founder.store.control_plane().await.unwrap().members.len(),
        2
    );

    // The first node again, after the lifetime has passed: the lifetime bounds only the
    // first use.
    clock.set(issued.expires_at + chrono::Duration::seconds(1));
    let answered = founder.present(issued.ticket.secret(), member).await;
    assert!(answered.is_ok());
    assert_eq!(
        founder.store.control_plane().await.unwrap().members.len(),
        2
    );

    founder.stop().await;
}

#[tokio::test]
async fn an_expired_or_unknown_ticket_lets_no_node_join() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    let clock = TestClock::start();
    found(&first).await;
    let founder = first.serve(&mesh, clock.clone()).await;
    let issued = founder.membership.issue_ticket().await.unwrap();

    // Past its lifetime, an unused ticket is expired.
    clock.set(issued.expires_at + chrono::Duration::seconds(1));
    let member = underway(&second, "second").await.own().clone();
    let answered = founder
        .present(issued.ticket.secret(), member.clone())
        .await;
    assert_eq!(answered, Err(Refusal::Ticket(TicketRefused::Expired)));

    // A secret never issued is unknown.
    let never_issued = enco_host::membership::TicketSecret::generate();
    let answered = founder.present(&never_issued, member).await;
    assert_eq!(answered, Err(Refusal::Ticket(TicketRefused::Unknown)));
    assert_eq!(
        founder.store.control_plane().await.unwrap().members.len(),
        1
    );

    founder.stop().await;
}

#[tokio::test]
async fn a_node_that_declares_no_address_issues_no_ticket() {
    let first = Home::new();
    let paths = first.paths();
    let founder = || {
        let mut entrant = first.entrant("first");
        entrant.addresses = Addresses::default();
        Ok::<_, enco_host::OpenStoreError>(entrant)
    };
    SpaceStore::found(&paths, founder).await.unwrap();
    let mesh = Mesh::default();
    let serving = first.serve(&mesh, system_clock()).await;
    let issued = serving.membership.issue_ticket().await;
    assert!(matches!(issued, Err(IssueError::Undialable)));
    serving.stop().await;
}

#[tokio::test]
async fn two_declarations_made_at_once_both_stand() {
    let first = Home::new();
    let node = found(&first).await.node;
    let mesh = Mesh::default();
    let serving = first.serve(&mesh, system_clock()).await;
    let addresses = Addresses::new(["127.0.0.1:21001".parse().unwrap()]).unwrap();
    let url: RelayUrl = "https://relay.example.com".parse().unwrap();

    let issuing = mesh.pause_issuing();
    let relay = serving.own_record.declare(Declaration {
        relay: RelayChange::Run(url.clone()),
        ..Declaration::default()
    });
    let address = async {
        // The declaration of a relay is under way when the one of an address is made and recorded.
        issuing.reached.notified().await;
        let declared = serving.own_record.declare(Declaration {
            addresses: Some(addresses.clone()),
            ..Declaration::default()
        });
        let declared = declared.await;
        issuing.resume.notify_one();
        declared
    };
    let (relay, address) = tokio::join!(relay, address);
    relay.unwrap();
    address.unwrap();

    let members = serving.store.control_plane().await.unwrap().members;
    let own = members.iter().find(|member| member.node == node).unwrap();
    assert_eq!(own.addresses, addresses);
    assert_eq!(own.relay.as_ref().map(|relay| &relay.url), Some(&url));
    serving.stop().await;
}

#[tokio::test]
async fn an_entrant_that_cannot_be_given_creates_no_store() {
    let home = Home::new();
    let unnamed = |_| {
        Err(enco_host::OpenStoreError::Store(StoreError::backend(
            "no name is given",
        )))
    };
    let joining = SpaceStore::joining(&home.paths(), JoinAs::FullNode, unnamed).await;
    assert!(joining.is_err());
    assert!(!home.paths().db.exists());
}

#[tokio::test]
async fn a_member_parted_from_the_leader_knows_why_the_control_plane_takes_no_command() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;
    let leader = founder.store.member().node;
    let member = underway(&second, "second").await.own().clone();
    founder.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh, "second").await, Some(member.clone()));
    let joined = second.serve(&mesh, system_clock()).await;
    // A ticket issued before the pair parts, for the holder that is answered while it is
    // parted.
    let ticket = joined.membership.issue_ticket().await.unwrap();
    let node = member.node;

    // Parted with a plain failure: nothing of the command happened.
    mesh.part(node, leader, Apart::Dialing { failed: None });
    let set = joined.set("token", "while apart").await;
    assert!(
        matches!(
            &set,
            Err(VaultError::Control(enco_kernel::ControlError::Unavailable(unavailable)))
                if *unavailable == misses("first", Missing::NotConnected)
        ),
        "{set:?}"
    );
    // The store itself says the same: whom it misses, read from this node's own database.
    assert_eq!(
        joined.store.space().unavailable(),
        Some(misses("first", Missing::NotConnected))
    );
    // A ticket's holder is answered that the member cannot have it join; it is free to try
    // another member or this one later.
    let third = Home::new();
    let hopeful = third.member(NodeId::new(), "third");
    let answer = joined.present(ticket.ticket.secret(), hopeful).await;
    assert!(matches!(&answer, Err(Refusal::Unable { .. })), "{answer:?}");
    // This node's own secrets are written all the while.
    joined
        .vault
        .set(
            secret("kept_here"),
            SecretValue::new("still works".into()).unwrap(),
            Scope::Node,
        )
        .await
        .unwrap();
    // Mended, the same command goes through, and the control plane takes commands again.
    mesh.mend(node, leader);
    joined.set("token", "after the mend").await.unwrap();
    founder.opens("token", Some("after the mend")).await;

    // Parted with a latest failure of another Space version, each end of the pair reads the
    // versions out of it.
    let (ours, theirs) = (SPACE_VERSION, enco_space::SpaceVersion(SPACE_VERSION.0 + 1));
    let failure = DialFailure::SpaceVersion { ours, theirs };
    let versions = Missing::SpaceVersion {
        ours: ours.0,
        theirs: theirs.0,
    };
    for apart in [
        Apart::Dialing {
            failed: Some(failure.clone()),
        },
        Apart::Awaited {
            failed: Some(failure.clone()),
        },
    ] {
        mesh.part(node, leader, apart);
        let set = joined.set("token", "across versions").await;
        assert!(
            matches!(
                &set,
                Err(VaultError::Control(enco_kernel::ControlError::Unavailable(unavailable)))
                    if *unavailable == misses("first", versions.clone())
            ),
            "{set:?}"
        );
        mesh.mend(node, leader);
    }

    joined.stop().await;
    founder.stop().await;
}

// Several workers, as the daemon has: the member's submit waits on the leader's answer while
// the leader's replica stops.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_leader_that_stopped_took_nothing_and_one_holding_the_command_leaves_it_unknown() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;
    let member = underway(&second, "second").await.own().clone();
    founder.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh, "second").await, Some(member.clone()));
    let joined = second.serve(&mesh, system_clock()).await;

    // The log does not reach the member, or it could learn the decision from its own copy before
    // the leader answers.
    let (leader, node) = (founder.store.member().node, member.node);
    mesh.part(leader, node, Apart::Dialing { failed: None });
    // The leader's replica takes the member's command and stops applying it: the decision is not
    // known, and the command may yet take effect when the host runs again.
    let db = Connection::open(first.paths().db).unwrap();
    db.execute_batch("CREATE TRIGGER reject_secret BEFORE INSERT ON secrets BEGIN SELECT RAISE(FAIL, 'secrets unavailable'); END").unwrap();
    let set = joined.set("token", "in hand").await;
    assert!(
        matches!(
            &set,
            Err(VaultError::Control(
                enco_kernel::ControlError::DecisionUnknown { .. }
            ))
        ),
        "{set:?}"
    );

    // Its replica has ended by now, and takes nothing: what the member hands over now, nothing
    // happened to, and it reads so.
    let set = joined.set("token", "after the stop").await;
    assert!(
        matches!(
            &set,
            Err(VaultError::Control(enco_kernel::ControlError::Unavailable(unavailable)))
                if has_stopped("first", unavailable)
        ),
        "{set:?}"
    );

    joined.stop().await;
    founder.stop().await;
}

/// A member whose replica stops while it waits for a decision gives the replica's own reason:
/// the decision reaches it no more, though the leader may have taken it. From then on it hands over
/// nothing: whatever became of a command, it would not learn.
#[tokio::test(start_paused = true)]
async fn a_member_whose_replica_stops_while_it_waits_for_a_decision_says_why() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;
    let member = underway(&second, "second").await.own().clone();
    founder.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh, "second").await, Some(member));
    let joined = second.serve(&mesh, system_clock()).await;

    let db = Connection::open(second.paths().db).unwrap();
    db.execute_batch("CREATE TRIGGER reject_secret BEFORE INSERT ON secrets BEGIN SELECT RAISE(FAIL, 'secrets unavailable'); END").unwrap();
    let set = joined.set("token", "in hand").await;
    assert!(
        matches!(
            &set,
            Err(VaultError::Control(
                enco_kernel::ControlError::DecisionUnknown { reason, .. }
            )) if reason.contains("secrets unavailable")
        ),
        "{set:?}"
    );
    founder.opens("token", Some("in hand")).await;

    let decided = founder.store.applied().borrow().unwrap();
    let set = joined.set("token", "after the stop").await;
    assert!(
        matches!(
            &set,
            Err(VaultError::Control(enco_kernel::ControlError::Unavailable(
                Unavailable::Stopped { reason }
            ))) if reason.contains("secrets unavailable")
        ),
        "{set:?}"
    );
    // The next command follows the last one that the leader took before.
    founder.set("token", "next").await.unwrap();
    assert_eq!(*founder.store.applied().borrow(), Some(decided + 1));

    joined.stop().await;
    founder.stop().await;
}

/// A member killed after it stored the last entries of the log, and before it applied them,
/// applies them once it runs again: nothing more has to be decided for that.
#[tokio::test(start_paused = true)]
async fn a_member_killed_before_it_applied_the_last_entries_applies_them_once_it_runs_again() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;
    let member = underway(&second, "second").await.own().clone();
    founder.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh, "second").await, Some(member));
    let kept = second.keep();

    let joined = second.serve(&mesh, system_clock()).await;
    founder.set("token", "the last").await.unwrap();
    joined.opens("token", Some("the last")).await;
    // The clock moves only once nothing is left to run: by then the leader has the member's
    // answer, and sends these entries no more.
    tokio::time::sleep(Duration::from_millis(1)).await;
    joined.stop().await;

    second.kill_before_applying(kept);

    let joined = second.serve(&mesh, system_clock()).await;
    joined.opens("token", Some("the last")).await;

    joined.stop().await;
    founder.stop().await;
}

/// The only node that votes has applied all that was decided by the time it serves, though it did
/// not found the Space and was killed before it applied the last of it.
#[tokio::test(start_paused = true)]
async fn the_only_voter_serves_with_all_that_was_decided() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;
    let member = underway(&second, "second").await.own().clone();
    founder.join(member.clone()).await.unwrap();
    follow(&second, &mesh, "second").await;
    let joined = second.serve(&mesh, system_clock()).await;
    let alone = [member.name];
    let named = founder.membership.set_voters(&alone).await.unwrap();
    assert!(!named.changing);
    joined.set("token", "before").await.unwrap();
    let kept = second.keep();
    joined.set("token", "the last").await.unwrap();
    let decided = *joined.store.applied().borrow();
    joined.stop().await;
    founder.stop().await;
    second.kill_before_applying(kept);

    let joined = second.serve(&mesh, system_clock()).await;
    assert!(*joined.store.applied().borrow() >= decided);
    joined.stop().await;
}

/// Wait until `store`'s control plane has applied past `applied`; fails the test if it never
/// does.
async fn until_applied_past(store: &FullNodeStore, applied: u64) {
    let mut watch = Store::applied(store);
    let reached = watch.wait_for(|index| index.is_some_and(|index| index > applied));
    tokio::time::timeout(PATIENCE, reached)
        .await
        .unwrap()
        .unwrap();
}

/// A set whose records change before it is decided is prepared again: what it was sealed to
/// is who the members are when it is decided.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_set_that_crosses_a_join_is_prepared_again() {
    let mesh = Mesh::default();
    let (first, second, third) = (Home::new(), Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;
    let member = underway(&second, "second").await.own().clone();
    founder.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh, "second").await, Some(member.clone()));
    let joined = second.serve(&mesh, system_clock()).await;
    let leader = founder.store.member().node;

    // Parted only leader to member, the member's database lags: the join is decided on the
    // leader, and the member prepares its set from the members of before the join.
    mesh.part(leader, member.node, Apart::Dialing { failed: None });
    let member3 = underway(&third, "third").await.own().clone();
    founder.join(member3.clone()).await.unwrap();
    let applied = founder.store.applied().borrow().unwrap();
    let setting = tokio::spawn({
        let vault = joined.vault.clone();
        async move {
            vault
                .set(
                    secret("token"),
                    SecretValue::new("crossing".into()).unwrap(),
                    Scope::Space,
                )
                .await
        }
    });
    // The leader takes the member's first attempt and decides it outdated, for the members
    // changed first; mended once it is applied, the decisions reach the member together.
    until_applied_past(&founder.store, applied).await;
    mesh.mend(leader, member.node);
    let version = tokio::time::timeout(PATIENCE, setting)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(version.scope, Scope::Space);

    // The set was prepared again for the members as they are: the node that joined opens it.
    assert_eq!(follow(&third, &mesh, "third").await, Some(member3));
    let third = third.serve(&mesh, system_clock()).await;
    founder.opens("token", Some("crossing")).await;
    joined.opens("token", Some("crossing")).await;
    third.opens("token", Some("crossing")).await;

    third.stop().await;
    joined.stop().await;
    founder.stop().await;
}

/// A join whose records change before it is decided is prepared again: the secrets are sealed
/// anew from the versions the control plane holds when it is decided.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_join_that_crosses_a_set_is_prepared_again() {
    let mesh = Mesh::default();
    let (first, second, third) = (Home::new(), Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;
    founder.set("token", "before the part").await.unwrap();
    let member = underway(&second, "second").await.own().clone();
    founder.join(member.clone()).await.unwrap();
    assert_eq!(follow(&second, &mesh, "second").await, Some(member.clone()));
    let joined = second.serve(&mesh, system_clock()).await;
    joined.opens("token", Some("before the part")).await;
    let leader = founder.store.member().node;

    // Parted only leader to member: the set is decided on the leader, and the member prepares
    // the join from the secrets of before the set.
    mesh.part(leader, member.node, Apart::Dialing { failed: None });
    founder.set("token", "in between").await.unwrap();
    let applied = founder.store.applied().borrow().unwrap();
    let member3 = underway(&third, "third").await.own().clone();
    let joining = tokio::spawn({
        let (membership, member3) = (joined.membership.clone(), member3.clone());
        async move {
            let issued = membership.issue_ticket().await.unwrap();
            let (applicant, answered) = Applicant::new(issued.ticket.secret(), member3);
            membership.join(applicant).await;
            answered.await.unwrap()
        }
    });
    // The leader takes the member's first attempt and decides it outdated, for the secrets
    // changed first; mended once it is applied, the decisions reach the member together.
    until_applied_past(&founder.store, applied).await;
    mesh.mend(leader, member.node);
    tokio::time::timeout(PATIENCE, joining)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    // The join was prepared again from the records as they are: the node that joined opens
    // the value set in between.
    assert_eq!(follow(&third, &mesh, "third").await, Some(member3));
    let third = third.serve(&mesh, system_clock()).await;
    third.opens("token", Some("in between")).await;

    third.stop().await;
    joined.stop().await;
    founder.stop().await;
}

/// A join that the founder decides and then stops before the Raft group takes the node in is
/// answered as joined, and the founder's next start takes the node into the group: it takes the
/// log without presenting the ticket again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_join_cut_short_after_its_decision_is_joined_and_finished_at_the_next_start() {
    let mesh = Mesh::default();
    let (first, second) = (Home::new(), Home::new());
    found(&first).await;
    let founder = first.serve(&mesh, system_clock()).await;
    let member = underway(&second, "second").await.own().clone();
    let issued = founder.membership.issue_ticket().await.unwrap();

    // The join is the founder's next entry. The change of the Raft group after it cannot be
    // written, so the founder's replica stops with the group as it was.
    let join = founder.store.applied().borrow().unwrap() + 1;
    {
        let db = Connection::open(first.paths().db).unwrap();
        db.execute_batch(&format!(
            "CREATE TRIGGER fail_group BEFORE INSERT ON consensus_log WHEN NEW.log_index > {join} \
             BEGIN SELECT RAISE(FAIL, 'log unavailable'); END"
        ))
        .unwrap();
    }

    let members = founder
        .present(issued.ticket.secret(), member.clone())
        .await
        .unwrap();
    assert!(members.contains(&member));
    // The join does not wait for the group, so a command does: none is recorded any more, and it
    // comes back once the replica has ended.
    founder.set("token", "too late").await.unwrap_err();
    assert!(matches!(
        founder.store.space().unavailable(),
        Some(Unavailable::Stopped { .. })
    ));

    founder.stop().await;
    {
        let db = Connection::open(first.paths().db).unwrap();
        db.execute_batch("DROP TRIGGER fail_group").unwrap();
    }

    // Only the founder's start can take the node into the group now.
    let founder = first.serve(&mesh, system_clock()).await;
    assert_eq!(follow(&second, &mesh, "second").await, Some(member));
    founder.stop().await;
}
