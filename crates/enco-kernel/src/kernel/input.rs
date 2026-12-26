//! The owner's inputs and commands, which all enter a Session through its Inbox.
use super::*;
use crate::{
    open_run::OpenRun,
    reach::{earliest, read_back},
    transcript,
};

/// A request that a root go to another node, as it was accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoamRequested {
    /// The node the root was on.
    pub from: NodeRef,
    /// The node it is to go to, which may be the same.
    pub to: NodeRef,
}

impl Kernel {
    /// Accept the owner's message for a Session; a repeated event ID is accepted once.
    pub async fn submit(
        &self,
        session: SessionId,
        event_id: EventId,
        text: String,
        attachments: Vec<Attachment>,
    ) -> Result<Accepted, KernelError> {
        let accepted = self
            .accept(
                &[Event {
                    id: event_id,
                    session,
                    source: EventSource::Cli,
                    body: EventBody::UserMessage {
                        text,
                        attachments,
                        unviewable: vec![],
                        earlier: vec![],
                        quote: None,
                    },
                    received_at: self.deps.clock.now(),
                }],
                None,
            )
            .await?;
        Ok(accepted[0])
    }

    /// Take the conversation back to a recorded position, or its start when `to` is absent.
    ///
    /// Like `submit`, a repeated event ID is accepted once.
    pub async fn backtrack(
        &self,
        session: SessionId,
        event_id: EventId,
        to: Option<LogPos>,
    ) -> Result<Accepted, KernelError> {
        let accepted = self
            .accept(
                &[Event {
                    id: event_id,
                    session,
                    source: EventSource::Cli,
                    body: EventBody::Backtrack { to },
                    received_at: self.deps.clock.now(),
                }],
                None,
            )
            .await?;
        Ok(accepted[0])
    }

    /// Point the Session at `path`, on the node that holds it, from its next Round, without
    /// checking it.
    ///
    /// It is a command into its Inbox, consumed at the next Round boundary, at once while the
    /// Session is idle, and once it runs again if it has stopped.
    pub async fn set_working_dir(
        &self,
        session: SessionId,
        path: std::path::PathBuf,
    ) -> Result<WorkingDir, KernelError> {
        let holder = self.session(session).await?.binding.node;
        let working_dir = WorkingDir::new(holder, path)?;
        self.apply(
            session,
            EventBody::SetWorkingDir {
                working_dir: working_dir.clone(),
            },
        )
        .await?;
        Ok(working_dir)
    }

    /// Select a profile from the Session's next Round: a command into its Inbox, accepted only
    /// while the configuration defines the profile.
    pub async fn set_profile(
        &self,
        session: SessionId,
        profile: &ProfileName,
    ) -> Result<(), KernelError> {
        self.apply(
            session,
            EventBody::SetProfile {
                profile: profile.clone(),
            },
        )
        .await?;
        Ok(())
    }

    /// Ask the root `session` to go to `node` with its whole tree, as the input `event_id`.
    ///
    /// It is a command into its Inbox, whichever node holds the root: consumed at the next Round
    /// boundary, and carried out once every Session of the tree has finished the Round it is in.
    /// What came of it is in the root's Log. A repeated event ID is accepted once.
    ///
    /// Fails with `ChildRoams` for a child, with `UnknownNode` when no member has the name, and
    /// with `SessionStopped` when the root is here and a failure stopped it.
    pub async fn roam(
        &self,
        session: &SessionRecord,
        node: &NodeName,
        event_id: EventId,
    ) -> Result<RoamRequested, KernelError> {
        if session.parent.is_some() {
            return Err(KernelError::ChildRoams {
                child: session.name.clone(),
                root: self.session(session.root).await?.name,
            });
        }
        let members = self.deps.store.control_plane().await?.members;
        let Some(to) = members.iter().find(|member| member.name == *node) else {
            return Err(KernelError::UnknownNode {
                node: node.clone(),
                members: members.into_iter().map(|member| member.name).collect(),
            });
        };
        let to = NodeRef {
            id: to.node,
            name: to.name.clone(),
        };
        let holder = self.deps.store.elsewhere(session.id).await?;
        let from = NodeRef {
            id: session.binding.node,
            name: holder.map_or_else(|| self.deps.store.node().name, |there| there.holder.name),
        };
        let command = Event {
            id: event_id,
            ..self.command(session.id, EventBody::Roam { to: to.clone() })
        };
        let accepted = self.accept(std::slice::from_ref(&command), None).await?;
        if accepted[0].refused() {
            return Err(SessionArchived::here(session.reference()).into());
        }
        Ok(RoamRequested { from, to })
    }

    /// The active schedules of every unarchived Session, or of one, in due order.
    ///
    /// They are the effective view: an accepted cancel or reminder counts before its Session
    /// consumes it.
    pub async fn schedules(
        &self,
        session: Option<SessionId>,
    ) -> Result<Vec<Scheduled>, KernelError> {
        let timezone = self.deps.registry.view().config.kernel.timezone;
        let schedules = self.deps.store.schedules(session).await?;
        Ok(crate::scheduler::in_due_order(schedules, timezone)?)
    }

    /// Stop an active schedule: a command into the Inbox of the Session it belongs to.
    ///
    /// The node that holds the Session writes no reminder once it has the command; the Session
    /// records the cancel at its next Round boundary, at once while idle, and once it runs again if
    /// it has stopped. Returns the Session, or none when no unarchived one has the schedule active
    /// when the command would be written.
    pub async fn cancel_schedule(
        &self,
        schedule: ScheduleId,
    ) -> Result<Option<SessionId>, KernelError> {
        let Some(owner) = self
            .deps
            .store
            .schedules(None)
            .await?
            .into_iter()
            .find(|row| row.id == schedule && row.state == ScheduleState::Active)
            .map(|row| row.session)
        else {
            return Ok(None);
        };
        let command = self.command(owner, EventBody::CancelSchedule { schedule });
        let accepted = self.accept(std::slice::from_ref(&command), None).await?;
        self.deps.scheduler.changed.notify_one();
        if accepted[0].refused() {
            // Cancelled, reminded for the last time, or archived since it was read.
            return Ok(None);
        }
        Ok(Some(owner))
    }

    /// The owner's command `body` for a Session, given on the command line.
    fn command(&self, session: SessionId, body: EventBody) -> Event {
        Event {
            id: EventId::new(),
            session,
            source: EventSource::Cli,
            body,
            received_at: self.deps.clock.now(),
        }
    }

    /// Accept an owner's command that names no schedule, and return it as it was accepted; an
    /// archived Session takes none.
    pub(super) async fn apply(
        &self,
        session: SessionId,
        body: EventBody,
    ) -> Result<Event, KernelError> {
        let command = self.command(session, body);
        let accepted = self.accept(std::slice::from_ref(&command), None).await?;
        if accepted[0].refused() {
            let session = self.session(session).await?;
            return Err(SessionArchived::here(session.reference()).into());
        }
        Ok(command)
    }

    /// Inspect live state without involving the model.
    pub async fn status(&self) -> Result<Status, KernelError> {
        let view = self.deps.registry.view();
        let node = self.deps.store.node().id;
        let safe_mode = self.deps.store.safe_mode().await?;
        let sessions = self.sessions().await?;
        let control_plane = self.deps.store.control_plane().await?;
        Ok(Status {
            timezone: view.config.kernel.timezone,
            node,
            machine: self.deps.machine.clone(),
            safe_mode,
            profiles: view.config.kernel.profiles.keys().cloned().collect(),
            sessions,
            scheduler_stopped: lock(&self.deps.scheduler.stopped).clone(),
            control_plane,
        })
    }

    /// Accept inputs together with the connection progress that brought them.
    ///
    /// An input for a Session another node holds is accepted as any other, and goes to that node
    /// once this one is connected with it. An input to an archived Session is not written and its
    /// result says so; the connection progress commits all the same. A Session here whose actor
    /// stopped takes only the commands that hold once accepted, those acting on itself and a halt,
    /// and fails anything else with `SessionStopped`. A backtrack must point at a recorded position
    /// other than a command and what says where the Session is. A Run going now is cancelled soon
    /// after a backtrack or a halt reaches its actor, and stops at its next boundary;
    /// [`Kernel::halted`] waits until a halt stopped every Session it reached.
    pub async fn accept(
        &self,
        events: &[Event],
        connection: Option<&ConnectionWrite>,
    ) -> Result<Vec<Accepted>, KernelError> {
        if self.deps.shutdown.is_cancelled() {
            return Err(KernelError::ShuttingDown);
        }
        for event in events {
            // What holds once accepted needs no actor now, and a stopped Session records it once it
            // runs again. Anything else waits for it to act, so it is refused.
            if !event.body.holds_once_accepted()
                && let Some(actor) = self.deps.trees.actor(event.session)
            {
                actor.ensure_serving()?;
            }
            if let EventBody::Backtrack { to: Some(to) } = event.body {
                self.check_backtrack(event.session, to).await?;
            }
        }
        // A profile command names a profile the registered configuration defines now. A
        // registration that removes it afterwards fails the Session's next Round instead.
        let view = self.deps.registry.view();
        let undefined = events.iter().find_map(|event| match &event.body {
            EventBody::SetProfile { profile } => {
                (!view.config.kernel.profiles.contains_key(profile)).then_some(profile)
            }
            _ => None,
        });
        if let Some(profile) = undefined {
            return Err(KernelError::UnknownProfile(profile.clone()));
        }
        Ok(self.deps.store.accept(events, connection).await?)
    }

    /// Whether `session` can accept a compaction request now: a Run is under way, or its current
    /// conversation has a complete Round to compact.
    pub async fn can_request_compaction(&self, session: SessionId) -> Result<bool, KernelError> {
        let entries = read_back(self.deps.store.as_ref(), session, |entries| {
            let reads = [
                transcript::transcript_reach(entries),
                OpenRun::reach(entries),
            ];
            earliest(reads)
        })
        .await?;
        let conversation = transcript::conversation(&entries);
        Ok(OpenRun::find(&entries).is_some() || transcript::has_compactable_round(&conversation))
    }

    async fn check_backtrack(&self, session: SessionId, to: LogPos) -> Result<(), KernelError> {
        let rejected = |reason| KernelError::Backtrack {
            session,
            to,
            reason,
        };
        let entry = self
            .deps
            .store
            .log_entry(session, to)
            .await?
            .ok_or_else(|| rejected("the position is not in its Log"))?;
        match &entry.body {
            EntryBody::EventConsumed { event } if event.body.is_command() => {
                Err(rejected("the position is a command"))
            }
            EntryBody::RoamStarted { .. }
            | EntryBody::RoamFailed { .. }
            | EntryBody::HolderChanged { .. } => {
                Err(rejected("the position says where the session is"))
            }
            _ => Ok(()),
        }
    }
}
