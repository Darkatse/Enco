//! A task that keeps something of the host in step with a source it watches, until shutdown.
use tokio::task::{JoinError, JoinHandle};
use tokio_util::sync::CancellationToken;

/// Keeps a follower in step with what it follows until shutdown.
pub struct Following {
    stop: CancellationToken,
    task: std::sync::Mutex<Option<JoinHandle<()>>>,
}

impl Following {
    /// Start the task `follow` gives; the task ends by itself once the token it is given is
    /// cancelled.
    pub(crate) fn start<F>(follow: impl FnOnce(CancellationToken) -> F) -> Self
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let stop = CancellationToken::new();
        let task = tokio::spawn(follow(stop.clone()));
        Self {
            stop,
            task: std::sync::Mutex::new(Some(task)),
        }
    }

    /// Stop following, after the step in progress finishes.
    pub async fn shutdown(&self) -> Result<(), JoinError> {
        self.stop.cancel();
        let task = self
            .task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        match task {
            Some(task) => task.await,
            None => Ok(()),
        }
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
