//! What the owner's names lead to, and the start and end of a Session: the kernel's entries that
//! find one, open one, halt one and archive one.
use super::*;

/// A halted subtree, as far as its actors could take the halt.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Halted {
    /// The Sessions halted, the top of the subtree first.
    pub sessions: Vec<SessionRef>,
    /// Those of `sessions` whose actor ended before taking the halt, after a failure or as the
    /// host shut down.
    ///
    /// The halt stays in the Session's Inbox, and is taken when the host next starts.
    pub halt_pending: Vec<SessionRef>,
}

/// What the archive of a Session came to; it serializes as what it contains.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(untagged)]
pub enum ArchiveOutcome {
    /// This node held the Session, and halted its subtree.
    Here(Halted),
    /// Another node holds the root, and halts its tree once it applies the archive, which may be
    /// later.
    ///
    /// A holder that was removed from the Space applies none, and stops as it learns of its
    /// removal.
    Elsewhere {
        /// The root.
        session: SessionRef,
        /// The node that holds it.
        holder: Holder,
    },
}

/// A channel conversation that needs a root of its own.
#[derive(Debug, Clone)]
pub struct ConversationRoot {
    /// The key of the connection the conversation is on.
    pub connection: String,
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
                CommandId::conversation_root(&root.connection, &root.conversation, root.replaces),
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

    /// Find the Session that has the ID `selector`, archived ones included, or that is unarchived
    /// and has the name `selector`, whichever node holds it.
    pub async fn find_session(&self, selector: &str) -> Result<SessionRecord, KernelError> {
        self.find(&select(selector)?).await
    }

    async fn find(&self, selector: &SessionSelector) -> Result<SessionRecord, KernelError> {
        Ok(self.deps.store.look_up(selector).await??)
    }

    /// Fail unless this node holds the Session, for what is done only where a Session is held.
    ///
    /// An archived Session is answered as archived, wherever it is held.
    pub async fn ensure_held(&self, id: SessionId) -> Result<(), KernelError> {
        let Some(elsewhere) = self.deps.store.elsewhere(id).await? else {
            return Ok(());
        };
        let session = self.session(id).await?;
        Err(if session.archived_at.is_some() {
            SessionArchived::here(session.reference()).into()
        } else {
            SessionLookupError::HeldElsewhere {
                session: session.name,
                holder: elsewhere.holder,
            }
            .into()
        })
    }

    /// As [`Self::find`], but an archived Session, which an ID finds too, is the lookup error.
    async fn find_unarchived(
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

    /// Halt an unarchived subtree, and wait until each of its Sessions has taken the halt or its
    /// actor has ended.
    ///
    /// Fails with `Archived` when `session` is archived, and with `HeldElsewhere` when another node
    /// holds it.
    pub async fn halt(
        &self,
        session: SessionId,
        source: EventSource,
    ) -> Result<Halted, KernelError> {
        self.ensure_held(session).await?;
        subtree::halt(&self.deps, session, source, None).await
    }

    /// Archive the Session `selector` names with its subtree: a root wherever it is, and a child
    /// this node holds.
    ///
    /// Of a Session here, this waits until the actors of its subtree have ended. Of a root another
    /// node holds, it returns once the archive is recorded.
    ///
    /// Fails with `Archived` when the Session is archived already, and with `HeldElsewhere` when it
    /// is a child that another node holds.
    pub async fn archive(&self, selector: &str) -> Result<ArchiveOutcome, KernelError> {
        let session = self.find_unarchived(&select(selector)?).await?;
        let store = &self.deps.store;
        let elsewhere = store.elsewhere(session.id).await?;
        let Some(Elsewhere { holder, .. }) = elsewhere else {
            let halted = subtree::archive(&self.deps, session.id, None).await?;
            return Ok(ArchiveOutcome::Here(halted));
        };
        if session.parent.is_some() {
            let session = session.name;
            return Err(SessionLookupError::HeldElsewhere { session, holder }.into());
        }
        store
            .archive(session.id, None, self.deps.clock.now())
            .await??;
        Ok(ArchiveOutcome::Elsewhere {
            session: session.reference(),
            holder,
        })
    }
}

/// Read what the owner wrote to name a Session.
fn select(selector: &str) -> Result<SessionSelector, SessionLookupError> {
    Ok(selector.parse::<SessionSelector>()?)
}
