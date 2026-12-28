//! A secret's value reaches neither the database, with its log of commands, nor a snapshot of
//! the control plane.
use super::super::{FullNodeStore, OpenStoreError, SpaceStore, StorePaths, control};
use crate::{
    Entrant,
    clock::RuntimeClock,
    link::Unlinked,
    secrets::{Vault, ensure_key_pair},
};
use enco_core::{EndpointId, Home, IdentityKey, MemberKind, Scope};
use enco_kernel::SecretValue;
use std::sync::Arc;

#[tokio::test]
async fn a_value_is_in_neither_the_database_nor_a_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let paths = || StorePaths {
        home: Home::new(dir.path().into()).unwrap(),
        db: dir.path().join("enco.db"),
        blobs: dir.path().join("blobs"),
        artifacts: dir.path().join("artifacts"),
    };
    let key_file = dir.path().join("secrets.key");
    let sealing_key = ensure_key_pair(&key_file).unwrap();
    SpaceStore::found(&paths(), || {
        Ok::<_, OpenStoreError>(Entrant {
            name: "test-node".parse().unwrap(),
            kind: MemberKind::full(sealing_key),
            identity_key: IdentityKey::new("identity key of test-node".into()),
            endpoint: EndpointId::new("endpoint of test-node".into()),
            addresses: Default::default(),
        })
    })
    .await
    .unwrap();
    let opened = SpaceStore::open(paths()).await.unwrap();
    let space = opened
        .serve(Arc::new(Unlinked), RuntimeClock::start())
        .await
        .unwrap();
    let store = FullNodeStore::over(space, dir.path().join("workspace"));
    let store = Arc::new(store.await.unwrap());
    let vault = Vault::open(store.clone(), &key_file).await.unwrap();
    let value = "a value that no file holds";
    for (name, scope) in [("shared", Scope::Space), ("kept_here", Scope::Node)] {
        let secret = SecretValue::new(value.into()).unwrap();
        let set = vault.set(name.parse().unwrap(), secret, scope);
        set.await.unwrap();
    }
    let holds = |bytes: &[u8]| {
        bytes
            .windows(value.len())
            .any(|bytes| bytes == value.as_bytes())
    };

    // The written pages are in the log beside the database while the store is open.
    let wal = dir.path().join("enco.db-wal");
    assert!(std::fs::metadata(&wal).unwrap().len() > 0);
    for file in [paths().db, wal] {
        assert!(!holds(&std::fs::read(&file).unwrap()), "{}", file.display());
    }
    let snapshot = store.database.read(control::snapshot);
    let snapshot = snapshot.await.unwrap();
    // The snapshot carries the Space's secret, sealed.
    let secrets: Vec<_> = snapshot
        .iter()
        .filter_map(|write| match write {
            control::TableWrite::Control(write) => match write.as_ref() {
                enco_space::ControlWrite::Secret(secret) => Some(secret),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert!(matches!(&secrets[..], [secret] if secret.sealed.is_some()));
    assert!(!format!("{snapshot:?}").contains(value));

    drop(vault);
    store.close().await.unwrap();
    assert!(!holds(&std::fs::read(paths().db).unwrap()));
}
