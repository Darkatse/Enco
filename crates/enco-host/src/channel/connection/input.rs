//! The connection's update boundary: routing, group context and owner commands commit here.
use super::*;
use enco_kernel::{ChannelCommand, ChannelCommandKind, CommandEffect};
use transport::Disposition;

pub(super) const NO_GROUP_PROFILE: &str =
    "Set group_profile for this connection to use the Agent in group chats.";
const GROUP_SESSION: &str = "A group chat always uses its own Session.";
const REFUSAL: &str = "Only the owner can use this.";

/// The commands the connection understands, as offered in the protocol's menus.
fn commands() -> Vec<ChannelCommand> {
    use ChannelCommandKind::{
        Archive, Backtrack, Cancel, Clear, Compact, Everyone, Halt, Session, Status,
    };
    [
        (
            Session,
            "List Sessions, or switch with /session <name>",
            true,
            false,
        ),
        (Cancel, "Stop the current work", true, true),
        (
            Status,
            "Show this conversation's Session and its context",
            true,
            true,
        ),
        (
            Compact,
            "Compact the conversation before the next Run",
            true,
            true,
        ),
        (
            Clear,
            "Start the conversation over; /backtrack can return",
            true,
            true,
        ),
        (
            Halt,
            "Halt a Session and its children, or this conversation's Session",
            true,
            true,
        ),
        (
            Archive,
            "Archive a Session and its children, or list Sessions with /archive",
            true,
            false,
        ),
        (
            Backtrack,
            "Reply to a message with this to go back to it",
            true,
            true,
        ),
        (
            Everyone,
            "on or off: let everyone in this group ask the Agent",
            false,
            true,
        ),
    ]
    .into_iter()
    .map(|(kind, description, direct, group)| ChannelCommand {
        kind,
        description: description.into(),
        direct,
        group,
    })
    .collect()
}

impl Connection {
    /// Offer the commands in the protocol's menus; a failure is reported, not fatal.
    pub(super) async fn register_commands(&self) {
        if let Err(error) =
            health::call(&self.kernel, &self.code, self.adapter.commands(&commands())).await
        {
            tracing::warn!(%error, "channel command menu registration failed");
            *lock(&self.menu_failure) = Some(error.to_string());
        }
    }

    /// Accept one prepared message; its receipt waits for the reading's acknowledgments.
    pub(super) async fn accept(&mut self, update: transport::Prepared) -> Result<(), ChannelError> {
        let transport::Prepared {
            key,
            origin,
            disposition,
        } = update;
        let mut state = self.state.clone();
        let receipt = match disposition {
            Disposition::Duplicate => return Ok(()),
            Disposition::Refused { handle } => {
                self.commit_update(state, key, None).await?;
                Some(Receipt::Answer {
                    handle,
                    text: Some(REFUSAL.into()),
                })
            }
            Disposition::Ignored => {
                self.commit_update(state, key, None).await?;
                None
            }
            Disposition::Earlier {
                conversation,
                message,
            } => {
                if self.settings.context > 0 {
                    let buffer = state.context.entry(conversation).or_default();
                    buffer.push(message);
                    let excess = buffer.len().saturating_sub(self.settings.context);
                    buffer.drain(..excess);
                }
                self.commit_update(state, key, None).await?;
                None
            }
            Disposition::Input(input) => {
                let target = input.conversation.clone();
                let respond = input.respond.clone();
                let text = self.input(state, key, origin, input).await?;
                match respond {
                    Some(handle) => Some(Receipt::Answer { handle, text }),
                    None => text.map(|text| Receipt::Say { target, text }),
                }
            }
        };
        self.receipts.extend(receipt);
        Ok(())
    }

    /// Carry out an authorized input; the result is the receipt's text, if it has one.
    async fn input(
        &mut self,
        mut state: State,
        key: String,
        origin: MappingOrigin,
        input: transport::Input,
    ) -> Result<Option<String>, ChannelError> {
        let transport::Input {
            conversation: target,
            message,
            sender,
            sender_name,
            owner,
            kind,
            reply_to,
            respond: _,
            action,
        } = input;
        let private = kind.private();
        let source = EventSource::Channel {
            protocol: self.identity.protocol.clone(),
            account: self.identity.account.clone(),
            conversation: target.clone(),
            sender,
            sender_name,
            owner,
            message,
            origin,
        };
        let receipt = match action {
            Action::Message(content) => {
                return self
                    .message(state, key, source, (&target, kind), content)
                    .await;
            }
            Action::Backtrack => {
                return self.backtrack(state, &target, source, key, reply_to).await;
            }
            Action::Status => return self.status(state, key, &target, &kind).await,
            Action::Compact => return self.compact(state, key, source, &target, &kind).await,
            Action::Clear => return self.clear(state, key, source, &target, &kind).await,
            Action::SelectSession(_) | Action::Sessions if !private => GROUP_SESSION.into(),
            Action::SelectSession(name) => match answered(self.kernel.open_session(&name).await)? {
                Ok(session) => {
                    state.chats.insert(target.clone(), session.id);
                    format!("Switched to {}.", session.name)
                }
                Err(receipt) => receipt,
            },
            Action::Sessions => self.sessions(&target).await?,
            Action::Cancel => return self.cancel_session(state, key, (&target, &kind)).await,
            Action::Halt(name) => {
                return self
                    .stop_session(state, key, source, (&target, &kind), name, false)
                    .await;
            }
            Action::Archive(name) => {
                return self
                    .stop_session(state, key, source, (&target, &kind), name, true)
                    .await;
            }
            Action::Everyone(open) => everyone(&mut state, &target, private, open),
        };
        self.receipt(state, key, receipt).await
    }

    /// Route a message to the Session `destination` gives, creating `main` or the conversation's
    /// own Session when it does not exist yet.
    async fn message(
        &mut self,
        mut state: State,
        key: String,
        source: EventSource,
        (target, kind): (&str, transport::ConversationKind),
        content: enco_kernel::ChannelContent<Attachment, Quote>,
    ) -> Result<Option<String>, ChannelError> {
        let routed = match self.destination(&state, target, &kind).await? {
            Ok(routed) => routed,
            Err(refusal) => return self.receipt(state, key, refusal).await,
        };
        let opened = match routed.destination {
            conversation::Destination::Routed(session) => Ok(session),
            conversation::Destination::Main => {
                answered(self.kernel.open_session(MAIN_SESSION).await)?.map(|main| main.id)
            }
            conversation::Destination::New { profile, name } => {
                self.conversation_root(&state, target, name.as_deref(), profile)
                    .await?
            }
        };
        // A Session that cannot be opened here takes no message: the owner is told why.
        let session = match opened {
            Ok(session) => session,
            Err(receipt) => return self.receipt(state, key, receipt).await,
        };
        state.chats.insert(target.into(), session);
        let earlier = state.context.remove(target).unwrap_or_default();
        let body = EventBody::UserMessage {
            text: content.text,
            attachments: content.attachments,
            unviewable: content.unviewable,
            earlier,
            quote: content.quote,
        };
        if let Some(refusal) = self.submit(state, session, source, body, key).await? {
            return Ok(Some(refusal));
        }
        // The owner learns where a conversation whose Session was archived goes now.
        self.rerouted(routed.archived, session).await
    }

    /// The name of a Session that `target` creates: the conversation's own name as one segment,
    /// or else the connection's name and the conversation's ID.
    fn session_name(&self, target: &str, name: Option<&str>) -> Result<String, ChannelError> {
        if let Some(name) = name.and_then(transcribe_name_segment) {
            return Ok(name);
        }
        transcribe_name_segment(&format!("{}:{target}", self.settings.name)).ok_or_else(|| {
            ChannelError::Config(format!(
                "connection name {} cannot name a Session",
                self.settings.name
            ))
        })
    }

    /// The root that `target` goes to when it has no live route, created before its message is
    /// accepted.
    ///
    /// Each request is identified by the conversation and the Session it takes over from: the
    /// one the conversation's route still leads to, or none. A request sent again reads the root
    /// it was given, so the roots given from one starting point form a chain, which a later
    /// message walks again to its unarchived end, or past its archived end to a new root.
    ///
    /// A connection that stopped after a root was created and before the message was accepted
    /// thus finds that root. A conversation the protocol forgot starts again from "none" and
    /// finds the end of that chain; a root it got after the owner moved it to another Session
    /// with `/session` is not on it.
    ///
    /// The inner failure is the receipt for a root that cannot be opened here: the control plane
    /// did not decide the request, or another member holds the root the request was given.
    async fn conversation_root(
        &self,
        state: &State,
        target: &str,
        name: Option<&str>,
        profile: ProfileName,
    ) -> Result<Result<SessionId, String>, ChannelError> {
        let name = SessionName::root(&self.session_name(target, name)?)
            .map_err(|error| ChannelError::Config(error.to_string()))?;
        let connection = self.identity.key();
        // Without a live route, what the conversation still has of one leads to an archived
        // Session.
        let mut replaces = state.chats.get(target).copied();
        loop {
            let request = CommandId::conversation_root(&connection, target, replaces);
            let given = self
                .kernel
                .create_root(request, name.clone(), profile.clone());
            let given = match answered(given.await)? {
                Ok(given) => given,
                Err(receipt) => return Ok(Err(receipt)),
            };
            match given {
                GivenRoot::Unarchived(root) => return Ok(Ok(root.id)),
                // A request's root is created only once the Session it takes over from exists,
                // so each step is to a root created later, and the walk ends.
                GivenRoot::Archived(root) => replaces = Some(root),
                // The request was given a root while another node held this connection.
                GivenRoot::Elsewhere(root) => {
                    return Ok(Err(SessionLookupError::HeldElsewhere(root).to_string()));
                }
            }
        }
    }

    /// Accept the update; `text` is its receipt.
    pub(super) async fn receipt(
        &mut self,
        state: State,
        key: String,
        text: String,
    ) -> Result<Option<String>, ChannelError> {
        self.commit_update(state, key, None).await?;
        Ok(Some(text))
    }

    /// Accept the update with an input for `session`, and follow the Session's replies.
    ///
    /// Returns a receipt for the owner when the Session is archived and refused the input.
    pub(super) async fn submit(
        &mut self,
        mut state: State,
        session: SessionId,
        source: EventSource,
        body: EventBody,
        key: String,
    ) -> Result<Option<String>, ChannelError> {
        state.outbound.entry(session).or_default();
        let event = Event {
            id: EventId::new(),
            session,
            source,
            body,
            received_at: self.clock.now(),
        };
        match self.commit_update(state, key, Some(event)).await? {
            Some(Accepted::New | Accepted::Duplicate) | None => {}
            Some(Accepted::Archived) => {
                let name = self.kernel.session(session).await?.name;
                return Ok(Some(format!(
                    "Session {name} is archived and accepts no input."
                )));
            }
            // Only an Event naming a schedule can find it inactive.
            Some(Accepted::Inactive) => {
                return Err(KernelError::from(StoreError::Inbox(format!(
                    "session {session} refused a channel input as naming an inactive schedule"
                )))
                .into());
            }
        }
        self.follow(session).await?;
        self.observe(session).await?;
        Ok(None)
    }
}

fn everyone(state: &mut State, target: &str, private: bool, open: Option<bool>) -> String {
    if private {
        return "Opening to everyone applies only to group chats.".into();
    }
    match open {
        Some(true) => {
            state.everyone.insert(target.into());
            "Everyone in this group can now ask the Agent."
        }
        Some(false) => {
            state.everyone.remove(target);
            "Only you can ask the Agent in this group now."
        }
        None if state.everyone.contains(target) => "Everyone in this group can ask the Agent.",
        None => "Only you can ask the Agent in this group.",
    }
    .into()
}

/// What the kernel did for the owner, or the receipt for a failure the channel answers.
///
/// A failure is answered when it only says where a Session is, or that the control plane did
/// not decide a command: the update is accepted with the receipt and nothing waits for later.
/// An undecided command may yet take effect, and sending the same thing again finds out, since
/// a conversation's request for a root is derived from the conversation. Any other failure
/// stops the connection.
pub(super) fn answered<T>(
    result: Result<T, KernelError>,
) -> Result<Result<T, String>, ChannelError> {
    let error = match result {
        Ok(done) => return Ok(Ok(done)),
        Err(error) => error,
    };
    match &error {
        KernelError::Lookup(_) => Ok(Err(error.to_string())),
        KernelError::Control(control) => Ok(Err(match control.effect() {
            CommandEffect::Nothing => error.to_string(),
            CommandEffect::Unknown => {
                format!("{error}; it may yet take effect, so send this again")
            }
        })),
        _ => Err(error.into()),
    }
}
