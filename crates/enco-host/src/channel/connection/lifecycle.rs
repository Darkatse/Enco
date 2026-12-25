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
        let receipt = match self.kernel.cancel(session).await {
            Ok(true) => "Cancellation requested.".into(),
            Ok(false) => "No active Run.".into(),
            Err(error) => format!("Cancel failed: {error}"),
        };
        Ok(Some(conversation::with_notice(notice, &receipt)))
    }

    /// Halt the Session `name` names, or this conversation's own without one.
    pub(super) async fn halt_session(
        &mut self,
        mut state: State,
        key: String,
        source: EventSource,
        (target, kind): (&str, &transport::ConversationKind),
        name: Option<String>,
    ) -> Result<Option<String>, ChannelError> {
        if name.is_some() && !kind.private() {
            return self.receipt(state, key, GROUP_LIFECYCLE.into()).await;
        }
        let addressed = match name {
            Some(name) => {
                answered(self.kernel.find_session(&name).await)?.map(|session| (session.id, None))
            }
            None => self.addressed(&mut state, target, kind).await?,
        };
        let (session, notice) = match addressed {
            Ok(addressed) => addressed,
            Err(receipt) => return self.receipt(state, key, receipt).await,
        };
        self.commit_update(state, key, None).await?;
        let receipt = match answered(self.kernel.halt(session, source).await)? {
            Ok(halted) => {
                let name = self.kernel.session(session).await?.name;
                format!("Halted {name} and its children.{}", halts_pending(&halted))
            }
            Err(receipt) => receipt,
        };
        Ok(Some(conversation::with_notice(notice, &receipt)))
    }

    /// Archive the Session `name` names, or list the Sessions to choose from without one.
    pub(super) async fn archive_session(
        &mut self,
        state: State,
        key: String,
        (target, kind): (&str, &transport::ConversationKind),
        name: Option<String>,
    ) -> Result<Option<String>, ChannelError> {
        if !kind.private() {
            return self.receipt(state, key, GROUP_LIFECYCLE.into()).await;
        }
        let Some(name) = name else {
            let listing = self.sessions(target).await?;
            return self.receipt(state, key, listing).await;
        };
        self.commit_update(state, key, None).await?;
        Ok(Some(match answered(self.kernel.archive(&name).await)? {
            Ok(ArchiveOutcome::Here(halted)) => {
                format!(
                    "Archived {name} and its children.{}",
                    halts_pending(&halted)
                )
            }
            Ok(ArchiveOutcome::Elsewhere { session, holder }) if holder.removed => {
                format!("Archived {}. It was on {holder}.", session.name)
            }
            Ok(ArchiveOutcome::Elsewhere { session, holder }) => format!(
                "Archived {}. It is on {holder}, which stops it once it learns of the archive.",
                session.name
            ),
            Err(receipt) => receipt,
        }))
    }
}

/// What the owner learns of the Sessions that did not take their halt; nothing when all did.
fn halts_pending(halted: &Halted) -> String {
    halted
        .halt_pending
        .iter()
        .map(|session| {
            format!(
                " {} is no longer running and records the halt when Enco next starts.",
                session.name
            )
        })
        .collect()
}
