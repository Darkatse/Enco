//! Which end of a pair of members dials the other, and how long it waits between attempts.
use enco_core::NodeId;
use std::time::Duration;

/// How a node comes to be connected with another member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    /// This node dials the member.
    Dial,
    /// The member dials this node.
    Await,
    /// Neither declares an address, so neither can dial the other.
    None,
}

/// An end of a pair of members: its identity, and whether it declares an address.
pub(crate) type End = (NodeId, bool);

/// The route from `here` to `there`.
///
/// The end that can reach the other dials. When each can reach the other, the one with the
/// smaller identity dials, so the two ends of a pair never both dial.
pub(crate) fn route((here, here_declares): End, (there, there_declares): End) -> Route {
    match (here_declares, there_declares) {
        (false, false) => Route::None,
        (false, true) => Route::Dial,
        (true, false) => Route::Await,
        (true, true) if here < there => Route::Dial,
        (true, true) => Route::Await,
    }
}

/// The wait after the first failed attempt in a row.
const REDIAL_FIRST: Duration = Duration::from_secs(1);

/// The longest wait between two attempts.
const REDIAL_LONGEST: Duration = Duration::from_secs(60);

/// The wait before the next attempt, after `failed` attempts in a row failed: it doubles with
/// each, from [`REDIAL_FIRST`] up to [`REDIAL_LONGEST`].
pub(crate) fn redial_delay(failed: u32) -> Duration {
    let doubled = 2u32.saturating_pow(failed.saturating_sub(1));
    REDIAL_FIRST.saturating_mul(doubled).min(REDIAL_LONGEST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one_end_of_a_pair_dials_when_either_declares_an_address() {
        let (low, high): (NodeId, NodeId) = (
            "00000000000000000000000001".parse().unwrap(),
            "00000000000000000000000002".parse().unwrap(),
        );
        let both = |low_declares, high_declares| {
            let (low, high) = ((low, low_declares), (high, high_declares));
            (route(low, high), route(high, low))
        };
        assert_eq!(both(false, false), (Route::None, Route::None));
        assert_eq!(both(true, false), (Route::Await, Route::Dial));
        assert_eq!(both(false, true), (Route::Dial, Route::Await));
        assert_eq!(both(true, true), (Route::Dial, Route::Await));
    }

    #[test]
    fn the_wait_between_attempts_doubles_up_to_its_longest() {
        assert_eq!(redial_delay(1), REDIAL_FIRST);
        assert_eq!(redial_delay(2), REDIAL_FIRST * 2);
        assert_eq!(redial_delay(3), REDIAL_FIRST * 4);
        assert_eq!(redial_delay(u32::MAX), REDIAL_LONGEST);
    }
}
