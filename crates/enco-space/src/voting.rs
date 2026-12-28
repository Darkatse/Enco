//! Who decides a command: a majority of the members that vote, in contact with one another.
use enco_core::{Member, NodeId};
use std::collections::BTreeSet;

/// Whether `count` of `voters` are more than half of them.
pub fn is_majority(count: usize, voters: &BTreeSet<NodeId>) -> bool {
    2 * count > voters.len()
}

/// The ones of `members` that are among `voters`, in the order of `members`.
pub fn voting_members<'a>(
    members: &'a [Member],
    voters: &BTreeSet<NodeId>,
) -> impl Iterator<Item = &'a Member> {
    members
        .iter()
        .filter(|member| voters.contains(&member.node))
}

/// The [`voting_members`] that nothing can be decided without, though the others are a majority:
/// without it, no full node among the others reaches enough of them.
///
/// It judges by what `members`, the Space's members, declare: two nodes reach each other when one
/// of them declares an address, or a member that is there runs a relay. Whether what is declared
/// works is not known here. A voter that is alone on the list is none of these, for no other one
/// was ever to go on without it.
pub fn indispensable_voters<'a>(
    members: &'a [Member],
    voters: &BTreeSet<NodeId>,
) -> impl Iterator<Item = &'a Member> {
    voting_members(members, voters).filter(move |voter| {
        let others = voters.len() - 1;
        is_majority(others, voters) && !go_on_without(voter.node, members, voters)
    })
}

/// Whether a full node among the `voters` that are there while `away` is not reaches a majority of
/// them, itself included.
fn go_on_without(away: NodeId, members: &[Member], voters: &BTreeSet<NodeId>) -> bool {
    let there = |member: &&Member| member.node != away;
    let relayed = members
        .iter()
        .filter(there)
        .any(|member| member.relay.is_some());
    let present: Vec<_> = voting_members(members, voters).filter(there).collect();
    let reaches = |one: &Member, other: &Member| {
        let dialed = !one.addresses.is_empty() || !other.addresses.is_empty();
        one.node == other.node || dialed || relayed
    };
    let mut full = present.iter().filter(|member| member.as_full().is_some());
    full.any(|one| {
        let reached = present.iter().filter(|other| reaches(one, other));
        is_majority(reached.count(), voters)
    })
}
