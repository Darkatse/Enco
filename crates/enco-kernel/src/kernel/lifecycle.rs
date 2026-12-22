use super::*;

/// Why a Session name or ID given by the owner did not resolve to a Session to act on.
#[derive(Debug, thiserror::Error)]
pub enum SessionLookupError {
    /// The name breaks the rule for name segments.
    #[error(transparent)]
    InvalidName(#[from] InvalidSessionName),
    /// No Session has this ID, and no unarchived Session has this name.
    #[error("unknown session {0}")]
    Unknown(String),
    /// Only archived Sessions answer to this name or ID; their history stays readable by ID.
    #[error(
        "session {name} is archived; address its history by ID: {}",
        .ids.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
    )]
    Archived {
        /// The name the caller gave, or the archived Session's name when it gave an ID.
        name: String,
        /// The archived Sessions that had that name.
        ids: Vec<SessionId>,
    },
    /// A child Session that does not exist yet; only its parent creates it.
    #[error("child Session {0} does not exist; only its parent can create it")]
    ChildNotFound(SessionName),
    /// Another node holds the root, so this node has neither the Session nor its children.
    #[error(
        "session {} is held by {}: {}, or open a root under another name here",
        .0.name,
        .0.holder,
        if .0.holder.removed { "archive it to free its name" } else { "use it on that node" }
    )]
    HeldElsewhere(RootElsewhere),
}

/// What a name or an ID addresses: a Session this node holds, or a root another node holds.
///
/// Only what the root directory records can be done to the second from here: archiving it.
pub enum Addressed {
    /// A Session this node holds, archived or not.
    Here(SessionRecord),
    /// An unarchived root another node holds.
    Elsewhere(RootElsewhere),
}

/// A halted subtree, as far as its actors could take the halt.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Halted {
    /// The Sessions halted, the top of the subtree first; empty when it was already archived.
    pub sessions: Vec<SessionRef>,
    /// Those of `sessions` whose actor ended before taking the halt, after a failure or as the
    /// host shut down.
    ///
    /// The halt stays in the Session's Inbox, and is taken when the host next starts.
    pub halt_pending: Vec<SessionRef>,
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

    /// Resolve an unarchived Session's name, or any recorded Session's ID, archived ones included.
    ///
    /// Every caller needs the Session itself, so a root another node holds is the lookup error
    /// that names its holder.
    pub async fn find_session(&self, selector: &str) -> Result<SessionRecord, KernelError> {
        match self.address(selector).await? {
            Addressed::Here(session) => Ok(session),
            Addressed::Elsewhere(root) => Err(SessionLookupError::HeldElsewhere(root).into()),
        }
    }

    /// Resolve an unarchived Session's name, or a recorded Session's ID, to the Session this node
    /// holds or to the root another node holds.
    ///
    /// This node's rows answer first, then the root directory. Only a root itself is addressed
    /// on another node: a name under such a root fails with `HeldElsewhere`, since its
    /// children are Sessions of the node that holds it. Whatever neither knows is unknown, or
    /// archived when only archived Sessions had the name.
    pub async fn address(&self, selector: &str) -> Result<Addressed, KernelError> {
        let store = &self.deps.store;
        if let Ok(id) = selector.parse::<SessionId>() {
            if let Some(session) = store.session(id).await? {
                return Ok(Addressed::Here(session));
            }
            let elsewhere = store.roots_elsewhere().await?;
            return match elsewhere.into_iter().find(|root| root.id == id) {
                Some(root) => Ok(Addressed::Elsewhere(root)),
                None => Err(SessionLookupError::Unknown(selector.into()).into()),
            };
        }
        if let Some(session) = store.session_by_name(selector).await? {
            return Ok(Addressed::Here(session));
        }
        if let Ok(name) = selector.parse::<SessionName>()
            && let Some(root) = self.held_elsewhere(&name).await?
        {
            return if name.is_root() {
                Ok(Addressed::Elsewhere(root))
            } else {
                Err(SessionLookupError::HeldElsewhere(root).into())
            };
        }
        let archived: Vec<_> = store
            .sessions()
            .await?
            .into_iter()
            .filter(|session| session.name.as_str() == selector)
            .map(|session| session.id)
            .collect();
        Err(if archived.is_empty() {
            SessionLookupError::Unknown(selector.into())
        } else {
            SessionLookupError::Archived {
                name: selector.into(),
                ids: archived,
            }
        }
        .into())
    }

    /// The root another node holds that `name` names or lies under.
    async fn held_elsewhere(
        &self,
        name: &SessionName,
    ) -> Result<Option<RootElsewhere>, KernelError> {
        let root = name.segments().next();
        let elsewhere = self.deps.store.roots_elsewhere().await?;
        Ok(elsewhere
            .into_iter()
            .find(|held| Some(held.name.as_str()) == root))
    }

    /// Open an unarchived Session, creating only root names.
    pub async fn open_session(&self, selector: &str) -> Result<SessionRecord, KernelError> {
        let session = if selector.parse::<SessionId>().is_ok() {
            // Only an identity finds an archived Session; a name finds the unarchived one.
            let session = self.find_session(selector).await?;
            if session.archived_at.is_some() {
                return Err(SessionLookupError::Archived {
                    name: session.name.into(),
                    ids: vec![session.id],
                }
                .into());
            }
            session
        } else {
            let name: SessionName = selector.parse().map_err(SessionLookupError::from)?;
            if name.is_root() {
                self.root(name).await?
            } else {
                match self.find_session(name.as_str()).await {
                    Err(KernelError::Lookup(SessionLookupError::Unknown(_))) => {
                        return Err(SessionLookupError::ChildNotFound(name).into());
                    }
                    found => found?,
                }
            }
        };
        self.ensure_actor(session.clone())?;
        Ok(session)
    }

    /// The unarchived root that holds `name`, which the control plane creates with the default
    /// profile when there is none.
    ///
    /// A root that exists is read from this node's rows, or from the root directory when
    /// another node holds it, which fails with `HeldElsewhere`: neither records anything nor
    /// needs the control plane to take a command.
    async fn root(&self, name: SessionName) -> Result<SessionRecord, KernelError> {
        loop {
            if let Some(root) = self.deps.store.session_by_name(name.as_str()).await? {
                return Ok(root);
            }
            if let Some(root) = self.held_elsewhere(&name).await? {
                return Err(SessionLookupError::HeldElsewhere(root).into());
            }
            let root = NewRoot {
                id: SessionId::new(),
                name: name.clone(),
                profile: ProfileName::default(),
                created_at: self.deps.clock.now(),
            };
            // Another request may list its root first; the root that holds the name is the one
            // to use.
            let given = self
                .deps
                .store
                .create_root(CommandId::new(), root, IfTaken::Reuse)
                .await?;
            match given {
                GivenRoot::Unarchived(root) => return Ok(root),
                // Another member listed its root under the name before this request was
                // decided, which this node had not applied when it read the directory.
                GivenRoot::Elsewhere(root) => {
                    return Err(SessionLookupError::HeldElsewhere(root).into());
                }
                // That root was archived before it was read, which freed the name. Every further
                // turn takes one more archive landing in between.
                GivenRoot::Archived(_) => {}
            }
        }
    }

    /// Create a root with `profile` under `name`, or under a numbered name when a root holds it,
    /// and start it.
    ///
    /// `command` identifies the request. Sent again, it creates nothing and reads the root
    /// created the first time, which is `Archived` when it was archived since.
    ///
    /// Every request, a repeated one too, first fails with `UnknownProfile` when the registered
    /// configuration has no such profile now. A registration that removes the profile while the
    /// root is being created fails the root's next Round instead.
    pub async fn create_root(
        &self,
        command: CommandId,
        name: SessionName,
        profile: ProfileName,
    ) -> Result<GivenRoot, KernelError> {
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
        let given = self
            .deps
            .store
            .create_root(command, root, IfTaken::Suffix)
            .await?;
        if let GivenRoot::Unarchived(root) = &given {
            self.ensure_actor(root.clone())?;
        }
        Ok(given)
    }

    /// Halt an unarchived subtree, and wait until each of its Sessions has taken the halt or its
    /// actor has ended.
    ///
    /// Nothing is halted or waited for when `session` is archived already.
    pub async fn halt(
        &self,
        session: SessionId,
        source: EventSource,
    ) -> Result<Halted, KernelError> {
        self.deps.subtrees.stop(session, source, None, false).await
    }

    /// Stop accepting input for a subtree, halt it, and wait until its actors have ended.
    ///
    /// A child's halt comes from `source`. A root is archived by the control plane, which is then
    /// the source of its halt. Nothing is halted or waited for when `session` is archived already.
    pub async fn archive(
        &self,
        session: SessionId,
        source: EventSource,
    ) -> Result<Halted, KernelError> {
        self.deps.subtrees.stop(session, source, None, true).await
    }

    /// Have the control plane archive a root another node holds.
    ///
    /// This returns once the archive is recorded; the holder halts the Sessions when it applies
    /// the record, which may be later, and nothing here waits for it. A holder that was removed
    /// from the Space applies no record, and stops as it learns of its removal.
    pub async fn archive_elsewhere(&self, root: &RootElsewhere) -> Result<(), KernelError> {
        self.deps
            .store
            .archive_root(CommandId::new(), root.id, self.deps.clock.now())
            .await?;
        Ok(())
    }
}
