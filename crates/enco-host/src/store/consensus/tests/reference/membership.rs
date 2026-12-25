//! What joining and removals leave: on the node that joined, the rows of the roots unarchived then;
//! after a removal a free name, and on the removed node itself, that it was removed.
use super::*;
use enco_space::MemberState;

/// Whether a member of `control` has the name of a node that was removed.
pub(super) fn name_used_again(control: &Control) -> bool {
    let mut removed = control
        .member_records()
        .filter(|record| matches!(record.state, MemberState::Removed(_)));
    removed.any(|removed| control.members().any(|now| now.name == removed.member.name))
}

/// The entry of the log at `index` that carries `body`.
fn entry(index: u64, body: CommandBody) -> Entry {
    let leader = LeaderIdOf::<TypeConfig>::new(1, ReplicaId::from(1));
    let id = CommandId::new();
    Entry {
        log_id: LogId::new(leader, index),
        payload: EntryPayload::Normal(Proposal(Command { id, body })),
    }
}

/// A node that joins applies the log from its start. The roots archived before it joined get no
/// row there, whether the log comes entry by entry or at once.
#[test]
fn a_root_archived_before_a_node_joined_gets_no_row_there() {
    let (node, founder) = (NodeId::new(), founder(NodeId::new()));
    let [(gone, create_gone), (open, create_open)] =
        ["gone", "open"].map(|name| create(name, founder.node));
    let archived = CommandBody::ArchiveRoot {
        root: gone,
        at: Utc::now(),
    };
    let joined = CommandBody::Join {
        member: script::member(node, "vps"),
        secrets: BTreeMap::new(),
    };
    let log: Vec<_> = [
        CommandBody::Found { founder },
        create_gone.body,
        create_open.body,
        archived,
        joined,
    ]
    .into_iter()
    .zip(1..)
    .map(|(body, index)| entry(index, body))
    .collect();
    for batch in [1, log.len()] {
        let (mut replica, _) = Replica::new();
        for entries in log.chunks(batch) {
            replica.apply(node, entries).unwrap();
        }
        assert!(rows(replica.connection()).into_keys().eq([open]), "{batch}");
    }
}

/// A node that applies its own removal, or meets it in a snapshot, records it in the same
/// transaction, so its store is not opened again.
#[test]
fn a_node_that_applies_its_own_removal_records_it() {
    let node = NodeId::new();
    let (founder, secrets) = (founder(NodeId::new()), BTreeMap::new());
    let joining = script::member(node, "vps");
    let founding = entry(1, CommandBody::Found { founder });
    let joined = CommandBody::Join {
        member: joining,
        secrets: secrets.clone(),
    };
    let removed = CommandBody::RemoveMember {
        node,
        at: Utc::now(),
        secrets,
    };

    let (mut applying, _) = Replica::new();
    let is_removed = |replica: &mut Replica| database::is_removed(replica.connection()).unwrap();
    applying.apply(node, &[founding, entry(2, joined)]).unwrap();
    assert!(!is_removed(&mut applying));
    applying.apply(node, &[entry(3, removed)]).unwrap();
    assert!(is_removed(&mut applying));

    let taken = machine::snapshot(applying.connection()).unwrap();
    let (mut installing, _) = Replica::new();
    installing.install(node, &taken).unwrap();
    assert!(is_removed(&mut installing));
}
