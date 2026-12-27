//! Forwarding the inputs this node accepted for Sessions that other nodes hold.
//!
//! An input waits in this node's Inbox until this node's copy of its Session shows it consumed.
//! Until then the node hands it to whoever holds the Session. The inputs of a tree that wait are
//! handed over together, in the order they were accepted, and those accepted meanwhile go next; no
//! tree waits for another. How far a holder has answered for them is remembered in memory alone:
//! after a restart, and to another holder, all that still wait are handed over again, and a holder
//! takes each once.
//!
//! With them goes where this node's copy of the tree ends, on which it accepted them. A holder
//! takes none while that copy has something it does not: a takeover left that out, what waits may
//! point at it, and the tree is to be told of it together with what waits. Once this node has heard
//! where the tree goes on, and cut that, they are taken.
//!
//! A node that is to hold a tree gets the inputs that wait for it before it does, as any node may
//! accept them: an answer that a child gave just before the tree left is then there with it.
use super::{
    Database, SpaceStore, StoreError,
    accept::{self, WaitingInputs},
    changes::ChangeSenders,
    control,
    exchange::{ASK_AGAIN_PAUSE, Exchange},
    session_exchange::{InputAnswer, InputsAnswer, SessionExchange},
    sessions,
    tree_commits::{self, AcceptedOn},
};
use crate::{following::Following, link::Unreached, sqlite::Ordered};
use enco_core::{NodeId, SessionId};
use enco_kernel::{HeldUp, HeldUpCause, SessionChange, SessionChanges};
use futures_util::{StreamExt, stream::FuturesUnordered};
use rusqlite::Connection;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// The inputs that are held up here, by the root of the tree each is for.
pub(super) type HeldUpInputs = BTreeMap<SessionId, HeldUp>;

/// Inputs that wait here for one tree, as they are handed over.
struct HandOver {
    /// This node's copy of the tree, on which it accepted them.
    on: AcceptedOn,
    /// At least one.
    inputs: WaitingInputs,
}

impl HandOver {
    /// What waits here for the tree of `root` after the input numbered `after`, or from the first;
    /// none when nothing does.
    fn of_tree(
        connection: &Connection,
        root: SessionId,
        after: Option<u64>,
    ) -> Result<Option<Self>, StoreError> {
        let inputs = accept::waiting_inputs(connection, root, after)?;
        if inputs.is_empty() {
            return Ok(None);
        }
        let last = tree_commits::last(connection, root)?;
        let on = AcceptedOn { root, last };
        Ok(Some(Self { on, inputs }))
    }
}

/// What hands the inputs this node accepted to the nodes that hold their Sessions.
pub(super) struct Forwarding {
    database: Ordered<Database>,
    exchange: Arc<Exchange>,
    /// What hands the holders their inputs.
    sessions: Arc<SessionExchange>,
    change_senders: ChangeSenders,
    /// Changes whenever this node applied the control plane, which may change who holds a tree.
    applied: watch::Receiver<Option<u64>>,
    held_up: Mutex<BTreeMap<NodeId, HeldUpInputs>>,
}

impl Forwarding {
    /// What forwards the inputs accepted on the node of `space`, of which `change_senders` tells,
    /// through `sessions`.
    pub(super) fn new(
        space: &SpaceStore,
        sessions: Arc<SessionExchange>,
        change_senders: ChangeSenders,
    ) -> Self {
        Self {
            database: space.database.clone(),
            exchange: Arc::clone(&space.exchange),
            sessions,
            change_senders,
            applied: space.published.applied(),
            held_up: Mutex::default(),
        }
    }

    /// The inputs that are held up here, and why the holders of their trees have not taken them.
    pub(super) fn held_up(&self) -> HeldUpInputs {
        self.lock()
            .values()
            .flatten()
            .map(|(root, held_up)| (*root, held_up.clone()))
            .collect()
    }

    /// Hand each other full node the inputs for the Sessions it holds, until the forwarding is shut
    /// down.
    pub(super) fn start(self: Arc<Self>) -> Following {
        Following::start(|stop| async move {
            let forward = |member| Arc::clone(&self).forward_to(member, stop.clone());
            self.exchange.with_each_full_node(&stop, forward).await;
        })
    }

    /// Hand `member` the inputs for the Sessions it holds until `stop`, or until it is no member
    /// any more.
    ///
    /// Each tree has one hand-over under way at most, which takes its time without the others.
    async fn forward_to(self: Arc<Self>, member: NodeId, stop: CancellationToken) {
        // Listened to before every tree is looked at, so nothing that changes after that is missed.
        let mut accepted = SessionChanges::of(&self.change_senders.inbox);
        let mut applied = self.applied.clone();
        applied.mark_unchanged();
        let mut hand_overs = FuturesUnordered::new();
        let mut under_way = BTreeSet::new();
        // The number of the last input the member answered for, by the root of each tree.
        let mut answered = BTreeMap::new();
        let mut look_at = SessionChange::Any;
        while !stop.is_cancelled() && self.exchange.is_full_node(member) {
            let trees = match self.to_hand_over(member, look_at, &answered).await {
                Ok(trees) => trees,
                Err(error) => {
                    tracing::error!(%error, %member, "the inputs for a member were not read");
                    let pause = tokio::time::sleep(ASK_AGAIN_PAUSE);
                    stop.run_until_cancelled(pause).await;
                    continue;
                }
            };
            for (root, to_hand_over) in trees {
                match to_hand_over {
                    Some(to_hand_over) => {
                        if under_way.insert(root) {
                            hand_overs.push(self.hand_over(member, to_hand_over));
                        }
                    }
                    None => self.set_held_up(member, root, None),
                }
            }
            look_at = tokio::select! {
                Some((root, last)) = hand_overs.next() => {
                    under_way.remove(&root);
                    if let Some(last) = last {
                        answered.insert(root, last);
                    }
                    // What was accepted for the tree meanwhile was left until now.
                    SessionChange::One(root)
                }
                changed = accepted.next() => changed,
                Ok(()) = applied.changed() => SessionChange::Any,
                () = stop.cancelled() => break,
            };
        }
        self.lock().remove(&member);
    }

    /// What to hand `member`, by the root of each tree to `look_at`: the one Session's, or every
    /// tree for which inputs wait here.
    ///
    /// Inputs the member `answered` for are left out. For a tree that the member does not hold
    /// there is nothing, and a Session that is no more is in no tree.
    async fn to_hand_over(
        &self,
        member: NodeId,
        look_at: SessionChange,
        answered: &BTreeMap<SessionId, u64>,
    ) -> Result<Vec<(SessionId, Option<HandOver>)>, StoreError> {
        let answered = answered.clone();
        let read = move |connection: &_| {
            let trees = match look_at {
                SessionChange::One(session) => {
                    Vec::from_iter(sessions::root_of(connection, session)?)
                }
                SessionChange::Any => accept::waiting_trees(connection)?,
            };
            let trees = trees.into_iter().map(|root| {
                let record = control::root(connection, root)?;
                let record = record.ok_or(StoreError::UnknownSession(root))?;
                let after = answered.get(&root).copied();
                let to_hand_over = if record.held_by(member) {
                    HandOver::of_tree(connection, root, after)?
                } else {
                    None
                };
                Ok((root, to_hand_over))
            });
            trees.collect()
        };
        self.database.read(read).await
    }

    /// Hand `member` what waits for one tree; returns the root of the tree with the number of the
    /// last input the member answered for.
    ///
    /// None when they are held up. This then says why in [`Forwarding::held_up`], and lasts through
    /// the pause before they are to be handed over again.
    async fn hand_over(&self, member: NodeId, to_hand_over: HandOver) -> (SessionId, Option<u64>) {
        let root = to_hand_over.on.root;
        match self.try_hand_over(member, &to_hand_over).await {
            Ok(last) => {
                self.set_held_up(member, root, None);
                (root, last)
            }
            Err(cause) => {
                let inputs = to_hand_over.inputs.len();
                self.set_held_up(member, root, Some(HeldUp { inputs, cause }));
                tokio::time::sleep(ASK_AGAIN_PAUSE).await;
                (root, None)
            }
        }
    }

    /// Hand `member`, which holds their tree, the first of the inputs, as many as go together;
    /// returns the number of the last of them, or what held them up.
    ///
    /// One that it refuses leaves this node's Inbox: nothing will consume it.
    async fn try_hand_over(
        &self,
        member: NodeId,
        to_hand_over: &HandOver,
    ) -> Result<Option<u64>, HeldUpCause> {
        let answers = self.ask_to_take(member, to_hand_over).await?;
        let mut last = None;
        for ((number, event), answer) in to_hand_over.inputs.iter().zip(answers) {
            if let InputAnswer::Refused = answer {
                let id = event.id;
                let remove =
                    move |database: &mut Database| accept::remove(&database.connection, id);
                let removed = self.database.write(remove).await;
                removed.map_err(|error| HeldUpCause::Failed {
                    reason: error.to_string(),
                })?;
            }
            last = Some(*number);
        }
        Ok(last)
    }

    /// Hand `member` every input that waits here for the tree of `root`, which it does not hold
    /// yet; returns once it answered for each, however long that takes.
    ///
    /// They wait here as before, until a Log shows them consumed.
    pub(super) async fn bring_inputs(
        &self,
        member: NodeId,
        root: SessionId,
    ) -> Result<(), StoreError> {
        let mut after = None;
        loop {
            let waiting = move |connection: &_| HandOver::of_tree(connection, root, after);
            let Some(to_hand_over) = self.database.read(waiting).await? else {
                return Ok(());
            };
            match self.ask_to_take(member, &to_hand_over).await {
                Ok(answers) => {
                    let answered = to_hand_over.inputs.iter().zip(answers).next_back();
                    after = answered.map(|((number, _), _)| *number);
                }
                Err(_) => tokio::time::sleep(ASK_AGAIN_PAUSE).await,
            }
        }
    }

    /// What became of the first of the inputs at `member`, as many as go together, or why it took
    /// none.
    async fn ask_to_take(
        &self,
        member: NodeId,
        HandOver { on, inputs }: &HandOver,
    ) -> Result<Vec<InputAnswer>, HeldUpCause> {
        let events = inputs.iter().map(|(_, event)| event);
        match self.sessions.hand_over(member, *on, events).await {
            Ok(InputsAnswer::Each(answers)) => Ok(answers),
            Ok(InputsAnswer::Unheard) => Err(HeldUpCause::Unheard),
            Ok(InputsAnswer::NotNow(reason)) => Err(HeldUpCause::Failed { reason }),
            Err(Unreached::Apart(_)) => Err(HeldUpCause::NotConnected),
            Err(unanswered) => Err(HeldUpCause::Failed {
                reason: unanswered.to_string(),
            }),
        }
    }

    /// Remember what holds up the inputs of the tree of `root` for `member`; none when nothing
    /// does.
    fn set_held_up(&self, member: NodeId, root: SessionId, held_up: Option<HeldUp>) {
        let mut of_member = self.lock();
        let of_member = of_member.entry(member).or_default();
        match held_up {
            Some(held_up) => of_member.insert(root, held_up),
            None => of_member.remove(&root),
        };
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<NodeId, HeldUpInputs>> {
        self.held_up.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
