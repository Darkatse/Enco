//! How this node answers what the other members ask: each request goes to the one that answers
//! its kind.
//!
//! The log appends go to the replica one at a time, in the order they arrived; every other
//! request is answered on its own, so that none waits for another. Each answer is given in a
//! task of its own: one that panics loses only that answer, and the first panic is raised again
//! once answering ends, so that stopping the exchange reports it.
use super::{
    Exchange, Question,
    wire::{self, GetAnswer, Request},
};
use crate::{
    link::Incoming,
    store::content::{Content, Contents},
};
use enco_core::CommandId;
use enco_kernel::ContentKind;
use std::{any::Any, future::Future, sync::Arc};
use tokio::{sync::mpsc, task::JoinSet};
use tokio_util::sync::CancellationToken;

/// A log append that arrived, with its body, waiting for the replica.
pub(super) type Queued = (Incoming, Vec<u8>);

/// Give each log append `queued` to `on_append` in turn, in the order they arrived, until `stop`:
/// the answer to one is given before the next is taken.
pub(super) async fn append_in_order<A, FA>(
    mut queued: mpsc::UnboundedReceiver<Queued>,
    on_append: A,
    stop: CancellationToken,
) where
    A: Fn(Vec<u8>) -> FA,
    FA: Future<Output = Option<Vec<u8>>> + Send + 'static,
{
    let mut answers = Answers::new(stop.clone());
    let appending = async {
        while let Some((incoming, body)) = queued.recv().await {
            answers.spawn(answer(incoming, on_append(body)));
            answers.ended().await;
        }
    };
    stop.run_until_cancelled(appending).await;
    answers.finish().await;
}

/// What reads the requests the other members send this node, and hands each to the one that
/// answers it.
pub(super) struct Inbound<S> {
    /// What the requests arrive over, and what answers those that no other field is for.
    pub(super) exchange: Arc<Exchange>,
    /// The log appends, which the replica takes one at a time in the order they arrived.
    pub(super) appends: mpsc::UnboundedSender<Queued>,
    /// What answers a handed command.
    pub(super) on_submit: S,
}

impl<S, FS> Inbound<S>
where
    S: Fn(Vec<u8>) -> FS,
    FS: Future<Output = Option<Vec<u8>>> + Send + 'static,
{
    /// Read requests until `stop` or until the link takes no more; then wait for the answers
    /// still being given, which `stop` gives up.
    pub(super) async fn read(self, stop: CancellationToken) {
        let mut answers = Answers::new(stop.clone());
        loop {
            tokio::select! {
                biased;
                () = stop.cancelled() => break,
                Some(()) = answers.ended() => {}
                incoming = self.exchange.link.incoming() => match incoming {
                    Some(incoming) => self.route(incoming, &mut answers),
                    None => break,
                },
            }
        }
        answers.finish().await;
    }

    /// Hand `incoming` to the one that answers its kind; an answer given on its own is given among
    /// `answers`.
    fn route(&self, incoming: Incoming, answers: &mut Answers) {
        let request = match wire::decode(incoming.request()) {
            Ok(request) => request,
            Err(error) => {
                tracing::error!(%error, "a request from another member is not one this node reads");
                return;
            }
        };
        let exchange = Arc::clone(&self.exchange);
        match request {
            Request::Append(body) => {
                let body = body.to_vec();
                // No one takes appends after `stop`: such a one goes unanswered.
                let _ = self.appends.send((incoming, body));
            }
            Request::Submit(body) => {
                let answering = (self.on_submit)(body.to_vec());
                answers.spawn(answer(incoming, answering));
            }
            Request::Put {
                command,
                kind,
                bytes,
            } => {
                let bytes = bytes.to_vec();
                let answering =
                    async move { stored(&exchange.contents, command, kind, &bytes).await };
                answers.spawn(answer(incoming, answering));
            }
            Request::Get { content, from } => {
                let answering = async move { Some(held(&exchange.contents, content, from).await) };
                answers.spawn(answer(incoming, answering));
            }
            Request::Report => exchange.questions.hand(Question::Report, incoming),
            Request::Hold(body) => match serde_json::from_slice(body) {
                Ok(question) => exchange.questions.hand(Question::Hold(question), incoming),
                Err(error) => {
                    tracing::error!(%error, "a question from another member is not one this node reads");
                }
            },
            Request::Commits(body) => {
                let (member, body) = (incoming.from(), body.to_vec());
                let answering = async move { exchange.trees.answer(member, &body).await };
                answers.spawn(answer_while_awaited(incoming, answering));
            }
            Request::Inputs(body) => {
                let (member, body) = (incoming.from(), body.to_vec());
                let answering = async move { exchange.answer_inputs(member, &body).await };
                answers.spawn(answer_while_awaited(incoming, answering));
            }
        }
    }
}

/// Answers being given, each in a task of its own that ends by itself once answering stops, and
/// the first panic among them.
struct Answers {
    stop: CancellationToken,
    running: JoinSet<()>,
    panicked: Option<Box<dyn Any + Send>>,
}

impl Answers {
    fn new(stop: CancellationToken) -> Self {
        Self {
            stop,
            running: JoinSet::new(),
            panicked: None,
        }
    }

    /// Give `answer` in a task of its own, which gives it up at `stop`.
    fn spawn(&mut self, answer: impl Future<Output = ()> + Send + 'static) {
        let stop = self.stop.clone();
        self.running.spawn(async move {
            stop.run_until_cancelled(answer).await;
        });
    }

    /// Wait until one of the answers has ended; none when none is being given.
    ///
    /// An answer that panics leaves the others being given.
    async fn ended(&mut self) -> Option<()> {
        let ended = self.running.join_next().await?;
        let panic = ended.err().and_then(|error| error.try_into_panic().ok());
        self.panicked = self.panicked.take().or(panic);
        Some(())
    }

    /// Wait until every answer has ended; a panic among them is raised again, so that stopping
    /// the exchange reports it.
    async fn finish(mut self) {
        while self.ended().await.is_some() {}
        if let Some(panic) = self.panicked {
            std::panic::resume_unwind(panic);
        }
    }
}

/// Give `incoming` the answer `answering` comes to; none leaves it unanswered.
async fn answer(incoming: Incoming, answering: impl Future<Output = Option<Vec<u8>>>) {
    if let Some(bytes) = answering.await {
        incoming.answer(bytes);
    }
}

/// As [`answer`], for an answer that may be long in coming: once the member no longer waits for
/// it, it is let go of.
async fn answer_while_awaited(
    mut incoming: Incoming,
    answering: impl Future<Output = Option<Vec<u8>>>,
) {
    let answered = tokio::select! {
        answered = answering => answered,
        () = incoming.given_up() => None,
    };
    if let Some(bytes) = answered {
        incoming.answer(bytes);
    }
}

/// The answer to a put of the `bytes` of content of `kind` another member brought for
/// `command`: that they are stored; none when they are not.
async fn stored(
    contents: &Contents,
    command: CommandId,
    kind: ContentKind,
    bytes: &[u8],
) -> Option<Vec<u8>> {
    match contents.receive(command, kind, bytes).await {
        Ok(_) => Some(vec![wire::STORED]),
        Err(error) => {
            tracing::error!(%error, %command, "content another member brought was not stored");
            None
        }
    }
}

/// The answer to a get of `content` starting at `from`: its bytes when this node holds it, that it
/// holds none, or why it could not read them.
async fn held(contents: &Contents, content: Content, from: u64) -> Vec<u8> {
    let read = contents.read(content).await;
    let answer = match &read {
        Ok(Some(bytes)) => GetAnswer::Held(bytes.as_slice()),
        Ok(None) => GetAnswer::NotHeld,
        Err(error) => {
            tracing::error!(%error, hash = %content.hash, "content another member asked for was not read");
            GetAnswer::Unreadable(error.to_string())
        }
    };
    wire::encode_get_answer(&answer, from)
}
