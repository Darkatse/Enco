//! What the control plane decides for a command, and the rows the decision adds.
use crate::support::*;
use enco_core::{IfTaken, NodeId, SessionRef};
use enco_space::{
    Command, CommandBody, Control, ControlWrite, Decided, Decision, Rejection, Root, SPACE_VERSION,
    SecretRecord,
};

fn create(number: u32, root: Root, if_taken: IfTaken) -> Command {
    command(number, CommandBody::CreateRoot { root, if_taken })
}

fn archive(number: u32, root: u32) -> Command {
    let (root, at) = (session(root), at(50));
    command(number, CommandBody::ArchiveRoot { root, at })
}

fn decided(decision: impl Into<Decision>, writes: impl Into<Vec<ControlWrite>>) -> Option<Decided> {
    Some(Decided {
        decision: decision.into(),
        writes: writes.into(),
    })
}

#[test]
fn a_taken_name_is_reused_or_suffixed_until_its_archive_frees_it() {
    let node: NodeId = id(100);
    let listed = |session, name| {
        let decision = Decision::Root { root: id(session) };
        decided(decision, [ControlWrite::Root(root(session, name, node))])
    };
    let mut control = Control::unfounded([]);
    control.apply(&found(1));

    let first = create(2, root(10, "main", node), IfTaken::Reuse);
    assert_eq!(control.apply(&first), listed(10, "main"));

    // Reuse answers with the holder and lists nothing.
    let reuse = create(3, root(11, "main", node), IfTaken::Reuse);
    assert_eq!(
        control.apply(&reuse),
        decided(Decision::Root { root: session(10) }, [])
    );

    // Suffix lists the new root under the first free numbered name.
    for (number, new, name) in [(4, 12, "main-2"), (5, 13, "main-3")] {
        let suffix = create(number, root(new, "main", node), IfTaken::Suffix);
        assert_eq!(control.apply(&suffix), listed(new, name));
    }

    let archived = ControlWrite::Archive {
        root: session(10),
        at: at(50),
    };
    assert_eq!(
        control.apply(&archive(6, 10)),
        decided(Decision::Archived, [archived])
    );
    assert_eq!(
        control.apply(&archive(7, 10)),
        decided(Decision::AlreadyArchived, [])
    );
    assert_eq!(
        control.apply(&archive(8, 99)),
        decided(Rejection::UnknownRoot, [])
    );

    // The archived root keeps its entry and gave up its name.
    let again = create(9, root(14, "main", node), IfTaken::Suffix);
    assert_eq!(control.apply(&again), listed(14, "main"));
    let listed_twice = create(10, root(10, "other", node), IfTaken::Reuse);
    assert_eq!(
        control.apply(&listed_twice),
        decided(Rejection::RootListed, [])
    );
}

#[test]
fn a_space_is_founded_once_and_accepts_nothing_before() {
    let node: NodeId = id(100);
    let mut control = Control::unfounded([]);
    let early = create(1, root(10, "main", node), IfTaken::Reuse);
    assert_eq!(control.apply(&early), decided(Rejection::NotFounded, []));

    // Founding records the version, then the founder as the first member.
    let founded = [
        ControlWrite::Version(SPACE_VERSION),
        ControlWrite::Member(founder()),
    ];
    assert_eq!(
        control.apply(&found(2)),
        decided(Decision::Founded, founded)
    );
    // Another founding, by another node, records no member.
    let other = member(101, "vps");
    let again = command(3, CommandBody::Found { founder: other });
    assert_eq!(
        control.apply(&again),
        decided(Rejection::AlreadyFounded, [])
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
    let mut control = Control::unfounded([]);
    control.apply(&found(1));
    let recorded = |version, sealed| {
        let name = secret("token");
        let secret = SecretRecord {
            name,
            version,
            sealed,
        };
        [ControlWrite::Secret(secret)]
    };
    let set = |version, number| {
        let written = recorded(version, Some(sealed(number, &[100])));
        decided(Decision::SecretSet { version }, written)
    };
    assert_eq!(control.apply(&set_secret(2, "token", &[100])), set(1, 2));
    assert_eq!(control.apply(&set_secret(3, "token", &[100])), set(2, 3));
    assert_eq!(
        control.apply(&remove_secret(4, "token")),
        decided(Decision::SecretRemoved, recorded(3, None))
    );
    // A removed name and one never set hold no value to remove.
    for (number, name) in [(5, "token"), (6, "other")] {
        assert_eq!(
            control.apply(&remove_secret(number, name)),
            decided(Rejection::NoSecret, [])
        );
    }
    // The count goes on after a removal.
    assert_eq!(control.apply(&set_secret(7, "token", &[100])), set(4, 7));
    // A value sealed to a node that is not a member, or to no member, is rejected.
    let rejected = decided(Rejection::SealedToOthers, []);
    assert_eq!(
        control.apply(&set_secret(8, "token", &[100, 101])),
        rejected
    );
    assert_eq!(control.apply(&set_secret(9, "token", &[])), rejected);
}
