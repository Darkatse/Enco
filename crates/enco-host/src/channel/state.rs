//! What a connection goes on from, and what its parts mean: where conversations go, how far each
//! Session was read, and what the protocol was made to show.
use super::*;
use std::collections::BTreeSet;

/// A connection's committed state, which the host alone reads and writes.
///
/// It is what the owner chose for conversations, what the protocol said and was made to show, and
/// how far the connection came. It holds nothing that is recorded elsewhere: the connection's
/// commits say which updates, deliveries and Sessions it is done with, and the Logs say which
/// Sessions took inputs from the account. So a node may take the account over with an older state.
/// Some choices are undone then, and some of the way is gone once more, but no Session waits in
/// vain for its replies to be sent.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct State {
    /// How far the protocol was read.
    pub(super) protocol: Option<Value>,
    /// The Session each conversation went to last. [`Route::of`] says where it goes now.
    pub(super) routes: BTreeMap<String, SessionId>,
    /// The conversations that the protocol says are no more, until something is asked there again.
    pub(super) gone: BTreeSet<String>,
    /// What was said in a group since the Agent was last asked there.
    pub(super) context: BTreeMap<String, Vec<EarlierMessage>>,
    /// The groups in which everyone may ask the Agent.
    pub(super) everyone: BTreeSet<String>,
    /// The Sessions whose replies the connection delivers, each with how far it was read for that.
    ///
    /// One that is missing is found by its Log, unless the connection is done with it.
    pub(super) followed: BTreeMap<SessionId, Cursor>,
    /// The delivery that is being sent.
    pub(super) sending: Option<Delivery>,
    /// What came of opening a conversation for each child Session that was to have one.
    pub(super) children: BTreeMap<SessionId, Appearance>,
    /// What came of making a card for each Run whose view has not ended.
    pub(super) activity: BTreeMap<RunId, connection::activity::Card>,
}

impl State {
    /// The state this node has of the connection of `account`; a fresh one before its first.
    pub(super) async fn of(
        store: &FullNodeStore,
        account: &ChannelAccount,
    ) -> Result<Self, ChannelError> {
        let state = store.connection_state(account).await?;
        Ok(state
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default())
    }

    /// How far what `session` said was delivered; none before the first of it, or when it is not
    /// followed.
    pub(super) fn delivered_through(&self, session: SessionId) -> Option<LogPos> {
        self.followed.get(&session)?.processed
    }

    /// Forget a conversation that the protocol says is no more: its route, its cards, and what was
    /// kept for it as a group.
    pub(super) fn forget(&mut self, conversation: &str) {
        self.routes.remove(conversation);
        self.activity.retain(|_, card| card.target != conversation);
        self.everyone.remove(conversation);
        self.context.remove(conversation);
        self.gone.insert(conversation.into());
    }
}

/// Which Session a conversation has, for whatever comes from it and goes to it. What a message
/// starts in one that has none goes by its kind.
pub(super) enum Route {
    /// None, as far as this node knows.
    Unrouted,
    /// This unarchived one.
    Live(SessionId),
    /// None any more: it had this one, which is archived.
    Archived(SessionRef),
}

impl Route {
    /// The route of `conversation` with `account`: to the Session that `routes` has for it, or else
    /// to the root created for it, which an older state does not know of.
    pub(super) async fn of(
        kernel: &Kernel,
        account: &ChannelAccount,
        routes: &BTreeMap<String, SessionId>,
        conversation: &str,
    ) -> Result<Self, ChannelError> {
        let known = routes.get(conversation).copied();
        let session = match known {
            Some(id) => unless_gone(kernel.session(id).await)?,
            None => None,
        };
        let archived = match session {
            Some(session) if session.archived_at.is_none() => return Ok(Self::Live(session.id)),
            archived => archived,
        };
        let own = kernel.find_conversation_root(account, conversation, known);
        Ok(match (own.await?, archived) {
            (Some(root), _) => Self::Live(root.id),
            (None, Some(archived)) => Self::Archived(archived.reference()),
            (None, None) => Self::Unrouted,
        })
    }

    /// Whether the conversation has, or had last, `session`.
    pub(super) fn leads_to(&self, session: SessionId) -> bool {
        match self {
            Self::Unrouted => false,
            Self::Live(id) => *id == session,
            Self::Archived(archived) => archived.id == session,
        }
    }
}

/// How a Run's card or a child's conversation appears on the connection: what came of creating
/// it, which happens once.
#[derive(Clone, Serialize, Deserialize)]
pub(super) enum Appearance {
    /// The protocol's ID for what was created: the card's message, or the conversation.
    Shown(String),
    /// The connection goes without it here: nothing is shown and nothing will be created.
    ///
    /// Creating it failed or its result is unknown, the protocol has no way to show it here, or
    /// something else shows it, such as a draft.
    Forgone,
}

/// How far a Session's Log was read, for what to deliver or for what to show.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Cursor {
    /// The last entry that was read; none before the first.
    pub(super) processed: Option<LogPos>,
    /// Where replies were going at `processed`, which is all a projection resumes from.
    pub(super) destination: Option<ReplyDestination>,
}

impl Cursor {
    /// What the Log of `session` got after this cursor; none when the Session is no more.
    ///
    /// When it was taken over in there, where replies were going is read anew first: the input that
    /// chose it may be among what the takeover left out.
    pub(super) async fn read_on(
        &mut self,
        kernel: &Kernel,
        session: SessionId,
    ) -> Result<Option<Vec<Entry>>, KernelError> {
        let Some(entries) = unless_gone(kernel.log(session, self.processed).await)? else {
            return Ok(None);
        };
        let taken_over = |entry: &Entry| entry.body.taken_over_at().is_some();
        if let Some(processed) = self.processed
            && entries.iter().any(taken_over)
        {
            self.destination = kernel.reply_destination(session, processed).await?;
        }
        Ok(Some(entries))
    }
}
