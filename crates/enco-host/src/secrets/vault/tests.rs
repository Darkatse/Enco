//! How the records a store holds resolve on a node.
use super::{Resolved, resolve};
use crate::store::StoredSecrets;
use enco_core::{EndpointId, IdentityKey, Member, NodeId, SealingKey, SecretName, SecretScope};
use enco_kernel::SecretVersion;
use enco_space::{Sealed, SecretRecord};

/// This node and one other member, by identity.
fn members() -> (NodeId, NodeId, Vec<Member>) {
    let (here, other) = (NodeId::new(), NodeId::new());
    let member = |node, name: &str| Member {
        node,
        name: name.parse().unwrap(),
        sealing_key: SealingKey::new(format!("key of {name}")),
        identity_key: IdentityKey::new(format!("identity key of {name}")),
        endpoint: EndpointId::new(format!("endpoint of {name}")),
        addresses: Default::default(),
        relay: None,
    };
    let members = vec![member(here, "here"), member(other, "other")];
    (here, other, members)
}

fn record(name: &str, version: u64, sealed: Option<(&[NodeId], &str)>) -> SecretRecord {
    SecretRecord {
        name: name.parse().unwrap(),
        version,
        sealed: sealed.map(|(to, ciphertext)| Sealed {
            to: to.iter().copied().collect(),
            ciphertext: ciphertext.into(),
        }),
    }
}

fn row<'a>(
    name: &'a SecretName,
    scope: SecretScope,
    number: u64,
    members: &[&str],
    resolves: Option<&'a str>,
) -> Resolved<'a> {
    Resolved {
        name,
        version: SecretVersion { scope, number },
        members: members.iter().map(|name| name.parse().unwrap()).collect(),
        resolves,
    }
}

#[test]
fn this_nodes_own_secret_wins_over_the_spaces_of_its_name() {
    let (here, other, members) = members();
    let stored = StoredSecrets {
        members,
        space: vec![record("token", 3, Some((&[here, other], "space")))],
        local: vec![record("token", 1, Some((&[here], "local")))],
    };
    let token: SecretName = "token".parse().unwrap();
    assert_eq!(
        resolve(&stored, here),
        [
            row(&token, SecretScope::Space, 3, &["here", "other"], None),
            row(&token, SecretScope::Local, 1, &["here"], Some("local")),
        ]
    );
}

#[test]
fn a_space_secret_not_sealed_to_this_node_is_not_used_here() {
    let (here, other, members) = members();
    let stored = StoredSecrets {
        members,
        space: vec![
            record("elsewhere", 1, Some((&[other], "theirs"))),
            record("shared", 2, Some((&[here, other], "ours"))),
        ],
        local: vec![],
    };
    let (elsewhere, shared) = ("elsewhere".parse().unwrap(), "shared".parse().unwrap());
    assert_eq!(
        resolve(&stored, here),
        [
            row(&elsewhere, SecretScope::Space, 1, &["other"], None),
            row(
                &shared,
                SecretScope::Space,
                2,
                &["here", "other"],
                Some("ours")
            ),
        ]
    );
}

#[test]
fn a_removed_secret_has_no_row() {
    let (here, other, members) = members();
    let stored = StoredSecrets {
        members,
        space: vec![record("token", 2, None)],
        local: vec![record("kept_here", 4, None)],
    };
    assert_eq!(resolve(&stored, here), []);
    assert_eq!(resolve(&stored, other), []);
    // A removed local secret leaves the Space's of its name to this node.
    let stored = StoredSecrets {
        space: vec![record("token", 1, Some((&[here, other], "space")))],
        local: vec![record("token", 2, None)],
        ..stored
    };
    let token: SecretName = "token".parse().unwrap();
    assert_eq!(
        resolve(&stored, here),
        [row(
            &token,
            SecretScope::Space,
            1,
            &["here", "other"],
            Some("space")
        )]
    );
}
