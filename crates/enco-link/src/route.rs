//! Whether this node dials a member, and how long it waits between attempts.
use enco_core::Addresses;
use std::time::Duration;

/// How a node comes to be connected with another member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    /// This node knows a way to the member, and dials it.
    Dial,
    /// This node knows no way to the member and declares an address, at which the member dials
    /// it.
    Await,
    /// Neither declares an address and the Space runs no relay, so neither can reach the other.
    None,
}

/// The route from the node that declares `here` to the member that declares `there`; `relayed`
/// is whether the Space runs a relay this node can use.
///
/// A node dials whenever it knows a way to the member: an address the member declares, or a
/// relay. That the member could dial as well is no reason to leave it to the member, which may
/// hold older records until a connection brings it the new ones, or find its own way blocked.
/// When both dial at once, [`Peer::hold`] keeps both connections.
///
/// [`Peer::hold`]: crate::peer::Peer::hold
pub(crate) fn route(here: &Addresses, there: &Addresses, relayed: bool) -> Route {
    if relayed || !there.is_empty() {
        Route::Dial
    } else if !here.is_empty() {
        Route::Await
    } else {
        Route::None
    }
}

/// The wait after the first failed attempt in a row.
const REDIAL_FIRST: Duration = Duration::from_secs(1);

/// The longest wait between two attempts.
pub(crate) const REDIAL_LONGEST: Duration = Duration::from_secs(60);

/// The wait before the next attempt, after `failed` attempts in a row failed: it doubles with
/// each, from [`REDIAL_FIRST`] up to [`REDIAL_LONGEST`].
pub(crate) fn redial_delay(failed: u32) -> Duration {
    let doubled = 2u32.saturating_pow(failed.saturating_sub(1));
    REDIAL_FIRST.saturating_mul(doubled).min(REDIAL_LONGEST)
}

#[cfg(test)]
mod tests {
    use super::*;
    use enco_core::{
        EndpointId, IdentityKey, Member, MemberKind, NodeId, Relay, RelayCertificate, SealingKey,
    };
    use enco_space::indispensable_voters;

    fn declared(any: bool) -> Addresses {
        Addresses::new(any.then(|| "192.0.2.1:4433".parse().unwrap())).unwrap()
    }

    /// The hint that a Space cannot do without one of its voters is worked out from what the
    /// members declare, as the link works out its routes from it.
    #[test]
    fn a_voter_is_indispensable_when_the_routes_among_the_others_do_not_make_a_majority() {
        let voter = |full: bool, address: bool, relay: bool| Member {
            node: NodeId::new(),
            name: "voter".parse().unwrap(),
            kind: match full {
                true => MemberKind::full(SealingKey::new("sealing key".into())),
                false => MemberKind::Witness,
            },
            identity_key: IdentityKey::new("identity key".into()),
            endpoint: EndpointId::new("endpoint".into()),
            addresses: declared(address),
            relay: relay.then(|| Relay {
                url: "https://192.0.2.1:8443".parse().unwrap(),
                certificate: RelayCertificate::new("certificate".into()),
            }),
        };
        for layout in 0..1 << 6 {
            let bit = |bit: usize| layout >> bit & 1 == 1;
            let members =
                [0, 1, 2].map(|index| voter(index < 2, bit(2 * index), bit(2 * index + 1)));
            let voters = members.iter().map(|member| member.node).collect();
            let expected = [0, 1, 2].into_iter().filter(|&missing| {
                let [one, other] = [1, 2].map(|step| &members[(missing + step) % 3]);
                let relayed = one.relay.is_some() || other.relay.is_some();
                route(&one.addresses, &other.addresses, relayed) == Route::None
            });
            let expected: Vec<_> = expected.map(|index| &members[index]).collect();
            let found: Vec<_> = indispensable_voters(&members, &voters).collect();
            assert_eq!(found, expected, "layout {layout:06b}");
        }
        // One that votes alone was never to be done without.
        let alone = [voter(true, false, false)];
        let voters = [alone[0].node].into();
        assert_eq!(indispensable_voters(&alone, &voters).next(), None);
    }

    #[test]
    fn a_pair_connects_whenever_either_end_knows_a_way_that_works() {
        for case in 0..32 {
            // Each end knows what it declares itself. One end is behind: of the other it has what
            // that declared `before`. The Space may run a relay, which may be `up`.
            let [behind, before, current, relayed, up] =
                std::array::from_fn(|bit| case >> bit & 1 == 1);
            let relay_works = relayed && up;
            let ends = [
                (
                    route(&declared(behind), &declared(before), relayed),
                    (before && current) || relay_works,
                ),
                (
                    route(&declared(current), &declared(behind), relayed),
                    behind || relay_works,
                ),
            ];
            let knows_one = ends.iter().any(|(_, works)| *works);
            let connects = |(route, works): &(Route, bool)| *works && *route == Route::Dial;
            assert_eq!(
                ends.iter().any(connects),
                knows_one,
                "behind {behind}, before {before}, current {current}, relay {relayed}, up {up}"
            );
        }
    }

    #[test]
    fn the_wait_between_attempts_doubles_up_to_its_longest() {
        assert_eq!(redial_delay(1), REDIAL_FIRST);
        assert_eq!(redial_delay(2), REDIAL_FIRST * 2);
        assert_eq!(redial_delay(3), REDIAL_FIRST * 4);
        assert_eq!(redial_delay(u32::MAX), REDIAL_LONGEST);
    }
}
