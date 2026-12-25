//! The owner's commands on what Sessions execute: stopping the current Run, and halting or archiving
//! a Session with its children.
//!
//! A halt is given to its Session with the update that brings it. The two others are not inputs:
//! their update is accepted first, so an update that arrives again never repeats one.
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
        self.commit_update(state, key).await?;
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
        let root = self.kernel.session(session).await?.reference();
        let name = root.name.clone();
        let halt = self.event(session, source, EventBody::Halt(Halt { root, by: None }));
        if let Err(refusal) = self.give(state, key, halt.clone()).await? {
            return Ok(Some(refusal));
        }
        let receipt = match self.kernel.halted(&halt).await? {
            Place::Here(halted) => {
                format!("Halted {name} and its children.{}", halts_pending(&halted))
            }
            Place::Elsewhere(Elsewhere { holder, .. }) => {
                self.node_overview
                    .halted_elsewhere(session, &holder)
                    .await?
            }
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
        self.commit_update(state, key).await?;
        Ok(Some(match answered(self.kernel.archive(&name).await)? {
            Ok(Place::Here(halted)) => {
                format!(
                    "Archived {name} and its children.{}",
                    halts_pending(&halted)
                )
            }
            Ok(Place::Elsewhere(Elsewhere { holder, .. })) if holder.removed => {
                format!("Archived {name}. It was on {holder}.")
            }
            Ok(Place::Elsewhere(Elsewhere { holder, .. })) => format!(
                "Archived {name}. It is on {holder}, which stops it once it learns of the archive."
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
