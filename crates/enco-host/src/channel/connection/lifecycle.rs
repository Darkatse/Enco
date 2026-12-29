//! The owner's commands to stop a Session's Run, to halt or archive a Session with its children, and
//! to take a root over from a node that is out of reach.
//!
//! A halt is given to its Session with the update that brings it. The others are not inputs: their
//! update is accepted first, so a node does none of them twice. The node that goes on with the
//! account may read the update again and not know that. A takeover has its identity from the update,
//! so it is decided once all the same; what is archived stays so, however often it is asked for; and
//! a cancel that is read again stops, at worst, a Run that started since.
use super::{
    input::{Asked, answered},
    *,
};
use enco_kernel::Cancellation;

/// Group chats address only their own Session, as with `/session`.
const GROUP_LIFECYCLE: &str = "In a group chat, /halt stops only this group's Session; halt other Sessions by name, or archive or take over Sessions, in a conversation private to you.";

impl Connection {
    pub(super) async fn cancel_session(
        &mut self,
        mut state: State,
        asked: Asked,
    ) -> Result<Option<String>, ChannelError> {
        let (session, notice) = match self.addressed(&mut state, &asked).await? {
            Ok(addressed) => addressed,
            Err(receipt) => return self.receipt(state, asked.key, receipt).await,
        };
        let owner = asked.owner_at();
        self.commit_update(state, asked.key).await?;
        let receipt = match self.kernel.cancel(session).await {
            Ok(Cancellation::Requested) => "Cancellation requested.".into(),
            Ok(Cancellation::NoRun) => "No active Run.".into(),
            Ok(Cancellation::Unanswered { holder }) => {
                let node = &self.node_overview;
                node.cancel_unanswered(session, &holder, owner).await?
            }
            Err(error) => format!("Cancel failed: {error}"),
        };
        Ok(Some(conversation::with_notice(notice, receipt)))
    }

    /// Halt the Session `name` names, or this conversation's own without one.
    pub(super) async fn halt_session(
        &mut self,
        mut state: State,
        asked: Asked,
        name: Option<String>,
    ) -> Result<Option<String>, ChannelError> {
        if name.is_some() && !asked.kind.private() {
            let refusal = GROUP_LIFECYCLE.into();
            return self.receipt(state, asked.key, refusal).await;
        }
        let addressed = match name {
            Some(name) => {
                answered(self.kernel.find_session(&name).await)?.map(|session| (session.id, None))
            }
            None => self.addressed(&mut state, &asked).await?,
        };
        let (session, notice) = match addressed {
            Ok(addressed) => addressed,
            Err(receipt) => return self.receipt(state, asked.key, receipt).await,
        };
        let root = self.kernel.session(session).await?.reference();
        let name = code(&root.name);
        let halt = EventBody::Halt(Halt { root, by: None });
        let halt = self.event(&asked, session, halt);
        let owner = asked.owner_at();
        if let Err(refusal) = self.give(state, asked.key, halt.clone()).await? {
            return Ok(Some(refusal));
        }
        let halted = self.kernel.halted(&halt).await?;
        let waits = self
            .node_overview
            .why_halt_waits(session, &halted, owner)
            .await?;
        let pending = match &halted {
            Place::Here(halted) => halts_pending(halted),
            Place::Elsewhere(_) => String::new(),
        };
        let receipt = waits.unwrap_or_else(|| format!("Halted {name} and its children.{pending}"));
        Ok(Some(conversation::with_notice(notice, receipt)))
    }

    /// Archive the Session `name` names, or list the Sessions to choose from without one.
    pub(super) async fn archive_session(
        &mut self,
        state: State,
        asked: Asked,
        name: Option<String>,
    ) -> Result<Option<String>, ChannelError> {
        if !asked.kind.private() {
            let refusal = GROUP_LIFECYCLE.into();
            return self.receipt(state, asked.key, refusal).await;
        }
        let Some(name) = name else {
            let listing = self.sessions(&state, &asked).await?;
            return self.receipt(state, asked.key, listing).await;
        };
        self.commit_update(state, asked.key).await?;
        let archived = answered(self.kernel.archive(&name).await)?;
        let name = code(&name);
        Ok(Some(match archived {
            Ok(Place::Here(halted)) => {
                format!(
                    "Archived {name} and its children.{}",
                    halts_pending(&halted)
                )
            }
            Ok(Place::Elsewhere(Elsewhere { holder, .. })) if holder.removed => {
                format!("Archived {name}. It was on {}.", code(&holder.name))
            }
            Ok(Place::Elsewhere(Elsewhere { holder, .. })) => format!(
                "Archived {name}. It is on {}, which stops it once it learns of the archive.",
                code(&holder.name)
            ),
            Err(receipt) => receipt,
        }))
    }

    /// Have this node take over the root `name` names, or list those there are to take over without
    /// one.
    pub(super) async fn take_over_session(
        &mut self,
        state: State,
        asked: Asked,
        name: Option<String>,
    ) -> Result<Option<String>, ChannelError> {
        let Some(owner) = asked.owner_at() else {
            let refusal = GROUP_LIFECYCLE.into();
            return self.receipt(state, asked.key, refusal).await;
        };
        let Some(name) = name else {
            let holders = self.kernel.takeover_candidates().await?;
            let listing = self.node_overview.takeover_candidates(&holders, owner);
            return self.receipt(state, asked.key, listing).await;
        };
        let command = CommandId::channel_update(&self.account, &asked.key);
        self.commit_update(state, asked.key).await?;
        let taken = answered(self.kernel.take_over(command, &name).await)?;
        Ok(Some(match taken {
            Ok((root, came_to)) => self.node_overview.takeover(&root.name, &came_to),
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
                code(&session.name)
            )
        })
        .collect()
}
