//! Owner commands accept protocol progress before changing a Session's execution lifecycle.
use super::{input::answered, *};

/// Group chats address only their own Session, as with `/session`.
const GROUP_LIFECYCLE: &str = "In a group chat, /halt stops only this group's Session; halt other Sessions by name, or archive Sessions, in a conversation private to you.";

impl Connection {
    pub(super) async fn cancel_session(
        &mut self,
        mut state: State,
        key: String,
        (target, kind): (&str, &transport::ConversationKind),
    ) -> Result<Option<String>, ChannelError> {
        let (session, notice) = match self.addressed(&mut state, target, kind).await? {
            Ok(addressed) => addressed,
            Err(receipt) => return self.receipt(state, key, receipt).await,
        };
        self.commit_update(state, key, None).await?;
        let receipt = match self.kernel.cancel(session) {
            Ok(true) => "Cancellation requested.".into(),
            Ok(false) => "No active Run.".into(),
            Err(error) => format!("Cancel failed: {error}"),
        };
        Ok(Some(conversation::with_notice(notice, &receipt)))
    }

    pub(super) async fn stop_session(
        &mut self,
        mut state: State,
        key: String,
        source: EventSource,
        (target, kind): (&str, &transport::ConversationKind),
        name: Option<String>,
        archive: bool,
    ) -> Result<Option<String>, ChannelError> {
        if !kind.private() && (archive || name.is_some()) {
            return self.receipt(state, key, GROUP_LIFECYCLE.into()).await;
        }
        if archive && name.is_none() {
            let listing = self.sessions(target).await?;
            return self.receipt(state, key, listing).await;
        }
        let (session, notice) = match name.as_deref() {
            Some(name) => match self.kernel.address(name).await {
                Ok(Addressed::Here(session)) if session.archived_at.is_none() => (session, None),
                Ok(Addressed::Here(session)) => {
                    let receipt = format!("Session {} is archived.", session.name);
                    return self.receipt(state, key, receipt).await;
                }
                // The root directory is all this node has of it, so archiving is all it can do.
                Ok(Addressed::Elsewhere(root)) if archive => {
                    return self.archive_elsewhere(state, key, root).await;
                }
                Ok(Addressed::Elsewhere(root)) => {
                    let receipt = SessionLookupError::HeldElsewhere(root).to_string();
                    return self.receipt(state, key, receipt).await;
                }
                Err(KernelError::Lookup(error)) => {
                    return self.receipt(state, key, error.to_string()).await;
                }
                Err(error) => return Err(error.into()),
            },
            None => match self.addressed(&mut state, target, kind).await? {
                Ok((session, notice)) => (self.kernel.session(session).await?, notice),
                Err(receipt) => return self.receipt(state, key, receipt).await,
            },
        };
        self.commit_update(state, key, None).await?;
        let stopped = if archive {
            self.kernel.archive(session.id, source).await
        } else {
            self.kernel.halt(session.id, source).await
        };
        let halted = match answered(stopped)? {
            Ok(halted) => halted,
            Err(receipt) => return Ok(Some(receipt)),
        };
        let verb = if archive { "Archived" } else { "Halted" };
        let mut receipt = format!("{verb} {} and its children.", session.name);
        for stopped in &halted.stopped {
            receipt.push_str(&format!(
                " {} had already stopped after a failure and takes the halt once it runs again; enco status shows why.",
                stopped.name
            ));
        }
        Ok(Some(conversation::with_notice(notice, &receipt)))
    }

    /// Archive a root another member holds: the control plane records the archive, and the
    /// member that holds the root stops it once it applies the record.
    async fn archive_elsewhere(
        &mut self,
        state: State,
        key: String,
        root: RootElsewhere,
    ) -> Result<Option<String>, ChannelError> {
        self.commit_update(state, key, None).await?;
        let receipt = match answered(self.kernel.archive_elsewhere(&root).await)? {
            Ok(()) => format!(
                "Archived {}. {} holds it, and stops it once it has applied the archive.",
                root.name, root.holder
            ),
            Err(receipt) => receipt,
        };
        Ok(Some(receipt))
    }
}
