//! How this node stands with one other member: the connection held with it, or why the latest
//! attempt to dial it failed.
use crate::{admission::Admitted, exchange::DONE, record::Record, route::Route};
use enco_host::link::{DialFailure, LinkStanding};
use tokio::sync::watch;

/// Another member of the Space, and how this node stands with it.
#[derive(Debug)]
pub(crate) struct Peer {
    /// What the link reads of the member's record.
    pub(crate) record: Record,
    /// Which end of the pair dials.
    pub(crate) route: Route,
    held: watch::Sender<Held>,
}

/// What this node holds of a member: a connection, or none.
#[derive(Debug)]
enum Held {
    /// The connection held with the member.
    Connection(Admitted),
    /// None is held; `failed` is why the latest attempt to connect failed, whichever end
    /// dialed it.
    Nothing { failed: Option<DialFailure> },
}

impl AsRef<Record> for Peer {
    fn as_ref(&self) -> &Record {
        &self.record
    }
}

impl Peer {
    /// The member whose record is `record`, reached by `route`, with no connection held.
    pub(crate) fn new(record: Record, route: Route) -> Self {
        Self {
            record,
            route,
            held: watch::Sender::new(Held::Nothing { failed: None }),
        }
    }

    /// How this node's link stands with the member now.
    pub(crate) fn standing(&self) -> LinkStanding {
        match (&*self.held.borrow(), self.route) {
            (Held::Connection(_), _) => LinkStanding::Connected,
            (Held::Nothing { failed }, Route::Dial) => LinkStanding::Dialing {
                failed: failed.clone(),
            },
            (Held::Nothing { failed }, Route::Await) => LinkStanding::Awaited {
                failed: failed.clone(),
            },
            (Held::Nothing { .. }, Route::None) => LinkStanding::NoRoute,
        }
    }

    /// The connection held with the member; none while none is held.
    pub(crate) fn connection(&self) -> Option<Admitted> {
        match &*self.held.borrow() {
            Held::Connection(admitted) => Some(admitted.clone()),
            Held::Nothing { .. } => None,
        }
    }

    /// Wait until no connection with the member is held.
    pub(crate) async fn apart(&self) {
        let mut held = self.held.subscribe();
        // The sender lives as long as `self`, so the wait ends only with a value.
        let _ = held
            .wait_for(|held| matches!(held, Held::Nothing { .. }))
            .await;
    }

    /// Hold `admitted`, a connection with the member, until it closes.
    ///
    /// A pair has one connection: the one held before is closed in favour of this one. The
    /// connection is held for as long as this future lives, and let go of when it is dropped.
    pub(crate) async fn hold(&self, admitted: Admitted) {
        let holding = Holding {
            peer: self,
            admitted: admitted.clone(),
        };
        if let Held::Connection(replaced) = self.held.send_replace(Held::Connection(admitted)) {
            replaced.connection().close(DONE, b"");
        }
        holding.admitted.connection().closed().await;
    }

    /// Record why the latest attempt to connect with the member failed, whichever end dialed
    /// it, unless a connection is held.
    pub(crate) fn failed(&self, failure: DialFailure) {
        self.held.send_if_modified(|held| match held {
            Held::Nothing { failed } => {
                *failed = Some(failure);
                true
            }
            Held::Connection(_) => false,
        });
    }
}

/// A connection for as long as [`Peer::hold`] holds it.
struct Holding<'a> {
    peer: &'a Peer,
    admitted: Admitted,
}

impl Drop for Holding<'_> {
    /// Let go of the connection, unless another has replaced it and is the one held now.
    fn drop(&mut self) {
        self.peer.held.send_if_modified(|held| {
            let this = matches!(held, Held::Connection(held) if held.is(&self.admitted));
            if this {
                *held = Held::Nothing { failed: None };
            }
            this
        });
    }
}
