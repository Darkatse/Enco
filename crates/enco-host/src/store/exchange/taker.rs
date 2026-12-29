//! What the members ask that the exchange does not answer itself: each question goes to whoever
//! takes its kind on this node.
//!
//! The exchange is the same on every member. What only some of them can answer is asked for by the
//! layers above it, which take the questions once they are ready and until they stop. A question
//! that no one takes is turned away at once.
use crate::{answers::Answers, following::Following, link::Incoming};
use serde::Serialize;
use std::{
    future::Future,
    sync::{Mutex, PoisonError},
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Whoever takes the members' questions of one kind on this node, if anyone does now.
pub(in crate::store) struct Taker<Q>(Mutex<Option<mpsc::UnboundedSender<(Q, Incoming)>>>);

impl<Q> Default for Taker<Q> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<Q> Taker<Q> {
    /// The questions that arrive from now on; whoever took them before gets no more.
    pub(in crate::store) fn questions(&self) -> Questions<Q> {
        let (taker, questions) = mpsc::unbounded_channel();
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(taker);
        Questions(questions)
    }

    /// Hand `question`, which `incoming` asks, to whoever takes it, or turn it away.
    pub(in crate::store) fn hand(&self, question: Q, incoming: Incoming) {
        let taker = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let untaken = match taker.as_ref() {
            // The question comes back when the taker is gone.
            Some(taker) => taker
                .send((question, incoming))
                .err()
                .map(|unsent| unsent.0),
            None => Some((question, incoming)),
        };
        if let Some((_, incoming)) = untaken {
            turn_away(incoming);
        }
    }
}

/// The members' questions of one kind, in the order they arrive, for whoever answers them.
pub(crate) struct Questions<Q>(mpsc::UnboundedReceiver<(Q, Incoming)>);

impl<Q: Send + 'static> Questions<Q> {
    /// Have `answer` answer each question, side by side, until shutdown.
    ///
    /// The token it is given is cancelled at the shutdown, which waits for the answers still being
    /// given. A question that was not taken by then is turned away.
    pub(crate) fn answer_each<F>(
        mut self,
        answer: impl Fn(Q, Incoming, CancellationToken) -> F + Send + 'static,
    ) -> Following
    where
        F: Future<Output = ()> + Send + 'static,
    {
        Following::start(|stop| async move {
            let mut answers = Answers::default();
            loop {
                tokio::select! {
                    biased;
                    () = stop.cancelled() => break,
                    Some(()) = answers.ended() => {}
                    asked = self.0.recv() => match asked {
                        Some((question, incoming)) => {
                            answers.spawn(answer(question, incoming, stop.child_token()));
                        }
                        None => break,
                    },
                }
            }
            self.close().await;
            answers.finish().await;
        })
    }

    /// The next question, with whoever asks it; none once another takes them from now on.
    pub(crate) async fn next(&mut self) -> Option<(Q, Incoming)> {
        self.0.recv().await
    }

    /// Take no more questions, and turn away those that arrived and were not taken.
    pub(in crate::store) async fn close(mut self) {
        self.0.close();
        while let Some((_, incoming)) = self.0.recv().await {
            turn_away(incoming);
        }
    }
}

/// `answer` to a question, as the bytes the link carries.
#[expect(
    clippy::expect_used,
    reason = "an answer holds JSON values, strings, numbers and sequences with string keys, which JSON always represents"
)]
pub(crate) fn encoded(answer: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(answer).expect("an answer serializes")
}

/// The answer that says that no one took the question; every other answer has at least a byte.
const TURNED_AWAY: Vec<u8> = Vec::new();

/// Tell whoever asked that no one here takes the question, so nothing was done about it.
fn turn_away(incoming: Incoming) {
    incoming.answer(TURNED_AWAY);
}

/// What `answer` says; none when it says that the question was turned away.
pub(super) fn taken(answer: Vec<u8>) -> Option<Vec<u8>> {
    (answer != TURNED_AWAY).then_some(answer)
}
