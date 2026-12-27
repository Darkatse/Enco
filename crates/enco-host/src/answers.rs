//! Answers to other nodes, given side by side.
use std::{any::Any, future::Future};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// Answers being given, each in a task of its own that ends by itself, and the first panic among
/// them.
#[derive(Default)]
pub(crate) struct Answers {
    running: JoinSet<()>,
    panicked: Option<Box<dyn Any + Send>>,
}

impl Answers {
    /// Give `answer` in a task of its own.
    pub(crate) fn spawn(&mut self, answer: impl Future<Output = ()> + Send + 'static) {
        self.running.spawn(answer);
    }

    /// Give `answer` in a task of its own, which gives it up at `stop`.
    pub(crate) fn spawn_until(
        &mut self,
        stop: &CancellationToken,
        answer: impl Future<Output = ()> + Send + 'static,
    ) {
        let stop = stop.clone();
        self.spawn(async move {
            stop.run_until_cancelled(answer).await;
        });
    }

    /// Wait until one of the answers has ended; none when none is being given.
    ///
    /// An answer that panics leaves the others being given.
    pub(crate) async fn ended(&mut self) -> Option<()> {
        let ended = self.running.join_next().await?;
        let panic = ended.err().and_then(|error| error.try_into_panic().ok());
        self.panicked = self.panicked.take().or(panic);
        Some(())
    }

    /// Wait until every answer has ended; a panic among them is raised again then, so that whoever
    /// stops the answering hears of it.
    pub(crate) async fn finish(mut self) {
        while self.ended().await.is_some() {}
        if let Some(panic) = self.panicked {
            std::panic::resume_unwind(panic);
        }
    }
}
