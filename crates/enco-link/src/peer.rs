//! How this node stands with one other member: where it is dialed and by which end, the
//! connection held with it, or why the latest attempt to connect failed.
use crate::{admission::Admitted, exchange::DONE, record::Record, route::Route};
use enco_core::{Addresses, NodeId};
use enco_host::link::{Apart, DialFailure, LinkState};
use std::sync::Arc;
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

/// Another member of the Space, and how this node stands with it.
#[derive(Debug)]
pub(crate) struct Peer {
    /// What the link read of the member's record: the keys, which do not change.
    pub(crate) record: Arc<Record>,
    /// Cancelled once the member was removed from the Space: it is dialed no more, and told so on
    /// the connections held with it.
    pub(crate) removed: CancellationToken,
    /// Whether this end decides which connection the pair keeps, as the end with the smaller
    /// identity does.
    decides: bool,
    standing: watch::Sender<Standing>,
    /// Ends the wait between two attempts, so a change is tried at once.
    wake: Notify,
}

/// How this node stands with a member right now.
#[derive(Debug)]
struct Standing {
    /// Where the member is dialed, as its record has it now.
    addresses: Addresses,
    /// Which end dials, as this node's records have it now.
    route: Route,
    /// The connections held with the member, the latest last: one, and for a moment another
    /// when both ends dialed.
    connections: Vec<Admitted>,
    /// Why the latest attempt to connect failed, whichever end dialed it.
    ///
    /// It is none once a connection is held, or where the member is reached changes, until
    /// another attempt fails.
    failed: Option<DialFailure>,
}

impl Standing {
    /// Whether this node is to dial the member: it holds no connection with it, and knows a way
    /// to it.
    fn is_to_dial(&self) -> bool {
        self.connections.is_empty() && self.route == Route::Dial
    }
}

impl Peer {
    /// The member whose record is `record`, as node `this` meets it: dialed at `addresses`,
    /// reached by `route`, and with no connection held.
    pub(crate) fn new(this: NodeId, record: Record, addresses: Addresses, route: Route) -> Self {
        Self {
            decides: this < record.node,
            record: Arc::new(record),
            removed: CancellationToken::new(),
            standing: watch::Sender::new(Standing {
                addresses,
                route,
                connections: Vec::new(),
                failed: None,
            }),
            wake: Notify::new(),
        }
    }

    /// Where the member's record says it is dialed.
    pub(crate) fn addresses(&self) -> Addresses {
        self.standing.borrow().addresses.clone()
    }

    /// Have the member dialed at `addresses` and reached by `route` from now on.
    ///
    /// When either changes, why the latest attempt failed no longer says how the two stand, and
    /// the member is dialed again at once. A connection held with it stays.
    pub(crate) fn update(&self, addresses: Addresses, route: Route) {
        let changed = self.standing.send_if_modified(|standing| {
            let changed = standing.addresses != addresses || standing.route != route;
            if changed {
                standing.addresses = addresses;
                standing.route = route;
                standing.failed = None;
            }
            changed
        });
        if changed {
            self.wake();
        }
    }

    /// Have the member dialed again at once, as when the Space's relays change.
    pub(crate) fn wake(&self) {
        self.wake.notify_one();
    }

    /// Wait until [`Peer::update`] or [`Peer::wake`] asks for an attempt.
    pub(crate) async fn woken(&self) {
        self.wake.notified().await;
    }

    /// How this node's link stands with the member now.
    pub(crate) fn state(&self) -> LinkState {
        match self.connection() {
            Ok(_) => LinkState::Connected,
            Err(apart) => LinkState::Apart(apart),
        }
    }

    /// The connection held with the member, or how this node stands apart from it.
    pub(crate) fn connection(&self) -> Result<Admitted, Apart> {
        let standing = self.standing.borrow();
        if let Some(latest) = standing.connections.last() {
            return Ok(latest.clone());
        }
        let failed = standing.failed.clone();
        Err(match standing.route {
            Route::Dial => Apart::Dialing { failed },
            Route::Await => Apart::Awaited { failed },
            Route::None => Apart::NoRoute,
        })
    }

    /// Wait until this node is to dial the member: it holds no connection with it, and knows a
    /// way to it.
    pub(crate) async fn to_dial(&self) {
        self.until(Standing::is_to_dial).await;
    }

    /// Wait until this node is not to dial the member: it holds a connection with it, whichever
    /// end dialed, or knows no way to it.
    pub(crate) async fn not_to_dial(&self) {
        self.until(|standing| !standing.is_to_dial()).await;
    }

    async fn until(&self, reached: impl FnMut(&Standing) -> bool) {
        let mut standing = self.standing.subscribe();
        // The sender lives as long as `self`, so the wait ends only with a value.
        let _ = standing.wait_for(reached).await;
    }

    /// Hold `admitted`, a connection with the member, until it closes.
    ///
    /// A pair keeps one connection. When both ends dialed there are two, which each end may see
    /// in another order, so one end decides for both: it keeps the latest and closes the
    /// others, and the other end is left with that one. The connection is held for as long as
    /// this future lives, and let go of when it is dropped.
    pub(crate) async fn hold(&self, admitted: Admitted) {
        let mut replaced = Vec::new();
        self.standing.send_modify(|standing| {
            if self.decides {
                replaced = std::mem::take(&mut standing.connections);
            }
            standing.connections.push(admitted.clone());
            standing.failed = None;
        });
        let _holding = Holding {
            peer: self,
            admitted: &admitted,
        };
        for replaced in replaced {
            replaced.connection().close(DONE, b"");
        }
        admitted.connection().closed().await;
    }

    /// Record why the latest attempt to connect with the member failed, whichever end dialed
    /// it, unless a connection is held.
    pub(crate) fn failed(&self, failure: DialFailure) {
        self.standing.send_if_modified(|standing| {
            let apart = standing.connections.is_empty();
            if apart {
                standing.failed = Some(failure);
            }
            apart
        });
    }
}

/// A connection for as long as [`Peer::hold`] holds it.
struct Holding<'a> {
    peer: &'a Peer,
    admitted: &'a Admitted,
}

impl Drop for Holding<'_> {
    /// Let go of the connection, which has closed or which the link gives up.
    fn drop(&mut self) {
        self.peer.standing.send_modify(|standing| {
            standing.connections.retain(|held| !held.is(self.admitted));
        });
    }
}
