//! Hearing which Sessions the store changed.
use enco_core::SessionId;
use tokio::sync::broadcast;

/// Which Session changed, as far as the listener can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionChange {
    /// This one changed.
    One(SessionId),
    /// Any may have, as when the listener fell so far behind that it missed some changes.
    Any,
}

/// The Sessions the store changes in one way, each told once the transaction that changed it has
/// committed.
///
/// It says only where to look: whoever hears of a Session reads from the store what changed.
/// Whoever listens first and then reads the store misses nothing.
pub struct SessionChanges(broadcast::Receiver<SessionId>);

impl SessionChanges {
    /// What `sender` sends from now on.
    pub fn of(sender: &broadcast::Sender<SessionId>) -> Self {
        Self(sender.subscribe())
    }

    /// The next change.
    pub async fn next(&mut self) -> SessionChange {
        match self.0.recv().await {
            Ok(session) => SessionChange::One(session),
            Err(broadcast::error::RecvError::Lagged(_)) => SessionChange::Any,
            // Nothing changes any more once the store is gone.
            Err(broadcast::error::RecvError::Closed) => std::future::pending().await,
        }
    }

    /// The next change that may be in one of the Sessions `followed` accepts.
    pub async fn next_among(&mut self, followed: impl Fn(SessionId) -> bool) -> SessionChange {
        loop {
            match self.next().await {
                SessionChange::One(session) if !followed(session) => {}
                changed => return changed,
            }
        }
    }

    /// Wait until `session` may have changed.
    pub async fn wait_for(&mut self, session: SessionId) {
        self.next_among(|changed| changed == session).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn changes_missed_are_told_as_any_session_and_later_ones_by_name() {
        let sender = broadcast::Sender::new(1);
        let mut changes = SessionChanges::of(&sender);
        let [first, second] = [SessionId::new(), SessionId::new()];
        sender.send(first).unwrap();
        sender.send(second).unwrap();
        assert_eq!(changes.next().await, SessionChange::Any);
        assert_eq!(changes.next().await, SessionChange::One(second));
        sender.send(first).unwrap();
        sender.send(second).unwrap();
        // It may have been `first`, so whoever waits for it looks.
        changes.wait_for(first).await;
    }
}
