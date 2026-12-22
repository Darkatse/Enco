//! What every exchange on a connection shares: the version first, a claim bound to the
//! connection, a bound in time, and the order in which an end closes.
//!
//! In every Space version, the first four bytes an end sends on the stream are its version,
//! big-endian; what follows them belongs to the version. Two nodes of different versions
//! therefore still read each other's version, and exchange nothing more.
//!
//! An end reports only what it read: a stream that ends, a connection that closes and an
//! exchange that takes too long end it incomplete, whatever caused them. So nothing depends on
//! the order in which an end lets go of a stream and of its connection.
use crate::{
    identity::IdentityPair,
    proof::{Claim, Exported},
};
use enco_core::NodeId;
use enco_host::link::DialFailure;
use enco_space::SpaceVersion;
use iroh::endpoint::{
    Connection, ReadError, ReadExactError, RecvStream, SendStream, VarInt, WriteError,
};
use std::{fmt::Display, time::Duration};

/// How long an end gives an exchange before it gives the attempt up.
pub(crate) const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(10);

/// The close code the link gives when it closes a connection. It carries no meaning: what an
/// end has to say to the other during an exchange, it says in bytes.
///
/// Only a connection whose exchange succeeded is ever closed with a reason, by
/// [`Admitted::tell_removed`].
///
/// [`Admitted::tell_removed`]: crate::admission::Admitted::tell_removed
pub(crate) const DONE: VarInt = VarInt::from_u32(0);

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

impl ThisNode {
    /// The version this node speaks, as the first four bytes it sends.
    pub(crate) fn version(&self) -> [u8; 4] {
        self.space.0.to_be_bytes()
    }

    /// This node's claim on the connection that exported `exported`.
    pub(crate) fn claim(&self, exported: &Exported) -> Result<Claim, Incomplete> {
        Claim::make(&self.identity, exported, self.node)
            .map_err(|error| Incomplete(format!("signing this node's claim failed: {error}")))
    }
}

/// An exchange ended before either end had said what it had to.
#[derive(Debug)]
pub(crate) struct Incomplete(pub(crate) String);

impl std::fmt::Display for Incomplete {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

impl From<Incomplete> for DialFailure {
    fn from(incomplete: Incomplete) -> Self {
        DialFailure::NoConnection {
            reason: format!(
                "the exchange that follows the handshake was not completed: {}",
                incomplete.0
            ),
        }
    }
}

/// An exchange that ended before either end had said what it had to, with `reason` as its
/// account; `?` converts it into the error the exchange at hand reports.
pub(crate) fn incomplete(reason: impl Display) -> Incomplete {
    Incomplete(reason.to_string())
}

/// Bound `exchange` in time, and close `connection` when it fails.
pub(crate) async fn settle<T, E: From<Incomplete>>(
    connection: &Connection,
    exchange: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    let outcome = tokio::time::timeout(EXCHANGE_TIMEOUT, exchange)
        .await
        .unwrap_or_else(|_| {
            let seconds = EXCHANGE_TIMEOUT.as_secs();
            Err(incomplete(format!("it took longer than {seconds} s")).into())
        });
    if outcome.is_err() {
        connection.close(DONE, b"");
    }
    outcome
}

/// Wait until the other end, which reads the last bytes this end wrote, has closed the
/// connection; closing here could discard them.
pub(crate) async fn parted(connection: &Connection) {
    connection.closed().await;
}

/// Write `bytes` to `stream`.
pub(crate) async fn write(stream: &mut SendStream, bytes: &[u8]) -> Result<(), Incomplete> {
    // A lost connection gives its own account, which says more than that it was lost.
    stream.write_all(bytes).await.map_err(|error| match error {
        WriteError::ConnectionLost(lost) => Incomplete(lost.to_string()),
        error => Incomplete(error.to_string()),
    })
}

/// Fill `bytes` with what `stream` carries next.
pub(crate) async fn read(stream: &mut RecvStream, bytes: &mut [u8]) -> Result<(), Incomplete> {
    // As for a write: the lost connection's own account is the reason.
    stream.read_exact(bytes).await.map_err(|error| match error {
        ReadExactError::ReadError(ReadError::ConnectionLost(lost)) => Incomplete(lost.to_string()),
        error => Incomplete(error.to_string()),
    })
}

/// The Space version the other end speaks: the first four bytes of what it sends.
pub(crate) async fn version(stream: &mut RecvStream) -> Result<SpaceVersion, Incomplete> {
    let mut bytes = [0; 4];
    read(stream, &mut bytes).await?;
    Ok(SpaceVersion(u32::from_be_bytes(bytes)))
}

/// The claim the other end sends next; none when what it sends there is not a claim.
pub(crate) async fn claim(stream: &mut RecvStream) -> Result<Option<Claim>, Incomplete> {
    let mut bytes = vec![0; Claim::encoded_len()];
    read(stream, &mut bytes).await?;
    Ok(Claim::decode(&bytes))
}

/// What both ends of `connection` export from its TLS session under `label`, and no one else
/// can.
pub(crate) fn exported(
    connection: &Connection,
    label: &'static [u8],
) -> Result<Exported, Incomplete> {
    let mut value = [0; 32];
    connection
        .export_keying_material(&mut value, label, b"")
        .map_err(|_| Incomplete("the connection's TLS session exported no value".into()))?;
    Ok(Exported { label, value })
}
