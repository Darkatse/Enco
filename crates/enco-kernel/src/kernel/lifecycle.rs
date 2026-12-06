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
}

/// A halted subtree, as far as its actors could take the halt.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Halted {
    /// The Sessions halted, the top of the subtree first; empty when it was already archived.
    pub sessions: Vec<SessionRef>,
    /// Halted Sessions whose actor had stopped after a failure; each takes its halt once it runs
    /// again.
    pub stopped: Vec<SessionRef>,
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
    pub async fn find_session(&self, selector: &str) -> Result<SessionRecord, KernelError> {
        if let Ok(id) = selector.parse::<SessionId>() {
            return Ok(self
                .deps
                .store
                .session(id)
                .await?
                .ok_or_else(|| SessionLookupError::Unknown(selector.into()))?);
        }
        if let Some(session) = self.deps.store.session_by_name(selector).await? {
            return Ok(session);
        }
        let archived: Vec<_> = self
            .deps
            .store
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
    /// A root that exists is read from this node's rows: opening it records nothing, and needs no
    /// control plane.
    async fn root(&self, name: SessionName) -> Result<SessionRecord, KernelError> {
        loop {
            if let Some(root) = self.deps.store.session_by_name(name.as_str()).await? {
                return Ok(root);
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
            if let GivenRoot::Unarchived(root) = given {
                return Ok(root);
            }
            // That root was archived before it was read, which freed the name. Every further
            // turn takes one more archive landing in between.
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

    /// Halt an unarchived subtree and wait until no halt waits in its running Sessions' Inboxes.
    pub async fn halt(
        &self,
        session: SessionId,
        source: EventSource,
    ) -> Result<Halted, KernelError> {
        self.deps.subtrees.stop(session, source, None, false).await
    }

    /// Stop accepting input for a subtree, halt it, and wait until its actors have stopped.
    ///
    /// A child's halt comes from `source`. A root is archived by the control plane, which is then
    /// the source of its halt.
    pub async fn archive(
        &self,
        session: SessionId,
        source: EventSource,
    ) -> Result<Halted, KernelError> {
        self.deps.subtrees.stop(session, source, None, true).await
    }
}
