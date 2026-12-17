//! Admitting the other end of a connection: after the handshake, each end says which Space
//! version it speaks, and proves which member it is.
//!
//! The link holds a connection only once this exchange succeeded. It runs on the first stream of
//! the connection, which the dialing end opens, and each end makes every statement in bytes:
//!
//! 1. The dialing end sends its version and its claim.
//! 2. The accepting end sends its version, and nothing more when the two differ. Otherwise it
//!    sends [`ADMITTED`] and its own claim when it admits the dialing end's, and [`REFUSED`]
//!    when it does not.
//! 3. The dialing end sends [`ADMITTED`] when it admits that claim.
//!
//! An end reports that the other speaks another version, did not prove itself, or refused it,
//! only from bytes it read. A stream that ends, a connection that closes and an exchange that
//! takes too long say none of this, whatever caused them: that attempt failed, and neither end
//! turned the other away. So nothing depends on the order in which an end lets go of a stream
//! and of its connection.
//!
//! The accepting end turns the dialing end away in the last bytes it writes, and closing the
//! connection then could discard them. It leaves the closing to the dialing end, which reads
//! them. The dialing end says nothing when it does not admit the answer: it closes, and the
//! accepting end keeps no account of why a dialer went away.
//!
//! In every Space version, the first four bytes an end sends on that stream are its version,
//! big-endian; what follows them belongs to the version. Two nodes of different versions
//! therefore still read each other's version, and exchange nothing more.
use crate::{
    identity::IdentityPair,
    proof::{Claim, Exported, LABEL},
    record::Record,
};
use enco_core::NodeId;
use enco_host::link::DialFailure;
use enco_space::SpaceVersion;
use iroh::endpoint::{
    Connection, ReadError, ReadExactError, RecvStream, SendStream, VarInt, WriteError,
};
use std::{fmt::Display, ops::Deref, time::Duration};

/// How long an end gives an exchange before it gives the attempt up.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(10);

/// The close code the link gives when it closes a connection. It carries no meaning: what an
/// end has to say to the other, it says in the exchange.
pub(crate) const DONE: VarInt = VarInt::from_u32(0);

/// The byte with which an end says that it admits the other as the member it claims to be.
const ADMITTED: u8 = 1;

/// The byte with which the accepting end says that it does not admit the dialing end.
const REFUSED: u8 = 0;

/// This node, as it enters an exchange.
#[derive(Debug)]
pub(crate) struct ThisNode {
    /// This node's identity.
    pub(crate) node: NodeId,
    /// What this node proves itself with.
    pub(crate) identity: IdentityPair,
    /// The Space version this node speaks.
    pub(crate) space: SpaceVersion,
}

/// A connection whose exchange succeeded: both ends speak one Space version, and each has
/// admitted the other as the member it proved to be.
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
            let exported = exported(&connection)?;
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
            write(&mut send, &[ADMITTED]).await
        };
        settle(&connection, exchange).await?;
        Ok(Admitted(connection))
    }

    /// Hold the exchange on `connection`, which the other end dialed; `member` finds another
    /// member by its identity. Returns the member the other end proved to be.
    ///
    /// A connection that fails its exchange is closed.
    pub(crate) async fn accept<M>(
        &self,
        connection: Connection,
        member: impl Fn(NodeId) -> Option<M>,
    ) -> Result<(M, Admitted), DialFailure>
    where
        M: Deref<Target: AsRef<Record>>,
    {
        let exchange = async {
            let exported = exported(&connection)?;
            let (mut send, mut recv) = connection.accept_bi().await.map_err(incomplete)?;
            let theirs = version(&mut recv).await?;
            write(&mut send, &self.version()).await?;
            if theirs != self.space {
                turned_away(&connection).await;
                return Err(self.another_version(theirs));
            }
            let claim = claim(&mut recv).await?;
            let proven = claim.as_ref().and_then(|claim| {
                let admits = |member: &M| {
                    let record: &Record = (**member).as_ref();
                    record.admits(connection.remote_id(), &exported, claim)
                };
                member(claim.node).filter(admits)
            });
            let Some(member) = proven else {
                write(&mut send, &[REFUSED]).await?;
                turned_away(&connection).await;
                return Err(DialFailure::Unproven);
            };
            let answer = [&[ADMITTED][..], &self.claim(&exported)?.encode()].concat();
            write(&mut send, &answer).await?;
            admitted(&mut recv).await?;
            Ok(member)
        };
        let member = settle(&connection, exchange).await?;
        Ok((member, Admitted(connection)))
    }

    fn version(&self) -> [u8; 4] {
        self.space.0.to_be_bytes()
    }

    fn claim(&self, exported: &Exported) -> Result<Claim, DialFailure> {
        Claim::make(&self.identity, exported, self.node)
            .map_err(|error| incomplete(format!("signing this node's claim failed: {error}")))
    }

    fn another_version(&self, theirs: SpaceVersion) -> DialFailure {
        DialFailure::SpaceVersion {
            ours: self.space,
            theirs,
        }
    }
}

/// Bound `exchange` in time, and close `connection` when it fails.
async fn settle<T>(
    connection: &Connection,
    exchange: impl Future<Output = Result<T, DialFailure>>,
) -> Result<T, DialFailure> {
    let outcome = tokio::time::timeout(EXCHANGE_TIMEOUT, exchange)
        .await
        .unwrap_or_else(|_| {
            let seconds = EXCHANGE_TIMEOUT.as_secs();
            Err(incomplete(format!("it took longer than {seconds} s")))
        });
    if outcome.is_err() {
        connection.close(DONE, b"");
    }
    outcome
}

/// Wait until the other end, which the last bytes this end wrote turn away, has closed the
/// connection.
///
/// Closing it here could discard those bytes before that end has read them.
async fn turned_away(connection: &Connection) {
    connection.closed().await;
}

/// The failure of an exchange that ended before either end had turned the other away.
fn incomplete(reason: impl Display) -> DialFailure {
    DialFailure::NoConnection {
        reason: format!("the exchange that follows the handshake was not completed: {reason}"),
    }
}

/// What both ends of `connection` export from its TLS session, and no one else can.
fn exported(connection: &Connection) -> Result<Exported, DialFailure> {
    let mut exported = Exported::default();
    connection
        .export_keying_material(&mut exported, LABEL, b"")
        .map_err(|_| incomplete("the connection's TLS session exported no value"))?;
    Ok(exported)
}

async fn write(stream: &mut SendStream, bytes: &[u8]) -> Result<(), DialFailure> {
    // A lost connection gives its own account, which says more than that it was lost.
    stream.write_all(bytes).await.map_err(|error| match error {
        WriteError::ConnectionLost(lost) => incomplete(lost),
        error => incomplete(error),
    })
}

/// Fill `bytes` with what `stream` carries next.
async fn read(stream: &mut RecvStream, bytes: &mut [u8]) -> Result<(), DialFailure> {
    // As for a write: the lost connection's own account is the reason.
    stream.read_exact(bytes).await.map_err(|error| match error {
        ReadExactError::ReadError(ReadError::ConnectionLost(lost)) => incomplete(lost),
        error => incomplete(error),
    })
}

/// The Space version the other end speaks: the first four bytes of what it sends.
async fn version(stream: &mut RecvStream) -> Result<SpaceVersion, DialFailure> {
    let mut bytes = [0; 4];
    read(stream, &mut bytes).await?;
    Ok(SpaceVersion(u32::from_be_bytes(bytes)))
}

/// The claim the other end sends next; none when what it sends there is not a claim.
async fn claim(stream: &mut RecvStream) -> Result<Option<Claim>, DialFailure> {
    let mut bytes = vec![0; Claim::encoded_len()];
    read(stream, &mut bytes).await?;
    Ok(Claim::decode(&bytes))
}

/// The claim with which the accepting end answers that it admits this node.
///
/// Fails as refused when it answers that it does not, and as unproven when what it sends is
/// neither answer or carries no claim.
async fn answer(stream: &mut RecvStream) -> Result<Claim, DialFailure> {
    let mut verdict = [0];
    read(stream, &mut verdict).await?;
    match verdict {
        [ADMITTED] => claim(stream).await?.ok_or(DialFailure::Unproven),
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
        _ => Err(incomplete(
            "the dialing end did not say that it admits this node",
        )),
    }
}
