//! Where a conversation goes, by the one rule messages and commands share, and the two commands
//! that change the conversation: `/clear` and `/compact`.
use super::{input::Asked, *};

const NO_SESSION: &str = "This conversation has no Session yet; its first message starts one.";
const NOTHING_TO_COMPACT: &str = "Nothing to compact yet.";
const COMPACTION_REQUESTED: &str = "The conversation will be compacted when the next Run starts.";
const CLEARED: &str = "Cleared the conversation; nothing was deleted. To return, use /backtrack on \
    the last reply before this.";

/// Where a conversation goes now, and the archived Session its route led to, if it did.
pub(super) struct Routed {
    pub destination: Destination,
    pub archived: Option<SessionName>,
}

/// The Session a conversation goes to, or else the one its next message starts; nothing but a
/// message starts one.
pub(super) enum Destination {
    /// This one, which is not archived.
    Session(SessionId),
    /// `main`, which does not exist yet.
    Main,
    /// A root or group Session of its own.
    New {
        profile: ProfileName,
        /// The conversation's own name, which names a root Session.
        name: Option<String>,
    },
}

impl Destination {
    /// The Session it goes to already, if to any.
    pub(super) fn session(&self) -> Option<SessionId> {
        match self {
            Self::Session(session) => Some(*session),
            Self::Main | Self::New { .. } => None,
        }
    }
}

impl Connection {
    /// Where the conversation goes now: its live route, otherwise `main` or a Session of its own.
    ///
    /// `Err` is the refusal for a group chat the connection has no profile for.
    pub(super) async fn destination(
        &self,
        state: &State,
        asked: &Asked,
    ) -> Result<Result<Routed, String>, ChannelError> {
        let (profile, name) = match &asked.kind {
            transport::ConversationKind::Main => (None, None),
            transport::ConversationKind::Root { name } => {
                (Some(ProfileName::default()), name.clone())
            }
            transport::ConversationKind::Group => match self.settings.group_profile.clone() {
                Some(profile) => (Some(profile), None),
                None => return Ok(Err(input::NO_GROUP_PROFILE.into())),
            },
        };
        let conversation = &asked.conversation;
        let route = Route::of(&self.kernel, &self.account, &state.routes, conversation).await?;
        let destination = match (&route, profile) {
            (Route::Live(session), _) => Destination::Session(*session),
            (_, None) => match self.kernel.find_session(MAIN_SESSION).await {
                Ok(main) => Destination::Session(main.id),
                Err(KernelError::Lookup(_)) => Destination::Main,
                Err(error) => return Err(error.into()),
            },
            (_, Some(profile)) => Destination::New { profile, name },
        };
        let archived = match route {
            Route::Archived(session) => Some(session.name),
            Route::Unrouted | Route::Live(_) => None,
        };
        Ok(Ok(Routed {
            destination,
            archived,
        }))
    }

    /// What the owner learns when a conversation whose Session was archived goes to `now`.
    pub(super) async fn rerouted(
        &self,
        archived: Option<SessionName>,
        now: SessionId,
    ) -> Result<Option<String>, ChannelError> {
        let Some(archived) = archived else {
            return Ok(None);
        };
        let now = self.kernel.session(now).await?.name;
        Ok(Some(format!(
            "{} is archived; this conversation now goes to {}.",
            code(&archived),
            code(&now)
        )))
    }

    /// The Session a conversation command acts on, routed as a message would route it.
    ///
    /// It comes with the notice for an archived route. `Err` is the receipt when there is none,
    /// since a command never creates a Session.
    pub(super) async fn addressed(
        &self,
        state: &mut State,
        asked: &Asked,
    ) -> Result<Result<(SessionId, Option<String>), String>, ChannelError> {
        let Routed {
            destination,
            archived,
        } = match self.destination(state, asked).await? {
            Ok(routed) => routed,
            Err(refusal) => return Ok(Err(refusal)),
        };
        Ok(match destination.session() {
            Some(session) => {
                state.routes.insert(asked.conversation.clone(), session);
                Ok((session, self.rerouted(archived, session).await?))
            }
            None => Err(match archived {
                Some(archived) => format!(
                    "{} is archived; the next message here starts a new Session.",
                    code(&archived)
                ),
                None => NO_SESSION.into(),
            }),
        })
    }

    pub(super) async fn clear(
        &mut self,
        mut state: State,
        asked: Asked,
    ) -> Result<Option<String>, ChannelError> {
        let (session, notice) = match self.addressed(&mut state, &asked).await? {
            Ok(addressed) => addressed,
            Err(receipt) => return self.receipt(state, asked.key, receipt).await,
        };
        let body = EventBody::Backtrack { to: None };
        let submitted = self.submit(state, asked, session, body).await?;
        Ok(commanded(submitted, notice, CLEARED))
    }

    pub(super) async fn compact(
        &mut self,
        mut state: State,
        asked: Asked,
    ) -> Result<Option<String>, ChannelError> {
        let (session, notice) = match self.addressed(&mut state, &asked).await? {
            Ok(addressed) => addressed,
            Err(receipt) => return self.receipt(state, asked.key, receipt).await,
        };
        if !self.kernel.can_request_compaction(session).await? {
            let receipt = with_notice(notice, NOTHING_TO_COMPACT.into());
            return self.receipt(state, asked.key, receipt).await;
        }
        let submitted = self
            .submit(state, asked, session, EventBody::Compact)
            .await?;
        Ok(commanded(submitted, notice, COMPACTION_REQUESTED))
    }
}

/// A command's receipt after the notice that its conversation was rerouted, if it was.
pub(super) fn with_notice(notice: Option<String>, receipt: String) -> String {
    paragraphs(notice.into_iter().chain([receipt]))
}

/// The receipt of a command a Session was given, or why the Session refused it.
///
/// `done` says what the command does. It stands after the notice that the conversation was
/// rerouted, and before why the command waits here.
pub(super) fn commanded(
    submitted: Result<Option<String>, String>,
    notice: Option<String>,
    done: &str,
) -> Option<String> {
    match submitted {
        Ok(waiting) => receipt_of([notice, Some(done.into()), waiting]),
        Err(refusal) => Some(refusal),
    }
}

/// The receipt that says each of `parts` there is; none when there is none to say.
pub(super) fn receipt_of(parts: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let receipt = paragraphs(parts.into_iter().flatten());
    (!receipt.is_empty()).then_some(receipt)
}

/// `parts`, each a paragraph or a list of its own.
///
/// What a channel sends is Markdown, in which a single line break is only a space.
pub(super) fn paragraphs(parts: impl IntoIterator<Item = String>) -> String {
    parts.into_iter().collect::<Vec<_>>().join("\n\n")
}
