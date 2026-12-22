//! A connection is held only between two members of one Space version, each of which holds the
//! keys the other's records name for it; and an end is taken to have turned the other away only
//! when it said so.
#![expect(clippy::panic, reason = "a helper fails the test by panicking")]
use crate::support::{
    Node, SPACE, bare, free_address, listed, record_of, until, until_failed, within, without,
};
use enco_core::Member;
use enco_host::link::{Apart, DialFailure, Link, LinkState};
use enco_space::SpaceVersion;
use rustls::crypto::aws_lc_rs;
use tokio::sync::watch;

/// `member`'s record as a Space would hold it had the member another identity key.
fn with_another_identity_key(member: &Member) -> Member {
    Member {
        identity_key: Node::new("other", &[]).member.identity_key,
        ..member.clone()
    }
}

/// `member`'s record as a Space would hold it were the member addressed by another endpoint.
fn at_another_endpoint(member: &Member) -> Member {
    Member {
        endpoint: Node::new("other", &[]).member.endpoint,
        ..member.clone()
    }
}

fn failure(state: LinkState) -> DialFailure {
    match state {
        LinkState::Apart(
            Apart::Dialing {
                failed: Some(failure),
            }
            | Apart::Awaited {
                failed: Some(failure),
            },
        ) => failure,
        state => panic!("no failure is recorded: {state:?}"),
    }
}

/// How `link`'s node stands with `member` once the accepting end has recorded the failure that
/// satisfies `reached`.
///
/// The accepting end records a failure only after the dialing end has read its refusal and
/// closed, so this is read with the same patience as a dialing end's state.
async fn until_accepted(
    link: &enco_link::IrohLink,
    member: &Member,
    reached: impl Fn(&Option<DialFailure>) -> bool,
) -> LinkState {
    let awaited = |link: &LinkState| match link {
        LinkState::Apart(Apart::Awaited { failed }) => reached(failed),
        _ => false,
    };
    crate::support::until(link, member, awaited).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_is_not_a_member_is_refused() {
    let member = Node::new("vps", &[free_address()]);
    let outsider = Node::new("outsider", &[]);
    let listening = member.bind(SPACE, &[&member.member]).await;
    // The outsider takes itself for a member, and knows where the member is.
    let dialing = outsider
        .bind(SPACE, &[&outsider.member, &member.member])
        .await;
    let failed = until_failed(&dialing, &member.member).await;
    assert_eq!(failure(failed), DialFailure::Refused);
    dialing.close().await.unwrap();
    listening.close().await.unwrap();
}

/// A node that is connected with a member as it is removed is told so on that connection,
/// whichever of the two dialed it: the member may have no address the removed node could dial.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_is_told_of_its_removal_on_the_connection_it_holds() {
    for (stays_at, leaves_at) in [
        (vec![free_address()], vec![]),
        (vec![], vec![free_address()]),
    ] {
        let staying = Node::new("staying", &stays_at);
        let leaving = Node::new("leaving", &leaves_at);
        let both = [&staying.member, &leaving.member];
        let (nodes, following) = watch::channel(listed(&both));
        let staying_link = staying.bind_following(SPACE, following).await;
        let leaving_link = leaving.bind(SPACE, &both).await;
        let connected = |state: &LinkState| *state == LinkState::Connected;
        until(&leaving_link, &staying.member, connected).await;
        until(&staying_link, &leaving.member, connected).await;

        nodes.send_replace(without(&[&leaving.member], &[&staying.member]));
        within(leaving_link.removed()).await;
        assert!(staying_link.states().is_empty());
        leaving_link.close().await.unwrap();
        staying_link.close().await.unwrap();
    }
}

/// A node that was removed while it was away is told so once it dials a member and proves itself.
/// The member says so to that node alone: one that claims its identity without its keys is
/// turned away as any stranger is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_removed_while_away_is_told_so_once_it_proves_itself() {
    let member = Node::new("vps", &[free_address()]);
    let removed = Node::new("laptop", &[]);
    let (_, nodes) = watch::channel(without(&[&removed.member], &[&member.member]));
    let listening = member.bind_following(SPACE, nodes).await;

    let mut impostor = Node::new("laptop", &[]);
    impostor.member.node = removed.member.node;
    let claiming = impostor
        .bind(SPACE, &[&member.member, &impostor.member])
        .await;
    let failed = until_failed(&claiming, &member.member).await;
    assert_eq!(failure(failed), DialFailure::Refused);
    claiming.close().await.unwrap();

    let dialing = removed
        .bind(SPACE, &[&member.member, &removed.member])
        .await;
    within(dialing.removed()).await;
    dialing.close().await.unwrap();
    listening.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dialer_without_a_key_its_record_names_is_refused() {
    let dialer = Node::new("laptop", &[]);
    // Another identity key recorded: the dialer came from the endpoint the record names, so
    // the accepting end records on its peer why the attempt failed. Another endpoint recorded:
    // no record names the dialer's endpoint, and nothing is attributed.
    for (recorded, expected) in [
        (
            with_another_identity_key(&dialer.member),
            Some(DialFailure::Unproven),
        ),
        (at_another_endpoint(&dialer.member), None),
    ] {
        let listener = Node::new("vps", &[free_address()]);
        let listening = listener.bind(SPACE, &[&recorded, &listener.member]).await;
        let dialing = dialer
            .bind(SPACE, &[&dialer.member, &listener.member])
            .await;
        let failed = until_failed(&dialing, &listener.member).await;
        assert_eq!(failure(failed), DialFailure::Refused);
        let state = until_accepted(&listening, &dialer.member, |failed| *failed == expected).await;
        assert_eq!(
            state,
            LinkState::Apart(Apart::Awaited {
                failed: expected.clone()
            })
        );
        dialing.close().await.unwrap();
        listening.close().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_listener_without_the_identity_key_its_record_names_is_not_admitted() {
    let dialer = Node::new("laptop", &[]);
    let listener = Node::new("vps", &[free_address()]);
    let recorded = with_another_identity_key(&listener.member);
    let listening = listener
        .bind(SPACE, &[&dialer.member, &listener.member])
        .await;
    let dialing = dialer.bind(SPACE, &[&dialer.member, &recorded]).await;
    let failed = until_failed(&dialing, &listener.member).await;
    assert_eq!(failure(failed), DialFailure::Unproven);
    // The accepting end admitted the dialer's own claim, and the dialer closed before it
    // answered: the attempt came to no connection, and the accepting end keeps no account of
    // why the dialer went away.
    let state = until_accepted(&listening, &dialer.member, |failed| {
        matches!(failed, Some(DialFailure::NoConnection { .. }))
    })
    .await;
    assert!(
        matches!(
            state,
            LinkState::Apart(Apart::Awaited {
                failed: Some(DialFailure::NoConnection { .. })
            })
        ),
        "{state:?}"
    );
    dialing.close().await.unwrap();
    listening.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn members_of_two_space_versions_do_not_connect_and_both_ends_learn_both_versions() {
    let dialer = Node::new("laptop", &[]);
    let listener = Node::new("vps", &[free_address()]);
    let members = [&dialer.member, &listener.member];
    let (behind, ahead) = (SPACE, SpaceVersion(SPACE.0 + 1));
    let listening = listener.bind(ahead, &members).await;
    let dialing = dialer.bind(behind, &members).await;
    let failed = until_failed(&dialing, &listener.member).await;
    assert_eq!(
        failure(failed),
        DialFailure::SpaceVersion {
            ours: behind,
            theirs: ahead
        }
    );
    // The accepting end read the dialer's version first, and the handshake proved its endpoint
    // key: it knows the pair's versions as well as the dialer does.
    let state = until_accepted(&listening, &dialer.member, |failed| {
        *failed
            == Some(DialFailure::SpaceVersion {
                ours: ahead,
                theirs: behind,
            })
    })
    .await;
    assert_eq!(
        state,
        LinkState::Apart(Apart::Awaited {
            failed: Some(DialFailure::SpaceVersion {
                ours: ahead,
                theirs: behind,
            })
        })
    );
    dialing.close().await.unwrap();
    listening.close().await.unwrap();
}

/// What answers completes the handshake, takes the exchange's stream, and lets go of the stream
/// without a word while the connection stays open: as a node does that stops in the middle of
/// an exchange. It said nothing about who either end is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_end_that_leaves_the_exchange_has_turned_no_one_away() {
    let peer = bare(aws_lc_rs::kx_group::X25519MLKEM768).await;
    let dialer = Node::new("laptop", &[]);
    let recorded = record_of(&peer);
    let dialing = dialer.bind(SPACE, &[&dialer.member, &recorded]).await;
    let connection = within(async { peer.accept().await.unwrap().accept().unwrap().await })
        .await
        .unwrap();
    // The stream appears with the dialer's first bytes, and ends as it is dropped.
    drop(within(connection.accept_bi()).await.unwrap());
    let failed = until_failed(&dialing, &recorded).await;
    assert!(
        matches!(failure(failed.clone()), DialFailure::NoConnection { .. }),
        "{failed:?}"
    );
    dialing.close().await.unwrap();
    drop(connection);
    peer.close().await;
}
