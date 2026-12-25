//! Requests on a connection the link holds: each takes a stream of its own, on which the request
//! goes one way and its answer the other, framed as [`frame`] frames.
use crate::frame;
use enco_core::NodeId;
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
/// may be, the connection was lost, or the other end let go of the request unanswered. Dropping
/// the future stops the stream the answer would come on, which tells the other end.
pub(crate) async fn ask(connection: &Connection, request: &[u8]) -> Result<Vec<u8>, String> {
    let (mut send, mut recv) = connection.open_bi().await.map_err(account)?;
    frame::write(&mut send, request, MESSAGE_MAX_BYTES).await?;
    frame::read(&mut recv, MESSAGE_MAX_BYTES).await
}

/// Take the requests that `member`, the other end of `connection`, sends into `queue`, and send
/// each answer the host gives, until the connection closes.
///
/// The requests are answered side by side, all within this future: dropping it lets go of
/// every one of them.
pub(crate) async fn serve(member: NodeId, connection: &Connection, queue: &Queue) {
    let mut answering = FuturesUnordered::new();
    loop {
        tokio::select! {
            opened = connection.accept_bi() => match opened {
                Ok((send, recv)) => answering.push(answer(member, send, recv, queue)),
                Err(_) => return,
            },
            Some(()) = answering.next() => {}
        }
    }
}

/// Read one request, hand it to the host, and send what the host answers.
///
/// A request that does not arrive whole, or that the host lets go of, gets no answer: its
/// stream ends, which its sender reads as no answer. Once the sender gives the request up, so
/// does this, and the host hears of it.
async fn answer(member: NodeId, mut send: SendStream, mut recv: RecvStream, queue: &Queue) {
    let answered = async {
        let request = frame::read(&mut recv, MESSAGE_MAX_BYTES).await?;
        let (incoming, answered) = Incoming::new(member, request);
        let gone = || "the host let go of the request".to_owned();
        queue.send(incoming).map_err(|_| gone())?;
        let answer = tokio::select! {
            answer = answered => answer.map_err(|_| gone())?,
            _ = send.stopped() => return Err("its sender gave it up".to_owned()),
        };
        frame::write(&mut send, &answer, MESSAGE_MAX_BYTES).await
    };
    if let Err(reason) = answered.await {
        tracing::debug!(%reason, "a request from a member was not answered");
    }
}

fn account(error: impl std::fmt::Display) -> String {
    error.to_string()
}
