//! What removals leave: a free name, and on the removed node itself, that it was removed.
use super::*;
use enco_space::MemberState;

/// Whether a member of `control` has the name of a node that was removed.
pub(super) fn name_used_again(control: &Control) -> bool {
    let mut removed = control
        .member_records()
        .filter(|record| matches!(record.state, MemberState::Removed(_)));
    removed.any(|removed| control.members().any(|now| now.name == removed.member.name))
}

/// A node that applies its own removal, or meets it in a snapshot, records it in the same
/// transaction, so its store is not opened again.
#[test]
fn a_node_that_applies_its_own_removal_records_it() {
    let node = NodeId::new();
    let entry = |index, body| {
        let leader = LeaderIdOf::<TypeConfig>::new(1, ReplicaId::of(node));
        let command = Command {
            id: CommandId::new(),
            body,
        };
        Entry {
            log_id: LogId::new(leader, index),
            payload: EntryPayload::Normal(Proposal(command)),
        }
    };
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
