//! What the owner's names lead to, and the start and end of a Session: the kernel's entries that
//! find one, open one, cancel its Run, halt one and archive one.
use super::*;
use crate::session::{Doubt, NotBegun, Working};

/// A halted subtree, as far as its Sessions could take the halt.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Halted {
    /// The Sessions halted, the top of the subtree first.
    pub sessions: Vec<SessionRef>,
    /// Those of `sessions` that have not taken the halt, which stays in their Inboxes.
    pub halt_pending: Vec<SessionRef>,
    /// How this node is out of contact, for which those wait: they take the halt once contact is
    /// back.
    ///
    /// None when their actors ended, after a failure or as the host shut down: they take it when
    /// the host next starts.
    pub lost_contact: Option<LostContact>,
}

/// What came of cancelling the Run of a Session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cancellation {
    /// The Run going now is told to end.
    Requested,
    /// No Run is going.
    NoRun,
    /// The other node that holds the Session gave no answer, so its Run may go on.
    Unanswered {
        /// That node.
        holder: Holder,
    },
}

/// A channel conversation that needs a root of its own.
#[derive(Debug, Clone)]
pub struct ConversationRoot {
    /// The channel account the conversation is with.
    pub account: ChannelAccount,
    /// The conversation's ID in the protocol.
    pub conversation: String,
    /// The Session the conversation went to before, if it had one.
    pub replaces: Option<SessionId>,
    /// The name the root gets, or a number after it when another root holds it.
    pub name: SessionName,
    /// The profile the root starts with.
    pub profile: ProfileName,
}

/// A request for a root. What a taken name means and what identifies the request both follow from
/// which of the two it is.
enum RootRequest {
    /// Whichever root holds the name. Nothing that lasts caused it, so each request is a new one.
    Named(SessionName),
    /// The conversation's own, which no other conversation is given.
    ///
    /// The conversation and the Session it takes over from identify the request, so sent again it
    /// is given the same root.
    Conversation(ConversationRoot),
}

impl RootRequest {
    /// The command that asks for it: its identity, the root's name and profile, and what happens
    /// when another root holds the name.
    fn command(&self) -> (CommandId, SessionName, ProfileName, IfTaken) {
        match self {
            Self::Named(name) => (
                CommandId::new(),
                name.clone(),
                ProfileName::default(),
                IfTaken::Reuse,
            ),
            Self::Conversation(root) => (
                CommandId::conversation_root(&root.account, &root.conversation, root.replaces),
                root.name.clone(),
                root.profile.clone(),
                IfTaken::Suffix,
            ),
        }
    }

    /// Ask for another root, now that `given`, which this request was given, is archived.
    fn renew(&mut self, given: SessionId) {
        if let Self::Conversation(root) = self {
            root.replaces = Some(given);
        }
    }
}

impl Kernel {
    /// Read a recorded Session by its permanent identity, whether active or archived.
    pub async fn session(&self, id: SessionId) -> Result<SessionRecord, KernelError> {
        self.deps
            .store
            .session(id)
            .await?
            .ok_or(KernelError::UnknownSession(id))
    }

    /// Fail unless `session` is a root, which alone is `asked` such a thing.
    pub(super) async fn ensure_root(
        &self,
        session: &SessionRecord,
        asked: RootOnly,
    ) -> Result<(), KernelError> {
        if session.parent.is_none() {
            return Ok(());
        }
        Err(SessionLookupError::NotARoot {
            child: session.name.clone(),
            root: self.session(session.root).await?.name,
            asked,
        }
        .into())
    }

    /// Find the Session that has the ID `selector`, archived ones included, or that is unarchived
    /// and has the name `selector`, whichever node holds it.
    pub async fn find_session(&self, selector: &str) -> Result<SessionRecord, KernelError> {
        self.find(&select(selector)?).await
    }

    async fn find(&self, selector: &SessionSelector) -> Result<SessionRecord, KernelError> {
        Ok(self.deps.store.look_up(selector).await??)
    }

    /// Begin to archive `child` in its tree, once the tree is not paused.
    ///
    /// Fails with `Archived` when it is archived by then, with `ChildHeldElsewhere` when another
    /// node holds the tree by then, and with `SessionStopped` when it is not known whether one does.
    async fn begin_archiving_child(&self, child: SessionId) -> Result<Working, KernelError> {
        loop {
            let session = self.find_unarchived(&child.into()).await?;
            if let Some(Elsewhere { holder, .. }) = self.deps.store.elsewhere(child).await? {
                let child = session.name;
                return Err(SessionLookupError::ChildHeldElsewhere { child, holder }.into());
            }
            let tree = self.deps.tree(&session).await?;
            match tree.begin().await {
                Ok(working) => return Ok(working),
                Err(NotBegun::InDoubt(Doubt(reason))) => {
                    return Err(KernelError::SessionStopped(child, reason));
                }
                Err(NotBegun::HoldEnded) if self.deps.shutdown.is_cancelled() => {
                    return Err(KernelError::ShuttingDown);
                }
                // The tree is elsewhere, or here in a later hold.
                Err(NotBegun::HoldEnded) => {}
            }
        }
    }

    /// As [`Self::find`], but an archived Session, which an ID finds too, is the lookup error.
    pub(super) async fn find_unarchived(
        &self,
        selector: &SessionSelector,
    ) -> Result<SessionRecord, KernelError> {
        let session = self.find(selector).await?;
        if session.archived_at.is_some() {
            return Err(SessionArchived::here(session.reference()).into());
        }
        Ok(session)
    }

    /// Find the unarchived Session that `selector` names, whichever node holds it, and create it on
    /// this node when it is a root's name that no root holds.
    ///
    /// One that exists is only read: the control plane is needed to create a root, not to open it.
    pub async fn open_session(&self, selector: &str) -> Result<SessionRecord, KernelError> {
        let selector = select(selector)?;
        let found = self.find_unarchived(&selector).await;
        let SessionSelector::Name(name) = selector else {
            return found;
        };
        match found {
            // No unarchived Session has the name.
            Err(KernelError::Lookup(
                SessionLookupError::Unknown(_) | SessionLookupError::Archived(_),
            )) if name.is_root() => self.create_root(RootRequest::Named(name)).await,
            Err(KernelError::Lookup(SessionLookupError::Unknown(_))) => {
                Err(SessionLookupError::ChildNotFound(name).into())
            }
            found => found,
        }
    }

    /// The unarchived root that a channel conversation has already, which
    /// [`Self::conversation_root`] would give it; none when that would create one.
    ///
    /// `replaces` is the Session the conversation went to before, if it had one.
    pub async fn find_conversation_root(
        &self,
        account: &ChannelAccount,
        conversation: &str,
        mut replaces: Option<SessionId>,
    ) -> Result<Option<SessionRecord>, KernelError> {
        loop {
            let request = CommandId::conversation_root(account, conversation, replaces);
            let Some(given) = self.deps.store.given_root(request).await? else {
                return Ok(None);
            };
            match self.find_unarchived(&given.into()).await {
                Err(KernelError::Lookup(SessionLookupError::Archived(_))) => {
                    replaces = Some(given);
                }
                found => return found.map(Some),
            }
        }
    }

    /// The root of a channel conversation, created when the conversation has none.
    ///
    /// The request is identified by the conversation and the Session it takes over from. Sent
    /// again, it is given the same root, so a connection that stopped after the root was created
    /// and before it recorded it finds the root again. The roots given from one starting point
    /// thus form a chain, which a later request walks to its unarchived end, or past its archived
    /// end to a new root.
    ///
    /// A conversation the protocol forgot starts again from no Session and finds the end of that
    /// chain; a root it got after the owner moved it to another Session is not on it.
    ///
    /// Fails with `UnknownProfile` when the registered configuration has no such profile now. A
    /// registration that removes the profile while the root is being created fails the root's next
    /// Round instead.
    pub async fn conversation_root(
        &self,
        conversation: ConversationRoot,
    ) -> Result<SessionRecord, KernelError> {
        self.create_root(RootRequest::Conversation(conversation))
            .await
    }

    /// Have the control plane give `request` a root that is not archived; one it creates runs on
    /// this node.
    async fn create_root(&self, mut request: RootRequest) -> Result<SessionRecord, KernelError> {
        loop {
            let (command, name, profile, if_taken) = request.command();
            let view = self.deps.registry.view();
            if !view.config.kernel.profiles.contains_key(&profile) {
                return Err(KernelError::UnknownProfile(profile));
            }
            let root = NewRoot {
                id: SessionId::new(),
                name,
                profile,
                created_at: self.deps.clock.now(),
            };
            let given = self.deps.store.create_root(command, root, if_taken).await?;
            match self.find_unarchived(&given.into()).await {
                // Archived since that request was decided. The next one is given a root created
                // later, so every further turn takes one more archive.
                Err(KernelError::Lookup(SessionLookupError::Archived(_))) => {
                    request.renew(given);
                }
                found => return found,
            }
        }
    }

    /// Cancel the Run that an unarchived Session is executing now, wherever it is held; the Run
    /// ends once its work has settled.
    ///
    /// Only the node that holds the Session knows of the Run, so this node asks it when that is
    /// another. Fails with `Archived` when the Session is archived, and with `SessionStopped` when a
    /// failure stopped it.
    pub async fn cancel(&self, session: SessionId) -> Result<Cancellation, KernelError> {
        let node = self.find_unarchived(&session.into()).await?.binding.node;
        let signalled = match self.deps.store.elsewhere(session).await? {
            None => self.cancel_here(session)?,
            Some(Elsewhere { holder, .. }) => {
                match self.deps.remote_nodes.cancel(node, session).await {
                    Some(Ok(signalled)) => signalled,
                    Some(Err(reason)) => return Err(KernelError::SessionStopped(session, reason)),
                    None => return Ok(Cancellation::Unanswered { holder }),
                }
            }
        };
        Ok(if signalled {
            Cancellation::Requested
        } else {
            Cancellation::NoRun
        })
    }

    /// Signal the Run of a Session this node holds; returns whether there was one.
    pub(super) fn cancel_here(&self, session: SessionId) -> Result<bool, KernelError> {
        let Some(actor) = self.deps.trees.actor(session) else {
            return Ok(false);
        };
        actor.ensure_serving()?;
        Ok(actor.cancel_run())
    }

    /// Halt an unarchived subtree for the owner, wherever it is held, and wait as
    /// [`Kernel::halted`] does.
    ///
    /// Fails with `Archived` when `session` is archived.
    pub async fn halt(&self, session: SessionId) -> Result<Place<Halted>, KernelError> {
        let root = self.find_unarchived(&session.into()).await?.reference();
        let halt = EventBody::Halt(Halt { root, by: None });
        let halt = self.apply(session, halt).await?;
        self.halted(&halt).await
    }

    /// What came of `halt`, which the Session at the top of a subtree was given on this node.
    ///
    /// Of a tree this node holds, this waits until each Session of the subtree has taken the halt
    /// or its actor has ended, but no longer than this node may write to the tree. Of one another
    /// node holds, it returns at once: the halt goes to that node as any input does, and stops the
    /// subtree there.
    pub async fn halted(&self, halt: &Event) -> Result<Place<Halted>, KernelError> {
        let here = async {
            let mut contact = self.deps.store.contact();
            let trees_wait = contact.wait_for(|contact| contact.trees_wait().is_some());
            // Nothing is recorded here then, and no one knows for how long.
            let lost = tokio::select! {
                biased;
                halted = subtree::halted(&self.deps, halt.session, halt.id) => return halted,
                Ok(contact) = trees_wait => contact.trees_wait(),
            };
            subtree::halted_so_far(&self.deps, halt.session, halt.id, lost).await
        };
        self.placed(halt.session, here).await
    }

    /// Archive the Session `selector` names with its subtree: a root wherever it is held, and a
    /// child this node holds.
    ///
    /// Of a tree this node holds, this waits until the actors of the subtree have ended. Of a root
    /// another node holds, it returns once the archive is recorded: that node halts the tree as it
    /// applies the archive. A child whose root is leaving for another node is archived once it is
    /// known where the tree is.
    ///
    /// Fails with `Archived` when the Session is archived already, and with `ChildHeldElsewhere`
    /// when it is a child that another node holds.
    pub async fn archive(&self, selector: &str) -> Result<Place<Halted>, KernelError> {
        let session = self.find_unarchived(&select(selector)?).await?;
        let working = match session.parent {
            Some(_) => Some(self.begin_archiving_child(session.id).await?),
            None => None,
        };
        let at = self.deps.clock.now();
        self.deps.store.archive(session.id, None, at).await??;
        drop(working);
        self.placed(session.id, subtree::archived(&self.deps, session.id))
            .await
    }

    /// What `here` comes to for `session`, or where the Session is when another node holds it by
    /// then.
    ///
    /// Of a tree that another node holds there is nothing to wait for here, so `here` ends at once.
    async fn placed<T>(
        &self,
        session: SessionId,
        here: impl Future<Output = Result<T, KernelError>>,
    ) -> Result<Place<T>, KernelError> {
        let here = here.await?;
        Ok(match self.deps.store.elsewhere(session).await? {
            Some(elsewhere) => Place::Elsewhere(elsewhere),
            None => Place::Here(here),
        })
    }
}

/// Read what the owner wrote to name a Session.
pub(super) fn select(selector: &str) -> Result<SessionSelector, SessionLookupError> {
    Ok(selector.parse::<SessionSelector>()?)
}
