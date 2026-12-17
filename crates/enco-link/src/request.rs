//! Requests on a connection the link holds: each takes a stream of its own, on which the request
//! goes one way and its answer the other.
//!
//! A message is its length, in four big-endian bytes, then that many bytes. An end that lets go
//! of a stream ends it as if it had said everything, so only the length tells a whole message
//! from one cut short.
use enco_host::link::{Incoming, MESSAGE_MAX_BYTES};
use futures_util::{StreamExt, stream::FuturesUnordered};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::sync::mpsc;

/// Where the requests that arrive wait for the host.
///
/// A member has as many requests under way as its connection lets it open streams, so what
/// waits here is bounded by the members.
pub(crate) type Queue = mpsc::UnboundedSender<Incoming>;

/// Send `request` on `connection` and wait for its answer.
///
/// Fails with the account of what failed: the request or the answer is longer than a message
/// may be, the connection was lost, or the other end let go of the request unanswered.
pub(crate) async fn ask(connection: &Connection, request: &[u8]) -> Result<Vec<u8>, String> {
    let (mut send, mut recv) = connection.open_bi().await.map_err(account)?;
    write(&mut send, request).await?;
    read(&mut recv).await
}

/// Take the requests the other end of `connection` sends into `queue`, and send each answer
/// the host gives, until the connection closes.
///
/// The requests are answered side by side, all within this future: dropping it lets go of
/// every one of them.
pub(crate) async fn serve(connection: &Connection, queue: &Queue) {
    let mut answering = FuturesUnordered::new();
    loop {
        tokio::select! {
            opened = connection.accept_bi() => match opened {
                Ok((send, recv)) => answering.push(answer(send, recv, queue)),
                Err(_) => return,
            },
            Some(()) = answering.next() => {}
        }
    }
}

/// Read one request, hand it to the host, and send what the host answers.
///
/// A request that does not arrive whole, or that the host lets go of, gets no answer: its
/// stream ends, which its sender reads as no answer.
async fn answer(mut send: SendStream, mut recv: RecvStream, queue: &Queue) {
    let answered = async {
        let (incoming, answered) = Incoming::new(read(&mut recv).await?);
        let gone = || "the host let go of the request".to_owned();
        queue.send(incoming).map_err(|_| gone())?;
        let answer = answered.await.map_err(|_| gone())?;
        write(&mut send, &answer).await
    };
    if let Err(reason) = answered.await {
        tracing::debug!(%reason, "a request from a member was not answered");
    }
}

async fn write(stream: &mut SendStream, message: &[u8]) -> Result<(), String> {
    let length = u32::try_from(message.len())
        .ok()
        .filter(|_| message.len() <= MESSAGE_MAX_BYTES)
        .ok_or_else(|| too_long(message.len()))?;
    stream
        .write_all(&length.to_be_bytes())
        .await
        .map_err(account)?;
    stream.write_all(message).await.map_err(account)
}

async fn read(stream: &mut RecvStream) -> Result<Vec<u8>, String> {
    let mut length = [0; 4];
    stream.read_exact(&mut length).await.map_err(account)?;
    let length = usize::try_from(u32::from_be_bytes(length))
        .ok()
        .filter(|length| *length <= MESSAGE_MAX_BYTES)
        .ok_or_else(|| "the other end sends a message longer than one may be".to_owned())?;
    let mut message = vec![0; length];
    stream.read_exact(&mut message).await.map_err(account)?;
    Ok(message)
}

fn too_long(length: usize) -> String {
    format!("a message of {length} bytes is longer than the {MESSAGE_MAX_BYTES} a message may be")
}

fn account(error: impl std::fmt::Display) -> String {
    error.to_string()
}
