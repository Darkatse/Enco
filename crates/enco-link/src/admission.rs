//! Admitting the other end of a connection: after the handshake, each end says which Space
//! version it speaks, and proves which node of the Space it is.
//!
//! The link holds a connection only once this exchange succeeded. It runs on the first stream
//! of the connection, which the dialing end opens, and each end makes every statement in bytes:
//!
//! 1. The dialing end sends its version and its claim.
//! 2. The accepting end sends its version, and nothing more when the two differ. Otherwise it
//!    sends [`ADMITTED`] and its own claim when it admits the dialing end's, and [`REFUSED`]
//!    when it does not.
//! 3. The dialing end sends [`ADMITTED`] when it admits that claim.
//!
//! The accepting end turns the dialing end away in the last bytes it writes, and closing the
//! connection then could discard them. It leaves the closing to the dialing end, which reads
//! them. The dialing end says nothing when it does not admit the answer: it closes, and the
//! accepting end learns nothing of why the dialer went away, only that the attempt came to no
//! connection.
//!
//! A node that was removed from the Space proves itself as a member does, and a member then tells
//! it of its removal by closing the connection with that as the reason: at once on a connection
//! the two hold as the node is removed, and otherwise on the next one the node dials.
use crate::{
    exchange::{self, ThisNode, exported, incomplete, parted, read, settle, version, write},
    proof::Claim,
    record::Record,
};
use enco_core::NodeId;
use enco_host::link::DialFailure;
use enco_space::SpaceVersion;
use iroh::endpoint::{Connection, ConnectionError, RecvStream, VarInt};

/// The label under which both ends export the connection value a member's claim is bound to.
const LABEL: &[u8] = b"enco space member proof";

/// The byte with which an end says that it admits the other as the node it claims to be.
const ADMITTED: u8 = 1;

/// The byte with which the accepting end says that it does not admit the dialing end.
const REFUSED: u8 = 0;

/// The close code with which a member says that the other end was removed from the Space.
///
/// No connection ends with it by accident: one that is lost, times out or is let go of ends with
/// another reason.
const REMOVED: VarInt = VarInt::from_u32(1);

/// A connection whose exchange succeeded: both ends speak one Space version, and each has
/// admitted the other as the node it claims to be.
#[derive(Debug, Clone)]
pub(crate) struct Admitted(Connection);

impl Admitted {
    /// The connection itself, to wait for its end or to close it.
    pub(crate) fn connection(&self) -> &Connection {
        &self.0
    }

    /// Whether this and `other` are one connection.
    pub(crate) fn is(&self, other: &Self) -> bool {
        // The identifier is unique among connections that exist, as both of these do.
        self.0.stable_id() == other.0.stable_id()
    }

    /// Whether the end that dialed this also dialed `other`, a connection of the same pair.
    pub(crate) fn same_dialer(&self, other: &Self) -> bool {
        self.0.side() == other.0.side()
    }

    /// Tell the other end that it was removed from the Space, by closing the connection with that
    /// reason.
    ///
    /// The other end knows which member says so, since the exchange proved it. Nothing confirms
    /// that it heard: when the word is lost, it is told on the next connection it dials.
    pub(crate) fn tell_removed(&self) {
        self.0.close(REMOVED, b"");
    }

    /// Whether the other end closed the connection telling this node that it was removed from the
    /// Space.
    pub(crate) fn told_removed(&self) -> bool {
        matches!(
            self.0.close_reason(),
            Some(ConnectionError::ApplicationClosed(closed)) if closed.error_code == REMOVED
        )
    }
}

impl ThisNode {
    /// Hold the exchange on `connection`, which this node dialed to reach the member whose
    /// record is `dialed`.
    ///
    /// On success the other end is that member. A connection that fails its exchange is closed.
    pub(crate) async fn dial(
        &self,
        connection: Connection,
        dialed: &Record,
    ) -> Result<Admitted, DialFailure> {
        let exchange = async {
            let exported = exported(&connection, LABEL)?;
            let (mut send, mut recv) = connection.open_bi().await.map_err(incomplete)?;
            let opening = [&self.version()[..], &self.claim(&exported)?.encode()].concat();
            write(&mut send, &opening).await?;
            let theirs = version(&mut recv).await?;
            if theirs != self.space {
                return Err(self.another_version(theirs));
            }
            let claim = answer(&mut recv).await?;
            if !dialed.admits(connection.remote_id(), &exported, &claim) {
                return Err(DialFailure::Unproven);
            }
            write(&mut send, &[ADMITTED]).await?;
            Ok(())
        };
        settle(&connection, exchange).await?;
        Ok(Admitted(connection))
    }

    /// Hold the exchange on `connection`, which the other end dialed, and return the node the
    /// other end proved to be.
    ///
    /// `known` finds another node of the Space, removed or not, by its identity. A connection
    /// that fails its exchange is closed.
    pub(crate) async fn accept<N: AsRef<Record>>(
        &self,
        connection: Connection,
        known: impl Fn(NodeId) -> Option<N>,
    ) -> Result<(N, Admitted), DialFailure> {
        let exchange = async {
            let exported = exported(&connection, LABEL)?;
            let (mut send, mut recv) = connection.accept_bi().await.map_err(incomplete)?;
            let theirs = version(&mut recv).await?;
            write(&mut send, &self.version()).await?;
            if theirs != self.space {
                parted(&connection).await;
                return Err(self.another_version(theirs));
            }
            let claim = exchange::claim(&mut recv).await?;
            let proven = claim.as_ref().and_then(|claim| {
                let admits = |node: &N| {
                    let record: &Record = node.as_ref();
                    record.admits(connection.remote_id(), &exported, claim)
                };
                known(claim.node).filter(admits)
            });
            let Some(node) = proven else {
                write(&mut send, &[REFUSED]).await?;
                parted(&connection).await;
                return Err(DialFailure::Unproven);
            };
            let answer = [&[ADMITTED][..], &self.claim(&exported)?.encode()].concat();
            write(&mut send, &answer).await?;
            admitted(&mut recv).await?;
            Ok(node)
        };
        let node = settle(&connection, exchange).await?;
        Ok((node, Admitted(connection)))
    }

    fn another_version(&self, theirs: SpaceVersion) -> DialFailure {
        DialFailure::SpaceVersion {
            ours: self.space,
            theirs,
        }
    }
}

/// The claim with which the accepting end answers that it admits this node.
///
/// Fails as refused when it answers that it does not, and as unproven when what it sends is
/// neither answer or carries no claim.
async fn answer(stream: &mut RecvStream) -> Result<Claim, DialFailure> {
    let mut verdict = [0];
    read(stream, &mut verdict).await?;
    match verdict {
        [ADMITTED] => exchange::claim(stream).await?.ok_or(DialFailure::Unproven),
        [REFUSED] => Err(DialFailure::Refused),
        _ => Err(DialFailure::Unproven),
    }
}

/// Read the dialing end's word that it admits this node.
async fn admitted(stream: &mut RecvStream) -> Result<(), DialFailure> {
    let mut word = [0];
    read(stream, &mut word).await?;
    match word {
        [ADMITTED] => Ok(()),
        _ => Err(incomplete("the dialing end did not say that it admits this node").into()),
    }
}
