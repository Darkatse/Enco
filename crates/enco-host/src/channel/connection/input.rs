//! The connection's update boundary: routing, group context and owner commands commit here.
use super::*;
use enco_kernel::{ChannelCommand, ChannelCommandKind, ConversationRoot, SessionArchived};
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
                self.commit_update(state, key).await?;
                Some(Receipt::Answer {
                    handle,
                    text: Some(REFUSAL.into()),
                })
            }
            Disposition::Ignored => {
                self.commit_update(state, key).await?;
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
                self.commit_update(state, key).await?;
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
        // It is there, whatever the protocol said of it before.
        state.gone.remove(&target);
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
                return self
                    .backtrack(state, key, source, (&target, &kind), reply_to)
                    .await;
            }
            Action::Status => return self.status(state, key, &target, &kind).await,
            Action::Compact => return self.compact(state, key, source, &target, &kind).await,
            Action::Clear => return self.clear(state, key, source, &target, &kind).await,
            Action::SelectSession(_) | Action::Sessions if !private => GROUP_SESSION.into(),
            Action::SelectSession(name) => match answered(self.kernel.open_session(&name).await)? {
                Ok(session) => {
                    state.routes.insert(target.clone(), session.id);
                    format!("Switched to {}.", session.name)
                }
                Err(receipt) => receipt,
            },
            Action::Sessions => self.sessions(&state, &target, &kind).await?,
            Action::Cancel => return self.cancel_session(state, key, (&target, &kind)).await,
            Action::Halt(name) => {
                return self
                    .halt_session(state, key, source, (&target, &kind), name)
                    .await;
            }
            Action::Archive(name) => {
                return self
                    .archive_session(state, key, (&target, &kind), name)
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
            conversation::Destination::Session(session) => Ok(session),
            conversation::Destination::Main => {
                answered(self.kernel.open_session(MAIN_SESSION).await)?.map(|main| main.id)
            }
            conversation::Destination::New { profile, name } => {
                let root = ConversationRoot {
                    account: self.account.clone(),
                    conversation: target.into(),
                    // Without a live route, what the conversation still has of one leads to a
                    // Session that is archived, or is no more.
                    replaces: state.routes.get(target).copied(),
                    name: self.session_name(target, name.as_deref())?,
                    profile,
                };
                answered(self.kernel.conversation_root(root).await)?.map(|root| root.id)
            }
        };
        // Why there is no Session to take it is the kernel's to say; what became of the message is
        // said here.
        let refused = |reason: String| format!("{reason}. This message was not taken.");
        let session = match opened {
            Ok(session) => session,
            Err(reason) => return self.receipt(state, key, refused(reason)).await,
        };
        // The conversation goes there from now on, and what was said in it before goes along.
        state.routes.insert(target.into(), session);
        let earlier = state.context.remove(target).unwrap_or_default();
        let body = EventBody::UserMessage {
            text: content.text,
            attachments: content.attachments,
            unviewable: content.unviewable,
            earlier,
            quote: content.quote,
        };
        let waiting = match self.submit(state, session, source, body, key).await? {
            Ok(waiting) => waiting,
            Err(reason) => return Ok(Some(refused(reason))),
        };
        // The owner learns where a conversation whose Session was archived goes now.
        let rerouted = self.rerouted(routed.archived, session).await?;
        Ok(conversation::lines([rerouted, waiting]))
    }

    /// The name of the root that `target` creates: the conversation's own name as one segment, or
    /// else the connection's name and the conversation's ID.
    fn session_name(&self, target: &str, name: Option<&str>) -> Result<SessionName, ChannelError> {
        let name = name
            .and_then(transcribe_name_segment)
            .or_else(|| transcribe_name_segment(&format!("{}:{target}", self.settings.name)))
            .ok_or_else(|| {
                ChannelError::Config(format!(
                    "connection name {} cannot name a Session",
                    self.settings.name
                ))
            })?;
        SessionName::root(&name).map_err(|error| ChannelError::Config(error.to_string()))
    }

    /// Accept the update; `text` is its receipt.
    pub(super) async fn receipt(
        &mut self,
        state: State,
        key: String,
        text: String,
    ) -> Result<Option<String>, ChannelError> {
        self.commit_update(state, key).await?;
        Ok(Some(text))
    }

    /// Accept the update with an input for `session`.
    ///
    /// Returns why the input waits here, when another node holds the Session and does not get it
    /// soon. The inner error is why the Session did not take the input, as [`Connection::give`]
    /// says.
    pub(super) async fn submit(
        &mut self,
        state: State,
        session: SessionId,
        source: EventSource,
        body: EventBody,
        key: String,
    ) -> Result<Result<Option<String>, String>, ChannelError> {
        let event = self.event(session, &key, source, body);
        if let Err(refusal) = self.give(state, key, event).await? {
            return Ok(Err(refusal));
        }
        let waiting = self.node_overview.waiting(session).await?;
        Ok(Ok(waiting.map(|waiting| waiting.note)))
    }

    /// What `source` brings `session` now with the update `key`, as the input or command `body`.
    ///
    /// Whichever node reads the update, the input has the same identity.
    pub(super) fn event(
        &self,
        session: SessionId,
        key: &str,
        source: EventSource,
        body: EventBody,
    ) -> Event {
        Event {
            id: EventId::of_channel_update(&self.account, key),
            session,
            source,
            body,
            received_at: self.clock.now(),
        }
    }

    /// Accept the update and give the Session of `event` the event, in one transaction.
    ///
    /// The inner error is why the Session did not take it: it is archived, or has nothing where the
    /// event goes back to. The update is accepted all the same.
    pub(super) async fn give(
        &mut self,
        state: State,
        key: String,
        event: Event,
    ) -> Result<Result<(), String>, ChannelError> {
        let session = event.session;
        let accepted = self
            .write(state, Some(Handled::Update(key)), Some(event))
            .await?;
        Ok(match accepted[0] {
            Accepted::NothingToGoBackTo => Err(backtrack::NOT_RECORDED.into()),
            accepted if accepted.refused() => {
                let session = self.kernel.session(session).await?;
                Err(SessionArchived::here(session.reference()).to_string())
            }
            _ => Ok(()),
        })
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
/// A failure is answered when it only says where a Session is, or that this node has no decision
/// of the control plane on a command: the update is accepted with the receipt and nothing waits for
/// later. Any other failure stops the connection.
pub(super) fn answered<T>(
    result: Result<T, KernelError>,
) -> Result<Result<T, String>, ChannelError> {
    match result {
        Ok(done) => Ok(Ok(done)),
        Err(error @ (KernelError::Lookup(_) | KernelError::Control(_))) => {
            Ok(Err(error.to_string()))
        }
        Err(error) => Err(error.into()),
    }
}
