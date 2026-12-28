//! What a node's store tells of the Space's nodes, as it applies the log and as another member
//! gives it newer records.
use super::{membership::entry, *};
use enco_space::RelayChange;

/// Entries applied at once may change a record and change it back. Records that another member gave
/// from in between are then the older ones, though the node's own read as they did before.
#[test]
fn records_another_member_gave_count_only_until_the_log_is_as_far() {
    let node = NodeId::new();
    let founder = founder(node);
    let founding = CommandBody::Found {
        founder: founder.clone(),
    };
    let declaring = |addresses: &[&str]| CommandBody::UpdateMember {
        node,
        addresses: Some(
            Addresses::new(addresses.iter().map(|address| address.parse().unwrap())).unwrap(),
        ),
        relay: RelayChange::Keep,
        uptime: None,
    };
    let log = [
        entry(1, founding),
        entry(2, declaring(&["192.0.2.1:4000"])),
        entry(3, declaring(&[])),
        entry(4, create("work", node).1.body),
    ];
    let mut further = Replica::new(NodeId::new());
    further.apply(&log[..2]).unwrap();
    let given = Published::read(further.connection()).unwrap();
    let given = given.newest_nodes().borrow().clone();

    let mut replica = Replica::new(node);
    replica.apply(&log[..1]).unwrap();
    let published = Published::read(replica.connection()).unwrap();
    let mut applied = published.applied_nodes();
    let mut newest = published.newest_nodes();
    published.offer_nodes(Arc::clone(&given));
    assert!(!applied.has_changed().unwrap());
    assert!(newest.has_changed().unwrap());
    assert!(!newest.borrow_and_update().members[0].addresses.is_empty());

    replica.apply(&log[1..3]).unwrap();
    published.publish(replica.connection()).unwrap();
    assert!(!applied.has_changed().unwrap());
    assert!(newest.has_changed().unwrap());
    assert_eq!(newest.borrow_and_update().members, [founder]);

    // An entry that changes no record wakes no one, and the records are as new as it.
    replica.apply(&log[3..]).unwrap();
    published.publish(replica.connection()).unwrap();
    published.offer_nodes(given);
    for nodes in [&mut applied, &mut newest] {
        assert!(!nodes.has_changed().unwrap());
        assert_eq!(nodes.borrow().as_of, Some(4));
    }
}
