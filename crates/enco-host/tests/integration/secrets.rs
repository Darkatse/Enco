//! The vault through the real store: what it publishes, what it refuses, and what it needs to
//! open.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{self, open_store};
use enco_core::{Scope, SecretName};
use enco_host::{
    FullNodeStore,
    key_file::KeyError,
    secrets::{Vault, VaultError, ensure_key_pair},
};
use enco_kernel::{SecretState, SecretValue, SecretVersion, Secrets};
use std::{path::Path, sync::Arc};

fn name(name: &str) -> SecretName {
    name.parse().unwrap()
}

fn value(value: &str) -> SecretValue {
    SecretValue::new(value.into()).unwrap()
}

async fn open(root: &Path) -> (Arc<FullNodeStore>, Vault) {
    let store = Arc::new(open_store(root).await);
    let vault = Vault::open(store.clone(), &support::key_file(root))
        .await
        .unwrap();
    (store, vault)
}

/// The value and version `name` resolves to in the set `vault` published last.
fn published(vault: &Vault, name: &str) -> Option<(String, SecretVersion)> {
    let secrets = vault.current();
    let secret = secrets.get(&self::name(name))?;
    Some((secret.value.expose().to_owned(), secret.version))
}

#[tokio::test]
async fn a_space_secret_is_published_and_still_open_after_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vault) = open(dir.path()).await;
    let set = vault.set(name("token"), value("first"), Scope::Space);
    let version = set.await.unwrap();
    let space = |number| SecretVersion {
        scope: Scope::Space,
        number,
    };
    assert_eq!(version, space(1));
    assert_eq!(published(&vault, "token"), Some(("first".into(), space(1))));
    drop(vault);
    support::close(store).await;

    let (store, vault) = open(dir.path()).await;
    assert_eq!(published(&vault, "token"), Some(("first".into(), space(1))));
    let secrets = vault.current();
    let listed = secrets.listed();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].scope, listed[0].version, &listed[0].state),
        (Scope::Space, 1, &SecretState::Open)
    );
    assert!(
        listed[0]
            .members
            .iter()
            .any(|node| node.as_str() == support::NODE)
    );
    drop(vault);
    support::close(store).await;
}

#[tokio::test]
async fn a_name_holds_a_value_in_one_scope_on_a_node() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vault) = open(dir.path()).await;
    let scopes = [
        ("kept_here", Scope::Node, Scope::Space),
        ("shared", Scope::Space, Scope::Node),
    ];
    for (secret, first, second) in scopes {
        vault.set(name(secret), value("one"), first).await.unwrap();
        let refused = vault.set(name(secret), value("two"), second).await;
        assert!(
            matches!(refused, Err(VaultError::HeldElsewhere { scope, .. }) if scope == first),
            "{refused:?}"
        );
        let (kept, version) = published(&vault, secret).unwrap();
        assert_eq!((kept.as_str(), version.scope), ("one", first));
    }
    drop(vault);
    support::close(store).await;
}

#[tokio::test]
async fn a_removed_secret_is_absent_and_its_next_set_counts_on() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vault) = open(dir.path()).await;
    for scope in [Scope::Space, Scope::Node] {
        let secret = match scope {
            Scope::Space => "shared",
            Scope::Node => "kept_here",
        };
        vault.set(name(secret), value("one"), scope).await.unwrap();
        vault.remove(name(secret), scope).await.unwrap();
        assert_eq!(published(&vault, secret), None);
        let removed_again = vault.remove(name(secret), scope).await;
        assert!(
            matches!(removed_again, Err(VaultError::NoSecret { .. })),
            "{removed_again:?}"
        );
        // A set and a removal came before, so the value is the third version.
        let version = vault.set(name(secret), value("two"), scope).await.unwrap();
        let third = SecretVersion { scope, number: 3 };
        assert_eq!(version, third);
        assert_eq!(published(&vault, secret), Some(("two".into(), third)));
    }
    drop(vault);
    support::close(store).await;
}

#[tokio::test]
async fn a_value_that_does_not_open_leaves_the_others_and_can_be_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vault) = open(dir.path()).await;
    let set = vault.set(name("shared"), value("one"), Scope::Space);
    set.await.unwrap();
    let set = vault.set(name("kept_here"), value("one"), Scope::Node);
    set.await.unwrap();
    drop(vault);
    support::close(store).await;
    let db = rusqlite::Connection::open(dir.path().join("enco.db")).unwrap();
    db.execute("UPDATE node_secrets SET ciphertext = 'not sealed'", [])
        .unwrap();
    drop(db);

    let (store, vault) = open(dir.path()).await;
    assert_eq!(published(&vault, "kept_here"), None);
    assert!(published(&vault, "shared").is_some());
    let secrets = vault.current();
    let listed = secrets.listed();
    let unopenable = listed.iter().find(|row| row.name == name("kept_here"));
    assert!(
        matches!(
            unopenable.map(|row| &row.state),
            Some(SecretState::Unopenable { .. })
        ),
        "{listed:?}"
    );
    let set = vault.set(name("kept_here"), value("two"), Scope::Node);
    let own = SecretVersion {
        scope: Scope::Node,
        number: 2,
    };
    assert_eq!(set.await.unwrap(), own);
    assert_eq!(published(&vault, "kept_here"), Some(("two".into(), own)));
    drop(vault);
    support::close(store).await;
}

#[tokio::test]
async fn with_the_control_plane_stopped_only_the_nodes_own_secrets_can_be_set() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vault) = open(dir.path()).await;
    let sql = rusqlite::Connection::open(dir.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_secret BEFORE INSERT ON secrets BEGIN SELECT RAISE(FAIL, 'secrets unavailable'); END").unwrap();
    // The replica takes the set, fails to apply it, and stops.
    let set = vault.set(name("shared"), value("one"), Scope::Space);
    assert!(set.await.is_err());
    sql.execute_batch("DROP TRIGGER reject_secret").unwrap();
    let set = vault.set(name("shared"), value("one"), Scope::Space);
    let refused = set.await;
    assert!(
        matches!(
            refused,
            Err(VaultError::Control(enco_kernel::ControlError::Unavailable(
                enco_kernel::Unavailable::Stopped { .. },
            )))
        ),
        "{refused:?}"
    );
    assert_eq!(published(&vault, "shared"), None);
    let set = vault.set(name("kept_here"), value("one"), Scope::Node);
    let own = SecretVersion {
        scope: Scope::Node,
        number: 1,
    };
    assert_eq!(set.await.unwrap(), own);
    assert_eq!(published(&vault, "kept_here"), Some(("one".into(), own)));
    drop((sql, vault));
    support::close(store).await;
}

#[tokio::test]
async fn a_vault_opens_only_with_the_key_its_member_record_names() {
    let dir = tempfile::tempdir().unwrap();
    let key_file = support::key_file(dir.path());
    let store = Arc::new(open_store(dir.path()).await);

    let other = dir.path().join("other.key");
    ensure_key_pair(&other).unwrap();
    std::fs::rename(&other, &key_file).unwrap();
    let refused = Vault::open(store.clone(), &key_file).await;
    assert!(
        matches!(&refused, Err(VaultError::Key(KeyError::Mismatch { path })) if *path == key_file),
        "{:?}",
        refused.err()
    );

    std::fs::remove_file(&key_file).unwrap();
    let refused = Vault::open(store.clone(), &key_file).await;
    assert!(
        matches!(&refused, Err(VaultError::Key(KeyError::Missing { path })) if *path == key_file),
        "{:?}",
        refused.err()
    );
    support::close(store).await;
}
