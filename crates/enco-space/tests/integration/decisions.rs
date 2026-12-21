//! What the control plane decides for a command, and the rows the decision adds.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use enco_core::{Addresses, IfTaken, NodeId, SessionRef};
use enco_space::{
    ArchiveRootRejection, Archived, Command, CommandBody, Control, ControlWrite,
    CreateRootRejection, Decided, Decision, FoundRejection, JoinRejection, Joined, Outcome,
    RegisterRejection, RemoveSecretRejection, Root, SPACE_VERSION, SecretRecord,
    SetReachabilityRejection, SetSecretRejection,
};
use std::collections::BTreeSet;

fn create(number: u32, root: Root, if_taken: IfTaken) -> Command {
    command(number, CommandBody::CreateRoot { root, if_taken })
}

fn archive(number: u32, root: u32) -> Command {
    let (root, at) = (session(root), at(50));
    command(number, CommandBody::ArchiveRoot { root, at })
}

/// How `control` decides `command`, with the rows the decision adds folded into it.
fn decide_and_fold(control: &mut Control, command: &Command) -> Decided {
    let decided = control.decide(&command.body);
    let (_, writes) = decided.clone().into_parts();
    for write in writes {
        control.fold(write).unwrap();
    }
    decided
}

#[test]
fn a_taken_name_is_reused_or_suffixed_until_its_archive_frees_it() {
    let node: NodeId = id(100);
    let listed = |session, name| {
        Decided::CreateRoot(Outcome::Accepted {
            value: id(session),
            writes: vec![ControlWrite::Root(root(session, name, node))],
        })
    };
    let mut control = Control::default();
    decide_and_fold(&mut control, &found(1));

    let first = create(2, root(10, "main", node), IfTaken::Reuse);
    assert_eq!(decide_and_fold(&mut control, &first), listed(10, "main"));

    // Reuse answers with the holder and lists nothing.
    let reuse = create(3, root(11, "main", node), IfTaken::Reuse);
    assert_eq!(
        decide_and_fold(&mut control, &reuse),
        Decided::CreateRoot(Outcome::Accepted {
            value: session(10),
            writes: Vec::new(),
        })
    );

    // Suffix lists the new root under the first free numbered name.
    for (number, new, name) in [(4, 12, "main-2"), (5, 13, "main-3")] {
        let suffix = create(number, root(new, "main", node), IfTaken::Suffix);
        assert_eq!(decide_and_fold(&mut control, &suffix), listed(new, name));
    }

    let archived = ControlWrite::ArchiveRoot {
        root: session(10),
        at: at(50),
    };
    assert_eq!(
        decide_and_fold(&mut control, &archive(6, 10)),
        Decided::ArchiveRoot(Outcome::Accepted {
            value: Archived::Now,
            writes: vec![archived],
        })
    );
    assert_eq!(
        decide_and_fold(&mut control, &archive(7, 10)),
        Decided::ArchiveRoot(Outcome::Accepted {
            value: Archived::Already,
            writes: Vec::new(),
        })
    );
    assert_eq!(
        decide_and_fold(&mut control, &archive(8, 99)),
        Decided::ArchiveRoot(Outcome::Rejected(ArchiveRootRejection::UnknownRoot))
    );

    // The archived root keeps its entry and gave up its name.
    let again = create(9, root(14, "main", node), IfTaken::Suffix);
    assert_eq!(decide_and_fold(&mut control, &again), listed(14, "main"));
    let listed_twice = create(10, root(10, "other", node), IfTaken::Reuse);
    assert_eq!(
        decide_and_fold(&mut control, &listed_twice),
        Decided::CreateRoot(Outcome::Rejected(CreateRootRejection::AlreadyExists))
    );
}

#[test]
fn a_space_is_founded_once_and_accepts_nothing_before() {
    let node: NodeId = id(100);
    let mut control = Control::default();
    let early = create(1, root(10, "main", node), IfTaken::Reuse);
    assert_eq!(decide_and_fold(&mut control, &early), Decided::NotFounded);

    // Founding records the version, then the founder as the first member.
    let founded = vec![
        ControlWrite::Version(SPACE_VERSION),
        ControlWrite::Member(founder()),
    ];
    assert_eq!(
        decide_and_fold(&mut control, &found(2)),
        Decided::Found(Outcome::Accepted {
            value: (),
            writes: founded,
        })
    );
    // Another founding, by another node, records no member.
    let other = member(101, "vps");
    let again = command(3, CommandBody::Found { founder: other });
    assert_eq!(
        decide_and_fold(&mut control, &again),
        Decided::Found(Outcome::Rejected(FoundRejection::AlreadyFounded))
    );
}

#[test]
fn only_a_root_enters_the_directory() {
    let node: NodeId = id(100);
    let parent = SessionRef {
        id: session(10),
        name: "main".parse().unwrap(),
    };
    assert!(Root::try_from(creation(11, "main/child", Some(parent.clone()), node)).is_err());
    assert!(Root::try_from(creation(11, "main", Some(parent), node)).is_err());
    assert!(Root::try_from(creation(11, "main/child", None, node)).is_err());
    assert!(Root::try_from(creation(11, "main", None, node)).is_ok());
}

#[test]
fn a_secret_counts_every_set_and_removal_and_is_sealed_to_the_members() {
    let mut control = Control::default();
    decide_and_fold(&mut control, &found(1));
    let recorded = |version, sealed| {
        let name = secret("token");
        let secret = SecretRecord {
            name,
            version,
            sealed,
        };
        vec![ControlWrite::Secret(secret)]
    };
    let set = |version, number| {
        Decided::SetSecret(Outcome::Accepted {
            value: version,
            writes: recorded(version, Some(sealed(number, &[100]))),
        })
    };
    assert_eq!(
        decide_and_fold(&mut control, &set_secret(2, "token", &[100])),
        set(1, 2)
    );
    assert_eq!(
        decide_and_fold(&mut control, &set_secret(3, "token", &[100])),
        set(2, 3)
    );
    assert_eq!(
        decide_and_fold(&mut control, &remove_secret(4, "token")),
        Decided::RemoveSecret(Outcome::Accepted {
            value: (),
            writes: recorded(3, None),
        })
    );
    // A removed name and one never set hold no value to remove.
    for (number, name) in [(5, "token"), (6, "other")] {
        assert_eq!(
            decide_and_fold(&mut control, &remove_secret(number, name)),
            Decided::RemoveSecret(Outcome::Rejected(RemoveSecretRejection::NoSecret))
        );
    }
    // The count goes on after a removal.
    assert_eq!(
        decide_and_fold(&mut control, &set_secret(7, "token", &[100])),
        set(4, 7)
    );
    // A value sealed to a node that is not a member, or to no member, is rejected.
    let rejected = Decided::SetSecret(Outcome::Rejected(SetSecretRejection::RecipientsMismatch));
    assert_eq!(
        decide_and_fold(&mut control, &set_secret(8, "token", &[100, 101])),
        rejected
    );
    assert_eq!(
        decide_and_fold(&mut control, &set_secret(9, "token", &[])),
        rejected
    );
}

#[test]
fn a_node_joins_once_under_a_free_name_with_every_value_sealed_anew() {
    let mut control = Control::default();
    for earlier in [
        found(1),
        set_secret(2, "token", &[100]),
        set_secret(3, "key", &[100]),
        remove_secret(4, "key"),
    ] {
        decide_and_fold(&mut control, &earlier);
    }
    let vps = || member(101, "vps");

    // What the command carries of the secrets must be what holds a value: `key` was removed,
    // and `token` is at its first version.
    let stale = Decided::Join(Outcome::Rejected(JoinRejection::SecretsChanged));
    for (number, secrets) in [
        (5, &[][..]),
        (6, &[("token", 2)][..]),
        (7, &[("key", 2), ("token", 1)][..]),
    ] {
        let join = join(number, vps(), secrets, &[100, 101]);
        assert_eq!(decide_and_fold(&mut control, &join), stale);
    }
    // Each value must be sealed to the members and the node that joins, and to no other.
    for (number, nodes) in [(8, &[100][..]), (9, &[100, 101, 102][..])] {
        let join = join(number, vps(), &[("token", 1)], nodes);
        assert_eq!(
            decide_and_fold(&mut control, &join),
            Decided::Join(Outcome::Rejected(JoinRejection::RecipientsMismatch))
        );
    }

    // Joining records the member, then the value sealed anew; its version stays.
    let joined = vec![
        ControlWrite::Member(vps()),
        ControlWrite::ResealSecret {
            name: secret("token"),
            sealed: sealed(10, &[100, 101]),
        },
    ];
    let join_vps = join(10, vps(), &[("token", 1)], &[100, 101]);
    assert_eq!(
        decide_and_fold(&mut control, &join_vps),
        Decided::Join(Outcome::Accepted {
            value: Joined::Now,
            writes: joined,
        })
    );
    let set = set_secret(11, "token", &[100, 101]);
    let (decision, _) = decide_and_fold(&mut control, &set).into_parts();
    assert_eq!(decision, Decision::SetSecret(Ok(2)));
    // A value sealed to the members as they were is no longer sealed to the members.
    assert_eq!(
        decide_and_fold(&mut control, &set_secret(12, "token", &[100])),
        Decided::SetSecret(Outcome::Rejected(SetSecretRejection::RecipientsMismatch))
    );

    // The node joins again under the same record, whatever else the command carries, and
    // cannot under another.
    let again = join(13, vps(), &[], &[]);
    assert_eq!(
        decide_and_fold(&mut control, &again),
        Decided::Join(Outcome::Accepted {
            value: Joined::Already,
            writes: Vec::new(),
        })
    );
    let renamed = join(14, member(101, "box"), &[("token", 2)], &[100, 101]);
    assert_eq!(
        decide_and_fold(&mut control, &renamed),
        Decided::Join(Outcome::Rejected(JoinRejection::MemberDiffers))
    );
    // Another node cannot take a member's name.
    let namesake = join(15, member(102, "vps"), &[("token", 2)], &[100, 101, 102]);
    assert_eq!(
        decide_and_fold(&mut control, &namesake),
        Decided::Join(Outcome::Rejected(JoinRejection::NameTaken))
    );
}

/// A batch decides a command once: one decided before is skipped, and so is one that arrives
/// again in the same batch.
#[test]
fn a_command_decided_before_or_earlier_in_its_batch_is_not_decided_again() {
    let mut control = Control::default();
    let founding = found(1);
    let first = command(2, CommandBody::Register(registration(1)));
    let gap = command(3, CommandBody::Register(registration(3)));
    let batch = [&founding, &first, &first, &gap];
    let decided = control.apply(batch, &BTreeSet::new()).unwrap();
    let decisions: Vec<_> = decided
        .into_iter()
        .map(|(command, decision, _)| (command, decision))
        .collect();
    let latest = Some(registration(1).id());
    assert_eq!(
        decisions,
        [
            (founding.id, Decision::Found(Ok(()))),
            (first.id, Decision::Register(Ok(registration(1).id()))),
            (
                gap.id,
                Decision::Register(Err(RegisterRejection::NotNext { latest }))
            ),
        ]
    );
    let decided_before = BTreeSet::from([founding.id, first.id]);
    let again = control.apply([&founding, &first], &decided_before);
    assert_eq!(again.unwrap(), []);
}

#[test]
fn reachability_updates_addresses_and_keeps_relay_urls_unique() {
    let mut control = Control::default();
    decide_and_fold(&mut control, &found(1));
    let vps = member(101, "vps");
    decide_and_fold(&mut control, &join(2, vps, &[], &[100, 101]));

    let shared = relay("https://203.0.113.7:8443");
    let set_mac = set_reachability(3, 100, &["203.0.113.7:4433"], Some(shared.clone()));
    assert_eq!(
        decide_and_fold(&mut control, &set_mac),
        Decided::SetReachability(Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::Reachability {
                node: id(100),
                addresses: Addresses::new(["203.0.113.7:4433".parse().unwrap()]).unwrap(),
                relay: Some(shared.clone()),
            }],
        })
    );
    // An identical update is accepted without adding another row.
    let same_mac = set_reachability(4, 100, &["203.0.113.7:4433"], Some(shared.clone()));
    assert_eq!(
        decide_and_fold(&mut control, &same_mac),
        Decided::SetReachability(Outcome::Accepted {
            value: (),
            writes: Vec::new(),
        })
    );
    // Unknown member and duplicate relay URLs are rejected.
    assert_eq!(
        decide_and_fold(&mut control, &set_reachability(5, 999, &[], None)),
        Decided::SetReachability(Outcome::Rejected(SetReachabilityRejection::UnknownMember))
    );
    assert_eq!(
        decide_and_fold(
            &mut control,
            &set_reachability(6, 101, &[], Some(shared.clone()))
        ),
        Decided::SetReachability(Outcome::Rejected(SetReachabilityRejection::RelayTaken))
    );
    // Joining with another member's relay URL is rejected as well.
    let mut entrant = member(102, "box");
    entrant.relay = Some(shared.clone());
    assert_eq!(
        decide_and_fold(&mut control, &join(7, entrant, &[], &[100, 101, 102])),
        Decided::Join(Outcome::Rejected(JoinRejection::RelayTaken))
    );
    // Clearing mac's relay releases the URL for vps.
    assert_eq!(
        decide_and_fold(&mut control, &set_reachability(8, 100, &[], None)),
        Decided::SetReachability(Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::Reachability {
                node: id(100),
                addresses: Addresses::default(),
                relay: None,
            }],
        })
    );
    assert_eq!(
        decide_and_fold(
            &mut control,
            &set_reachability(9, 101, &[], Some(shared.clone()))
        ),
        Decided::SetReachability(Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::Reachability {
                node: id(101),
                addresses: Addresses::default(),
                relay: Some(shared.clone()),
            }],
        })
    );
    // The fold itself rejects a duplicate relay URL.
    let duplicate = ControlWrite::Reachability {
        node: id(100),
        addresses: Addresses::default(),
        relay: Some(shared),
    };
    assert!(control.fold(duplicate).is_err());
    // Refolding `writes()` reproduces the exact state with updated reachability.
    let refolded = Control::from_writes(control.writes()).unwrap();
    assert_eq!(refolded, control);
}
