//! What the control plane decides for a command, and the rows the decision adds.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use enco_core::{
    Absence, Addresses, Binding, ChannelAccount, CommitPos, Epoch, HolderChangeCause, IfTaken,
    Memory, NodeId, Relay, SecretRecord, SessionRef, Uptime,
};
use enco_space::{
    AccountRecord, ArchiveRootRejection, Archived, BeginAbsenceRejection, ChangeHolderRejection,
    Command, CommandBody, Control, ControlWrite, CreateRootRejection, Decided, Decision,
    EndAbsenceRejection, ForgetMemoryRejection, FoundRejection, HolderChange, JoinRejection,
    Joined, MemberState, Outcome, RegisterRejection, RelayChange, ReleaseAccountRejection,
    Released, Removal, RemoveMemberRejection, RemoveSecretRejection, ResealRejection, Root,
    SPACE_VERSION, SaveMemoryRejection, SetSecretRejection, SetVotersRejection,
    TakeAccountRejection, UpdateMemberRejection, UpdateMemoryRejection,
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

/// A command that gives the tree of root 10, in the hold `held`, to node `to`.
fn change_holder(number: u32, held: u64, to: u32) -> Command {
    let body = CommandBody::ChangeHolder {
        root: session(10),
        held: Epoch(held),
        to: id(to),
        cause: HolderChangeCause::Roam { by: None },
    };
    command(number, body)
}

/// A tree goes to another full node from the hold the command names, and to none from another hold:
/// of two changes prepared in one hold only the first takes effect.
#[test]
fn a_tree_changes_its_holder_once_from_each_hold() {
    let mut control = Control::default();
    let listed = create(3, root(10, "main", id(100)), IfTaken::Reuse);
    let joined = join(2, member(101, "vps"), &[], &[100, 101]);
    let votes = join(12, witness(103, "witness"), &[], &[]);
    for command in [found(1), joined, votes, listed] {
        decide_and_fold(&mut control, &command);
    }
    let first = Binding::first(id(100));
    let accepted = |binding: Binding| {
        let change = HolderChange {
            binding,
            cause: HolderChangeCause::Roam { by: None },
        };
        let root = session(10);
        Decided::ChangeHolder(Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::ChangeHolder { root, change }],
        })
    };
    let rejected = |reason| Decided::ChangeHolder(Outcome::Rejected(reason));
    let there = first.next(id(101));
    for (command, decided) in [
        (
            change_holder(4, 1, 102),
            rejected(ChangeHolderRejection::NotFullNode),
        ),
        (
            change_holder(13, 1, 103),
            rejected(ChangeHolderRejection::NotFullNode),
        ),
        (
            change_holder(5, 1, 100),
            rejected(ChangeHolderRejection::HoldsAlready),
        ),
        (change_holder(6, 1, 101), accepted(there)),
        (
            change_holder(7, 1, 101),
            rejected(ChangeHolderRejection::AnotherHold),
        ),
        (change_holder(8, 2, 100), accepted(there.next(id(100)))),
        (
            archive(9, 10),
            Decided::ArchiveRoot(Outcome::Accepted {
                value: Archived::Now,
                writes: vec![ControlWrite::ArchiveRoot {
                    root: session(10),
                    at: at(50),
                }],
            }),
        ),
        (
            change_holder(10, 3, 101),
            rejected(ChangeHolderRejection::Archived),
        ),
    ] {
        assert_eq!(
            decide_and_fold(&mut control, &command),
            decided,
            "{command:?}"
        );
    }
    let record = control.root(session(10)).unwrap();
    assert_eq!(record.binding(), there.next(id(100)));
    let holders = [1, 2, 3, 4].map(|epoch| record.holder_in(Epoch(epoch)));
    assert_eq!(holders, [Some(id(100)), Some(id(101)), Some(id(100)), None]);
    assert_eq!(Control::from_writes(control.writes()).unwrap(), control);
}

/// A command is withdrawn under its own identity: whichever of the two is decided first is what the
/// identity was decided as, and the other changes nothing.
#[test]
fn a_command_and_its_withdrawal_exclude_each_other() {
    let withdraw = || command(4, CommandBody::Withdraw);
    let change = || change_holder(4, 1, 101);
    let listed = create(3, root(10, "main", id(100)), IfTaken::Reuse);
    let joined = join(2, member(101, "vps"), &[], &[100, 101]);
    for (commands, decision, holder) in [
        ([change(), withdraw()], Decision::ChangeHolder(Ok(())), 101),
        ([withdraw(), change()], Decision::Withdrawn, 100),
    ] {
        let mut control = Control::default();
        for command in [found(1), joined.clone(), listed.clone()] {
            decide_and_fold(&mut control, &command);
        }
        let newly = control.apply(&commands, &BTreeSet::new()).unwrap();
        let decisions: Vec<_> = newly.into_iter().map(|(_, decision, _)| decision).collect();
        assert_eq!(decisions, [decision]);
        assert!(control.root(session(10)).unwrap().held_by(id(holder)));
    }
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
        ControlWrite::Member(voting(founder())),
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

/// Two corrections that were made without knowing of each other both stand, each in what it gave.
#[test]
fn a_memory_is_corrected_in_what_is_given_and_forgotten_for_good() {
    let mut control = Control::default();
    decide_and_fold(&mut control, &found(1));
    let save = |number, text: &str| {
        let body = CommandBody::SaveMemory {
            id: id(20),
            text: text.parse().unwrap(),
            pinned: false,
            at: at(i64::from(number)),
        };
        command(number, body)
    };
    let update = |number, text: Option<&str>, pinned| {
        let body = CommandBody::UpdateMemory {
            id: id(20),
            text: text.map(|text| text.parse().unwrap()),
            pinned,
            at: at(i64::from(number)),
        };
        command(number, body)
    };
    let recorded = |text: &str, pinned, updated: i64, rev| {
        ControlWrite::Memory(Memory {
            id: id(20),
            text: text.parse().unwrap(),
            pinned,
            created_at: at(2),
            updated_at: at(updated),
            rev,
        })
    };
    assert_eq!(
        decide_and_fold(&mut control, &save(2, "likes coffee")),
        Decided::SaveMemory(Outcome::Accepted {
            value: id(20),
            writes: vec![recorded("likes coffee", false, 2, 1)],
        })
    );
    assert_eq!(
        decide_and_fold(&mut control, &save(3, "likes tea")),
        Decided::SaveMemory(Outcome::Rejected(SaveMemoryRejection::AlreadyExists))
    );
    let corrected = |writes| Decided::UpdateMemory(Outcome::Accepted { value: (), writes });
    assert_eq!(
        decide_and_fold(&mut control, &update(4, Some("likes tea"), None)),
        corrected(vec![recorded("likes tea", false, 4, 2)])
    );
    assert_eq!(
        decide_and_fold(&mut control, &update(5, None, Some(true))),
        corrected(vec![recorded("likes tea", true, 5, 3)])
    );
    // What it says already is no correction: an index that covers the memory still does.
    assert_eq!(
        decide_and_fold(&mut control, &update(6, Some("likes tea"), Some(true))),
        corrected(Vec::new())
    );
    let forget = |number| command(number, CommandBody::ForgetMemory { id: id(20) });
    assert_eq!(
        decide_and_fold(&mut control, &forget(7)),
        Decided::ForgetMemory(Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::ForgetMemory(id(20))],
        })
    );
    assert_eq!(control.memories().count(), 0);
    assert_eq!(
        decide_and_fold(&mut control, &forget(8)),
        Decided::ForgetMemory(Outcome::Rejected(ForgetMemoryRejection::UnknownMemory))
    );
    assert_eq!(
        decide_and_fold(&mut control, &update(9, Some("likes coffee"), None)),
        Decided::UpdateMemory(Outcome::Rejected(UpdateMemoryRejection::UnknownMemory))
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
    let stale = Decided::Join(Outcome::Rejected(JoinRejection::Reseal(
        ResealRejection::SecretsChanged,
    )));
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
            Decided::Join(Outcome::Rejected(JoinRejection::Reseal(
                ResealRejection::RecipientsMismatch
            )))
        );
    }

    // Joining records the member, then the value sealed anew; its version stays.
    let joined = vec![
        ControlWrite::Member(following(vps())),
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

/// A removal leaves the node's record, which says what the node could open, and frees its name
/// and its relay's URL; a member that votes is not removed.
#[test]
fn a_member_that_follows_is_removed_and_its_name_is_free_again() {
    let mut control = Control::default();
    let shared = relay("https://203.0.113.7:8443");
    // The node that takes the name over has the smaller identity: the removed record comes
    // after it in the rows that rebuild the Space.
    let (old, new) = (member(103, "vps"), member(102, "vps"));
    for earlier in [
        found(1),
        join(2, old.clone(), &[], &[100, 103]),
        update_member(3, 103, None, RelayChange::Run(shared.clone()), None),
        set_secret(4, "token", &[100, 103]),
        set_secret(5, "key", &[100, 103]),
    ] {
        decide_and_fold(&mut control, &earlier);
    }

    let held = &[("key", 1), ("token", 1)][..];
    for (command, rejection) in [
        (
            remove_member(6, 999, held, &[100, 103]),
            RemoveMemberRejection::UnknownMember,
        ),
        (
            remove_member(7, 100, held, &[103]),
            RemoveMemberRejection::Votes,
        ),
        (
            remove_member(8, 103, &[("token", 1)], &[100]),
            RemoveMemberRejection::Reseal(ResealRejection::SecretsChanged),
        ),
        (
            remove_member(9, 103, held, &[100, 103]),
            RemoveMemberRejection::Reseal(ResealRejection::RecipientsMismatch),
        ),
    ] {
        assert_eq!(
            decide_and_fold(&mut control, &command),
            Decided::RemoveMember(Outcome::Rejected(rejection))
        );
    }

    // Removing records what the node could open, then each value sealed to the member left.
    let removal = Removal {
        at: at(10),
        secrets: held.iter().map(|(name, at)| (secret(name), *at)).collect(),
    };
    let reseal = |name| ControlWrite::ResealSecret {
        name: secret(name),
        sealed: sealed(10, &[100]),
    };
    assert_eq!(
        decide_and_fold(&mut control, &remove_member(10, 103, held, &[100])),
        Decided::RemoveMember(Outcome::Accepted {
            value: (),
            writes: vec![
                // No one waits any longer than for a node that went silent now.
                ControlWrite::BeginAbsence {
                    node: id(103),
                    since: at(10),
                },
                ControlWrite::RemoveMember {
                    node: id(103),
                    removal: removal.clone(),
                },
                reseal("key"),
                reseal("token"),
            ],
        })
    );
    // Removed again, whatever else the command carries, it stays as it was removed.
    assert_eq!(
        decide_and_fold(&mut control, &remove_member(11, 103, &[], &[])),
        Decided::RemoveMember(Outcome::Accepted {
            value: (),
            writes: Vec::new(),
        })
    );
    assert_eq!(
        decide_and_fold(&mut control, &join(12, old, held, &[100, 103])),
        Decided::Join(Outcome::Rejected(JoinRejection::Removed))
    );
    assert_eq!(
        decide_and_fold(
            &mut control,
            &update_member(13, 103, Some(&[]), RelayChange::Stop, None)
        ),
        Decided::UpdateMember(Outcome::Rejected(UpdateMemberRejection::UnknownMember))
    );

    // Another node takes the name and the relay's URL.
    let mut entrant = new;
    entrant.relay = Some(shared);
    let (decision, _) =
        decide_and_fold(&mut control, &join(14, entrant, held, &[100, 102])).into_parts();
    assert_eq!(decision, Decision::Join(Ok(Joined::Now)));
    let members: Vec<_> = control.members().map(|member| member.node).collect();
    assert_eq!(members, [id(100), id(102)]);
    let records: Vec<_> = control
        .member_records()
        .map(|record| &record.state)
        .collect();
    assert_eq!(
        records,
        [
            &MemberState::Voting,
            &MemberState::Following,
            &MemberState::Removed(removal.clone()),
        ]
    );
    assert_eq!(Control::from_writes(control.writes()).unwrap(), control);
}

/// A witness joins and is removed without the secrets: no value is sealed to it, nothing is sealed
/// anew for it, and its record says that it knows none.
#[test]
fn a_witness_comes_and_goes_without_the_secrets() {
    let mut control = Control::default();
    for earlier in [found(1), set_secret(2, "token", &[100])] {
        decide_and_fold(&mut control, &earlier);
    }
    // Values carried for it would be sealed to the same nodes again.
    let carrying = join(3, witness(101, "witness"), &[("token", 1)], &[100]);
    assert_eq!(
        decide_and_fold(&mut control, &carrying),
        Decided::Join(Outcome::Rejected(JoinRejection::Reseal(
            ResealRejection::SecretsChanged
        )))
    );
    let joins = join(4, witness(101, "witness"), &[], &[]);
    assert_eq!(
        decide_and_fold(&mut control, &joins),
        Decided::Join(Outcome::Accepted {
            value: Joined::Now,
            writes: vec![ControlWrite::Member(following(witness(101, "witness")))],
        })
    );
    let set = |number, nodes| set_secret(number, "token", nodes);
    let (decision, _) = decide_and_fold(&mut control, &set(5, &[100, 101])).into_parts();
    assert_eq!(
        decision,
        Decision::SetSecret(Err(SetSecretRejection::RecipientsMismatch))
    );
    let (decision, _) = decide_and_fold(&mut control, &set(6, &[100])).into_parts();
    assert_eq!(decision, Decision::SetSecret(Ok(2)));

    let removal = Removal {
        at: at(7),
        secrets: Default::default(),
    };
    assert_eq!(
        decide_and_fold(&mut control, &remove_member(7, 101, &[], &[])),
        Decided::RemoveMember(Outcome::Accepted {
            value: (),
            writes: vec![
                ControlWrite::BeginAbsence {
                    node: id(101),
                    since: at(7),
                },
                ControlWrite::RemoveMember {
                    node: id(101),
                    removal,
                },
            ],
        })
    );
}

/// Nothing is heard from a node, and it says when it is back; each absence is recorded once, and
/// ends once. While a node is in one, and in no other, the tree it holds may be taken over for it.
/// A node that is removed never comes back from the one it is in then.
#[test]
fn a_tree_is_taken_over_for_the_absence_its_holder_is_in() {
    let mut control = Control::default();
    for earlier in [
        found(1),
        join(2, member(101, "vps"), &[], &[]),
        create(3, root(10, "main", id(101)), IfTaken::Reuse),
    ] {
        decide_and_fold(&mut control, &earlier);
    }
    let [first, second] = [absence(101, 1), absence(101, 2)];
    let not_absent = || Decision::EndAbsence(Err(EndAbsenceRejection::NotAbsent));
    let back = || Decision::ChangeHolder(Err(ChangeHolderRejection::HolderBack));
    let unknown = || Decision::BeginAbsence(Err(BeginAbsenceRejection::UnknownMember));
    for (command, decided) in [
        (begin_absence(4, 107), unknown()),
        (take_over(5, 1, 100, first), back()),
        (end_absence(6, first), not_absent()),
        (begin_absence(7, 101), Decision::BeginAbsence(Ok(first))),
        (
            begin_absence(8, 101),
            Decision::BeginAbsence(Err(BeginAbsenceRejection::AbsentAlready)),
        ),
        (end_absence(9, first), Decision::EndAbsence(Ok(()))),
        (end_absence(10, first), not_absent()),
        (take_over(11, 1, 100, first), back()),
        (begin_absence(12, 101), Decision::BeginAbsence(Ok(second))),
        (take_over(13, 1, 100, first), back()),
        (end_absence(14, first), not_absent()),
        (
            take_over(15, 1, 100, second),
            Decision::ChangeHolder(Ok(())),
        ),
        (
            take_over(16, 1, 100, second),
            Decision::ChangeHolder(Err(ChangeHolderRejection::AnotherHold)),
        ),
        // Removed while it is absent, it is in that same absence from then on.
        (
            remove_member(17, 101, &[], &[]),
            Decision::RemoveMember(Ok(())),
        ),
        (begin_absence(18, 101), unknown()),
        (
            end_absence(19, second),
            Decision::EndAbsence(Err(EndAbsenceRejection::UnknownMember)),
        ),
    ] {
        let (decision, _) = decide_and_fold(&mut control, &command).into_parts();
        assert_eq!(decision, decided, "{command:?}");
    }
    let record = control.member_record(id(101)).unwrap();
    assert_eq!(record.absent(), Some(second));
    let absences = [(7, Some(at(9))), (12, None)].map(|(since, back_at)| Absence {
        since: at(since),
        back_at,
    });
    assert_eq!(record.absences, absences);
    assert_eq!(Control::from_writes(control.writes()).unwrap(), control);
}

/// Of several nodes that ask for an account in one hold only the first gets it. From a node that
/// holds it, another takes it only for the absence that node is in. The node itself begins another
/// hold whenever it starts again, after which what it had on its way does nothing.
#[test]
fn an_account_is_taken_once_from_each_hold_and_only_when_no_other_node_serves_it() {
    let account = ChannelAccount::new("telegram", "42");
    let take = |number, after: Option<u64>, node, absence| {
        let body = CommandBody::TakeAccount {
            account: account.clone(),
            after: after.map(Epoch),
            node: id(node),
            absence,
        };
        command(number, body)
    };
    let end = Some(CommitPos {
        epoch: Epoch(1),
        number: 7,
    });
    let release = |number, held| {
        let body = CommandBody::ReleaseAccount {
            account: account.clone(),
            held: Epoch(held),
            end,
        };
        command(number, body)
    };
    let taken = |epoch| Decision::TakeAccount(Ok(Epoch(epoch)));
    let refused = |reason| Decision::TakeAccount(Err(reason));
    let not_held = || Decision::ReleaseAccount(Err(ReleaseAccountRejection::NotHeld));
    let elsewhere = || refused(TakeAccountRejection::HeldElsewhere);
    let away = absence(101, 1);
    let mut control = Control::default();
    for command in [
        found(1),
        join(2, member(101, "vps"), &[], &[]),
        join(3, witness(103, "witness"), &[], &[]),
    ] {
        decide_and_fold(&mut control, &command);
    }
    for (command, decided) in [
        (
            take(4, None, 103, None),
            refused(TakeAccountRejection::NotFullNode),
        ),
        (take(5, None, 100, None), taken(1)),
        (
            take(6, None, 101, None),
            refused(TakeAccountRejection::AnotherHold),
        ),
        (take(7, Some(1), 101, None), elsewhere()),
        (take(8, Some(1), 100, None), taken(2)),
        (release(9, 1), not_held()),
        (release(10, 2), Decision::ReleaseAccount(Ok(()))),
        (release(11, 2), not_held()),
        (take(12, Some(2), 101, None), taken(3)),
        (take(13, Some(3), 100, Some(away)), elsewhere()),
        (begin_absence(14, 101), Decision::BeginAbsence(Ok(away))),
        (take(15, Some(3), 100, None), elsewhere()),
        (take(16, Some(3), 100, Some(away)), taken(4)),
        (release(17, 4), Decision::ReleaseAccount(Ok(()))),
    ] {
        let (decision, _) = decide_and_fold(&mut control, &command).into_parts();
        assert_eq!(decision, decided, "{command:?}");
    }
    let record = AccountRecord {
        account: account.clone(),
        hold: Binding {
            node: id(100),
            epoch: Epoch(4),
        },
        released: Some(Released { end }),
    };
    assert_eq!(control.account(&account), Some(&record));
    assert_eq!(Control::from_writes(control.writes()).unwrap(), control);
}

/// Who votes is one list of members, odd in number and most of them full nodes. A list that breaks
/// this changes nothing, and one that does not takes the place of the one before.
#[test]
fn who_votes_is_an_odd_list_of_members_that_are_mostly_full_nodes() {
    let mut control = Control::default();
    for earlier in [
        found(1),
        join(2, member(101, "vps"), &[], &[]),
        join(3, member(102, "homelab"), &[], &[]),
        join(4, witness(103, "witness"), &[], &[]),
        join(5, witness(104, "other"), &[], &[]),
    ] {
        decide_and_fold(&mut control, &earlier);
    }
    let votes = |node, votes| ControlWrite::Vote {
        node: id(node),
        votes,
    };
    let unknown = [id(105)].into();
    for (voters, expected) in [
        (
            &[100, 101, 105][..],
            Err(SetVotersRejection::NotMembers { nodes: unknown }),
        ),
        (&[], Err(SetVotersRejection::Even)),
        (&[100, 101], Err(SetVotersRejection::Even)),
        (&[103], Err(SetVotersRejection::TooManyWitnesses)),
        (&[100, 103, 104], Err(SetVotersRejection::TooManyWitnesses)),
        // The one that votes already adds no row.
        (&[100], Ok(vec![])),
        (
            &[100, 101, 103],
            Ok(vec![votes(101, true), votes(103, true)]),
        ),
        // The founder is a member like any other: it may be taken off, and removed then.
        (
            &[101, 102, 103],
            Ok(vec![votes(100, false), votes(102, true)]),
        ),
    ] {
        let decided = decide_and_fold(&mut control, &set_voters(6, voters));
        let expected = match expected {
            Ok(writes) => Outcome::Accepted { value: (), writes },
            Err(rejection) => Outcome::Rejected(rejection),
        };
        assert_eq!(decided, Decided::SetVoters(expected), "{voters:?}");
    }
    let removed = decide_and_fold(&mut control, &remove_member(7, 100, &[], &[101, 102]));
    assert!(matches!(
        removed,
        Decided::RemoveMember(Outcome::Accepted { .. })
    ));
    assert_eq!(control.voters(), [id(101), id(102), id(103)].into());
    assert_eq!(Control::from_writes(control.writes()).unwrap(), control);
}

/// What a member declares of itself takes the place of what it declared before, and what it leaves
/// out stays. A part that changes nothing adds no row.
#[test]
fn a_member_declares_part_of_its_record_and_keeps_the_rest() {
    let mut control = Control::default();
    decide_and_fold(&mut control, &found(1));
    let node = id(100);
    let here = &["203.0.113.7:4433"][..];
    let own = relay("https://203.0.113.7:8443");
    let run = || RelayChange::Run(own.clone());
    let reached = |addresses: &[&str], relay: Option<&Relay>| ControlWrite::Reachability {
        node,
        addresses: self::addresses(addresses),
        relay: relay.cloned(),
    };
    let (always_on, often_offline) = (Some(Uptime::AlwaysOn), Some(Uptime::OftenOffline));
    let uptime = |uptime| ControlWrite::Uptime { node, uptime };
    for (command, writes) in [
        // Until it declares otherwise it is always on.
        (
            update_member(2, 100, None, RelayChange::Stop, always_on),
            vec![],
        ),
        (
            update_member(3, 100, Some(here), RelayChange::Keep, often_offline),
            vec![reached(here, None), uptime(Uptime::OftenOffline)],
        ),
        (
            update_member(4, 100, None, run(), None),
            vec![reached(here, Some(&own))],
        ),
        (
            update_member(5, 100, Some(here), run(), often_offline),
            vec![],
        ),
        (
            update_member(6, 100, Some(&[]), RelayChange::Keep, None),
            vec![reached(&[], Some(&own))],
        ),
        (
            update_member(7, 100, None, RelayChange::Stop, always_on),
            vec![reached(&[], None), uptime(Uptime::AlwaysOn)],
        ),
    ] {
        assert_eq!(
            decide_and_fold(&mut control, &command),
            Decided::UpdateMember(Outcome::Accepted { value: (), writes })
        );
        assert_eq!(Control::from_writes(control.writes()).unwrap(), control);
    }
}

/// One part that is refused keeps the others from being recorded: an uptime of a witness, a relay
/// at a URL another member has one at, and anything of a node that is no member.
#[test]
fn a_declaration_is_recorded_whole_or_not_at_all() {
    let mut control = Control::default();
    let taken = relay("https://203.0.113.7:8443");
    let run = || RelayChange::Run(taken.clone());
    for earlier in [
        found(1),
        join(2, member(101, "vps"), &[], &[100, 101]),
        join(3, witness(102, "witness"), &[], &[]),
        update_member(4, 100, None, run(), None),
    ] {
        decide_and_fold(&mut control, &earlier);
    }
    let before = control.clone();
    let there = Some(&["203.0.113.9:4433"][..]);
    let often_offline = Some(Uptime::OftenOffline);
    let url = taken.url.clone();
    for (command, rejection) in [
        (
            update_member(5, 102, there, RelayChange::Keep, often_offline),
            UpdateMemberRejection::Witness,
        ),
        (
            update_member(6, 101, there, run(), often_offline),
            UpdateMemberRejection::RelayTaken { url },
        ),
        (
            update_member(7, 999, there, RelayChange::Keep, often_offline),
            UpdateMemberRejection::UnknownMember,
        ),
    ] {
        assert_eq!(
            decide_and_fold(&mut control, &command),
            Decided::UpdateMember(Outcome::Rejected(rejection))
        );
        assert_eq!(control, before);
    }
}

/// A removed node knows each value it could open until the name holds another or none.
#[test]
fn a_removed_node_knows_a_value_until_it_is_replaced_or_removed() {
    let mut control = Control::default();
    let held = &[("key", 1), ("token", 1)][..];
    for earlier in [
        found(1),
        join(2, member(101, "vps"), &[], &[100, 101]),
        set_secret(3, "token", &[100, 101]),
        set_secret(4, "key", &[100, 101]),
        remove_member(5, 101, held, &[100]),
    ] {
        decide_and_fold(&mut control, &earlier);
    }
    let known = |control: &Control| -> Vec<String> {
        let removal = control.member_records().find_map(|record| {
            let MemberState::Removed(removal) = &record.state else {
                return None;
            };
            Some(removal)
        });
        let names = removal.unwrap().still_known(control.secrets());
        names.map(ToString::to_string).collect()
    };
    assert_eq!(known(&control), ["key", "token"]);
    decide_and_fold(&mut control, &set_secret(6, "key", &[100]));
    assert_eq!(known(&control), ["token"]);
    decide_and_fold(&mut control, &remove_secret(7, "token"));
    assert_eq!(known(&control), [""; 0]);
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
    let latest = Some(registration(1).id);
    assert_eq!(
        decisions,
        [
            (founding.id, Decision::Found(Ok(()))),
            (first.id, Decision::Register(Ok(registration(1).id))),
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

/// Two members run no relay at one URL, whether the second joins with it or declares it, until the
/// first runs it no more.
#[test]
fn a_relays_url_is_one_members_until_it_is_released() {
    let mut control = Control::default();
    let shared = relay("https://203.0.113.7:8443");
    let run = || RelayChange::Run(shared.clone());
    for earlier in [
        found(1),
        join(2, member(101, "vps"), &[], &[100, 101]),
        update_member(3, 100, None, run(), None),
    ] {
        decide_and_fold(&mut control, &earlier);
    }
    let mut entrant = member(102, "box");
    entrant.relay = Some(shared.clone());
    assert_eq!(
        decide_and_fold(&mut control, &join(4, entrant, &[], &[100, 101, 102])),
        Decided::Join(Outcome::Rejected(JoinRejection::RelayTaken))
    );
    // The fold itself refuses a row that would have both run one there.
    let reached = |relay| ControlWrite::Reachability {
        node: id(101),
        addresses: Addresses::default(),
        relay,
    };
    assert!(control.clone().fold(reached(Some(shared.clone()))).is_err());

    decide_and_fold(
        &mut control,
        &update_member(5, 100, None, RelayChange::Stop, None),
    );
    assert_eq!(
        decide_and_fold(&mut control, &update_member(6, 101, None, run(), None)),
        Decided::UpdateMember(Outcome::Accepted {
            value: (),
            writes: vec![reached(Some(shared.clone()))],
        })
    );
}
