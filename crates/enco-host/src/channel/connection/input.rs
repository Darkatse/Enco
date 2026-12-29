//! The connection's update boundary: routing, group context and owner commands commit here.
use super::*;
use crate::status::OwnerAt;
use enco_kernel::{ChannelCommand, ChannelCommandKind, ConversationRoot, SessionArchived};
use transport::Disposition;

pub(super) const NO_GROUP_PROFILE: &str =
    "Set group_profile for this connection to use the Agent in group chats.";
const GROUP_SESSION: &str = "A group chat always uses its own Session.";
const REFUSAL: &str = "Only the owner can use this.";

/// The commands the connection understands, as offered in the protocol's menus.
fn commands() -> Vec<ChannelCommand> {
    use ChannelCommandKind::{
        Archive, Backtrack, Cancel, Clear, Compact, Everyone, Halt, Session, Status, Takeover,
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
            Takeover,
            "Take over a Session from a node out of reach, or list them with /takeover",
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

/// An update that asks for something: which one it is, and who said it in which conversation.
pub(super) struct Asked {
    /// The update's key.
    pub key: String,
    pub conversation: String,
    pub kind: transport::ConversationKind,
    /// Where an input it brings a Session comes from.
    pub source: EventSource,
}

impl Asked {
    /// Where the owner reads what is said back; none in a group chat, where others read it too.
    pub(super) fn owner_at(&self) -> Option<OwnerAt> {
        self.kind.private().then_some(OwnerAt::PrivateConversation)
    }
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
            conversation,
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
        state.gone.remove(&conversation);
        let asked = Asked {
            key,
            source: EventSource::Channel {
                protocol: self.identity.protocol.clone(),
                account: self.identity.account.clone(),
                conversation: conversation.clone(),
                sender,
                sender_name,
                owner,
                message,
                origin,
            },
            conversation,
            kind,
        };
        let receipt = match action {
            Action::Message(content) => return self.message(state, asked, content).await,
            Action::Backtrack => return self.backtrack(state, asked, reply_to).await,
            Action::Status => return self.status(state, asked).await,
            Action::Compact => return self.compact(state, asked).await,
            Action::Clear => return self.clear(state, asked).await,
            Action::Cancel => return self.cancel_session(state, asked).await,
            Action::Halt(name) => return self.halt_session(state, asked, name).await,
            Action::Archive(name) => return self.archive_session(state, asked, name).await,
            Action::Takeover(name) => return self.take_over_session(state, asked, name).await,
            Action::SelectSession(_) | Action::Sessions if !asked.kind.private() => {
                GROUP_SESSION.into()
            }
            Action::SelectSession(name) => match answered(self.kernel.open_session(&name).await)? {
                Ok(session) => {
                    state.routes.insert(asked.conversation, session.id);
                    format!("Switched to {}.", code(&session.name))
                }
                Err(receipt) => receipt,
            },
            Action::Sessions => self.sessions(&state, &asked).await?,
            Action::Everyone(open) => everyone(&mut state, asked.conversation, &asked.kind, open),
        };
        self.receipt(state, asked.key, receipt).await
    }

    /// Route a message to the Session `destination` gives, creating `main` or the conversation's
    /// own Session when it does not exist yet.
    async fn message(
        &mut self,
        mut state: State,
        asked: Asked,
        content: enco_kernel::ChannelContent<Attachment, Quote>,
    ) -> Result<Option<String>, ChannelError> {
        let routed = match self.destination(&state, &asked).await? {
            Ok(routed) => routed,
            Err(refusal) => return self.receipt(state, asked.key, refusal).await,
        };
        let conversation = &asked.conversation;
        let opened = match routed.destination {
            conversation::Destination::Session(session) => Ok(session),
            conversation::Destination::Main => {
                answered(self.kernel.open_session(MAIN_SESSION).await)?.map(|main| main.id)
            }
            conversation::Destination::New { profile, name } => {
                let root = ConversationRoot {
                    account: self.account.clone(),
                    conversation: conversation.clone(),
                    // Without a live route, what the conversation still has of one leads to a
                    // Session that is archived, or is no more.
                    replaces: state.routes.get(conversation).copied(),
                    name: self.session_name(conversation, name.as_deref())?,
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
            Err(reason) => return self.receipt(state, asked.key, refused(reason)).await,
        };
        // The conversation goes there from now on, and what was said in it before goes along.
        state.routes.insert(conversation.clone(), session);
        let earlier = state.context.remove(conversation).unwrap_or_default();
        let body = EventBody::UserMessage {
            text: content.text,
            attachments: content.attachments,
            unviewable: content.unviewable,
            earlier,
            quote: content.quote,
        };
        let waiting = match self.submit(state, asked, session, body).await? {
            Ok(waiting) => waiting,
            Err(reason) => return Ok(Some(refused(reason))),
        };
        // The owner learns where a conversation whose Session was archived goes now.
        let rerouted = self.rerouted(routed.archived, session).await?;
        Ok(conversation::receipt_of([rerouted, waiting]))
    }

    /// The name of the root that `conversation` creates: its own name as one segment, or else the
    /// connection's name and the conversation's ID.
    fn session_name(
        &self,
        conversation: &str,
        name: Option<&str>,
    ) -> Result<SessionName, ChannelError> {
        let name = name
            .and_then(transcribe_name_segment)
            .or_else(|| transcribe_name_segment(&format!("{}:{conversation}", self.settings.name)))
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

    /// Accept the update with what it brings `session`, the input or command `body`.
    ///
    /// Returns why the input waits here, when another node holds the Session and does not get it
    /// soon. The inner error is why the Session did not take the input, as [`Connection::give`]
    /// says.
    pub(super) async fn submit(
        &mut self,
        state: State,
        asked: Asked,
        session: SessionId,
        body: EventBody,
    ) -> Result<Result<Option<String>, String>, ChannelError> {
        let owner = asked.owner_at();
        let event = self.event(&asked, session, body);
        if let Err(refusal) = self.give(state, asked.key, event).await? {
            return Ok(Err(refusal));
        }
        let waiting = self.node_overview.waiting(session, owner).await?;
        Ok(Ok(waiting.map(|waiting| waiting.note)))
    }

    /// What the update brings `session` now, as the input or command `body`.
    ///
    /// Whichever node reads the update, the input has the same identity.
    pub(super) fn event(&self, asked: &Asked, session: SessionId, body: EventBody) -> Event {
        Event {
            id: EventId::of_channel_update(&self.account, &asked.key),
            session,
            source: asked.source.clone(),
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

fn everyone(
    state: &mut State,
    conversation: String,
    kind: &transport::ConversationKind,
    open: Option<bool>,
) -> String {
    if kind.private() {
        return "Opening to everyone applies only to group chats.".into();
    }
    match open {
        Some(true) => {
            state.everyone.insert(conversation);
            "Everyone in this group can now ask the Agent."
        }
        Some(false) => {
            state.everyone.remove(&conversation);
            "Only you can ask the Agent in this group now."
        }
        None if state.everyone.contains(&conversation) => {
            "Everyone in this group can ask the Agent."
        }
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
