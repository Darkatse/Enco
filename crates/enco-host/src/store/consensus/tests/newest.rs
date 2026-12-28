//! What a node says of the Space once another member gave it newer records than it has applied.
use super::{script::member, *};
use crate::{
    status::SpaceView,
    store::{Entrant, OpenStoreError, SpaceStore, StorePaths},
};
use enco_space::{MemberRecord, MemberState};
use std::collections::BTreeMap;

/// The list of the nodes, who votes and whether a command can be decided are told by the same
/// records as the link goes by, so no two of them contradict each other.
#[tokio::test]
async fn how_a_node_stands_with_the_others_is_told_by_the_newest_records_it_has_seen() {
    let dir = tempfile::tempdir().unwrap();
    let paths = || StorePaths {
        home: Home::new(dir.path().into()).unwrap(),
        db: dir.path().join("enco.db"),
        blobs: dir.path().join("blobs"),
        artifacts: dir.path().join("artifacts"),
    };
    let own = SpaceStore::found(&paths(), || {
        let Member {
            name,
            kind,
            identity_key,
            endpoint,
            addresses,
            ..
        } = founder(NodeId::new());
        Ok::<_, OpenStoreError>(Entrant {
            name,
            kind,
            identity_key,
            endpoint,
            addresses,
        })
    })
    .await
    .unwrap();
    let vps = member(NodeId::new(), "vps");
    let apart = LinkState::Apart(Apart::NoRoute);
    let link = TestLink::standing(BTreeMap::from([(vps.node, apart)]));
    let store = SpaceStore::open(paths()).await.unwrap();
    let store = store.serve(link, RuntimeClock::start()).await.unwrap();
    let join = CommandBody::Join {
        member: vps.clone(),
        secrets: BTreeMap::new(),
    };
    store.decide(join, |_, _| Ok(())).await.unwrap();
    assert!(
        SpaceView::read(&store)
            .await
            .unwrap()
            .unavailable()
            .is_none()
    );

    // Meanwhile `vps` alone was named to vote, and declares no address any more.
    let vps = Member {
        addresses: Addresses::default(),
        ..vps
    };
    let quorums = Quorums::of(&[[ReplicaId::of(vps.node)].into()]);
    let mut records =
        [(own, MemberState::Following), (vps, MemberState::Voting)].map(|(member, state)| {
            MemberRecord {
                member,
                state,
                absences: Vec::new(),
            }
        });
    records.sort_by_key(|record| record.member.node);
    let nodes = KnownNodes::of(records.into(), quorums, Some(1_000));
    store.published.offer_nodes(Arc::new(nodes));

    let view = SpaceView::read(&store).await.unwrap();
    let document = view.document(Tz::UTC);
    let mut lines: Vec<_> = document.lines().collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        [
            "",
            "- `mac` (this node) · declares no address",
            "- `vps` · declares no address · not connected; neither node declares an address, and the Space runs no relay this node can use",
            "`vps` votes.",
        ]
    );
    let refused = store.decide(
        CommandBody::Found {
            founder: founder(NodeId::new()),
        },
        |_, _| Ok(()),
    );
    let refused = refused.await.unwrap_err();
    let unavailable = view.unavailable().unwrap();
    assert_eq!(refused.to_string(), unavailable.to_string());
    assert!(refused.to_string().contains("`vps`"), "{refused}");
    store.close().await.unwrap();
}
