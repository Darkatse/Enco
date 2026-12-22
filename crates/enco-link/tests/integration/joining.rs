//! A node joins the Space of the member that issued its ticket, over a real connection.
use crate::support::{Node, SPACE, free_address, listed, until, within};
use enco_core::Member;
use enco_host::{
    KnownNodes,
    link::{Link, LinkState},
    membership::{Refusal, Ticket, TicketRefused, TicketSecret},
};
use enco_link::{IrohLink, JoinFailure};
use enco_space::SpaceVersion;
use std::sync::Arc;
use tokio::{sync::watch, task::JoinHandle};

/// Have each applicant the link hears join: the host answers the members with its record among
/// them. The loop's task, which ends once the link is closed and dropped.
fn have_join(link: Arc<IrohLink>, nodes: watch::Sender<Arc<KnownNodes>>) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(applicant) = link.applicant().await {
            let mut now = KnownNodes::clone(&nodes.borrow());
            now.members.push(applicant.member().clone());
            let members = now.members.clone();
            nodes.send_replace(Arc::new(now));
            applicant.answer(Ok(members.into()));
        }
    })
}

/// The host loop that refuses every applicant the same way.
fn refuse(link: Arc<IrohLink>, refusal: Refusal) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(applicant) = link.applicant().await {
            applicant.answer(Err(refusal.clone()));
        }
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_with_a_ticket_joins_and_both_links_connect() {
    let issuer = Node::new("vps", &[free_address()]);
    let joining = Node::new("laptop", &[]);
    let members = [&issuer.member];
    let (joined, following) = watch::channel(listed(&members));
    let serving = Arc::new(issuer.bind_following(SPACE, following).await);
    let host = have_join(serving.clone(), joined);

    let secret = TicketSecret::generate();
    let ticket = Ticket::of(&issuer.member, None, secret).unwrap();
    let link = IrohLink::join(&joining.files, SPACE, &ticket, &joining.member)
        .await
        .unwrap();

    let connected = |link: &LinkState| *link == LinkState::Connected;
    until(&link, &issuer.member, connected).await;
    until(&serving, &joining.member, connected).await;

    link.close().await.unwrap();
    serving.close().await.unwrap();
    drop(serving);
    host.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_is_told_why_the_member_did_not_have_it_join() {
    let issuer = Node::new("vps", &[free_address()]);
    let joining = Node::new("laptop", &[]);
    let serving = Arc::new(issuer.bind(SPACE, &[&issuer.member]).await);
    let host = refuse(serving.clone(), Refusal::Ticket(TicketRefused::Expired));

    let secret = TicketSecret::generate();
    let ticket = Ticket::of(&issuer.member, None, secret).unwrap();
    let joined = IrohLink::join(&joining.files, SPACE, &ticket, &joining.member).await;
    assert!(matches!(
        joined,
        Err(JoinFailure::Refused(Refusal::Ticket(
            TicketRefused::Expired
        )))
    ));

    serving.close().await.unwrap();
    drop(serving);
    host.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_ticket_that_names_another_identity_key_proves_no_one() {
    let issuer = Node::new("vps", &[free_address()]);
    let joining = Node::new("laptop", &[]);
    let serving = Arc::new(issuer.bind(SPACE, &[&issuer.member]).await);
    let counting = serving.clone();
    let applicants = tokio::spawn(async move {
        let mut applicants = 0;
        while counting.applicant().await.is_some() {
            applicants += 1;
        }
        applicants
    });

    // A ticket over the issuer's endpoint and addresses, but pinned to another identity key.
    let another = Member {
        identity_key: enco_core::IdentityKey::new("another key".into()),
        ..issuer.member.clone()
    };
    let secret = TicketSecret::generate();
    let ticket = Ticket::of(&another, None, secret).unwrap();
    let joined = IrohLink::join(&joining.files, SPACE, &ticket, &joining.member).await;
    assert!(matches!(joined, Err(JoinFailure::Unproven)));

    // No applicant ever reached the host: closing the link ends the count at none.
    serving.close().await.unwrap();
    drop(serving);
    assert_eq!(within(applicants).await.unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nodes_of_different_space_versions_exchange_nothing_more() {
    let issuer = Node::new("vps", &[free_address()]);
    let joining = Node::new("laptop", &[]);
    let theirs = SpaceVersion(SPACE.0 + 1);
    let serving = issuer.bind(theirs, &[&issuer.member]).await;

    let secret = TicketSecret::generate();
    let ticket = Ticket::of(&issuer.member, None, secret).unwrap();
    let joined = IrohLink::join(&joining.files, SPACE, &ticket, &joining.member).await;
    assert!(matches!(
        joined,
        Err(JoinFailure::SpaceVersion { ours, theirs: their })
            if ours == SPACE && their == theirs
    ));
    serving.close().await.unwrap();
}
