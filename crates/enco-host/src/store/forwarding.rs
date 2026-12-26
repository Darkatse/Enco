//! Forwarding the inputs this node accepted for Sessions that other nodes hold.
//!
//! An input waits in this node's Inbox until this node's copy of its Session shows it consumed.
//! Until then the node hands it to whoever holds the Session. The inputs of a tree that wait are
//! handed over together, in the order they were accepted, and those accepted meanwhile go next; no
//! tree waits for another. How far a holder has answered for them is remembered in memory alone:
//! after a restart, and to another holder, all that still wait are handed over again, and a holder
//! takes each once.
//!
//! A node that is to hold a tree gets the inputs that wait for it before it does, as any node may
//! accept them: an answer that a child gave just before the tree left is then there with it.
use super::{
    Database, StoreError,
    accept::{self, WaitingInputs},
    changes::ChangeSenders,
    exchange::{ASK_AGAIN_PAUSE, Exchange, InputAnswer, InputsAnswer},
    sessions,
};
use crate::{following::Following, link::Unreached, sqlite::Ordered};
use enco_core::{Event, NodeId, SessionId};
use enco_kernel::{HeldUp, HeldUpCause, SessionChange, SessionChanges};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// The inputs that a holder did not take the last time they were handed to it, by the root of each
/// tree.
pub(super) type HeldUpInputs = BTreeMap<SessionId, HeldUp>;

/// What hands the inputs this node accepted to the nodes that hold their Sessions.
pub(super) struct Forwarding {
    database: Ordered<Database>,
    exchange: Arc<Exchange>,
    change_senders: ChangeSenders,
    /// Changes whenever this node applied the control plane, which may change who holds a tree.
    applied: watch::Receiver<Option<u64>>,
    held_up: Mutex<BTreeMap<NodeId, HeldUpInputs>>,
}

impl Forwarding {
    /// What forwards the inputs `database` accepted, of which `change_senders` tells, over
    /// `exchange`.
    pub(super) fn new(
        database: Ordered<Database>,
        exchange: Arc<Exchange>,
        change_senders: ChangeSenders,
        applied: watch::Receiver<Option<u64>>,
    ) -> Self {
        Self {
            database,
            exchange,
            change_senders,
            applied,
            held_up: Mutex::default(),
        }
    }

    /// The inputs that wait here though they were handed to the node that holds their tree.
    pub(super) fn held_up(&self) -> HeldUpInputs {
        self.lock()
            .values()
            .flatten()
            .map(|(root, held_up)| (*root, held_up.clone()))
            .collect()
    }

    /// Hand each other member the inputs for the Sessions it holds, until the forwarding is shut
    /// down.
    pub(super) fn start(self: Arc<Self>) -> Following {
        Following::start(|stop| async move {
            let forward = |member| Arc::clone(&self).forward_to(member, stop.clone());
            self.exchange.with_each_member(&stop, forward).await;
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
        while !stop.is_cancelled() && self.exchange.member_name(member).is_some() {
            let trees = match self.to_hand_over(member, look_at, &answered).await {
                Ok(trees) => trees,
                Err(error) => {
                    tracing::error!(%error, %member, "the inputs for a member were not read");
                    let pause = tokio::time::sleep(ASK_AGAIN_PAUSE);
                    stop.run_until_cancelled(pause).await;
                    continue;
                }
            };
            for (root, inputs) in trees {
                if inputs.is_empty() {
                    self.set_held_up(member, root, None);
                } else if under_way.insert(root) {
                    hand_overs.push(self.hand_over(member, root, inputs));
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

    /// The inputs to hand `member`, by the root of each tree to `look_at`: the one Session's, or
    /// every tree for which inputs wait here.
    ///
    /// Those the member `answered` for are left out. A tree for which nothing is left, or that the
    /// member does not hold, comes with none.
    async fn to_hand_over(
        &self,
        member: NodeId,
        look_at: SessionChange,
        answered: &BTreeMap<SessionId, u64>,
    ) -> Result<Vec<(SessionId, WaitingInputs)>, StoreError> {
        let answered = answered.clone();
        let read = move |connection: &_| {
            let trees = match look_at {
                SessionChange::One(session) => vec![sessions::root_of(connection, session)?],
                SessionChange::Any => accept::waiting_trees(connection)?,
            };
            let inputs = trees.into_iter().map(|root| {
                if sessions::recorded(connection, root)?.binding.node != member {
                    return Ok((root, Vec::new()));
                }
                let after = answered.get(&root).copied();
                Ok((root, accept::waiting_inputs(connection, root, after)?))
            });
            inputs.collect()
        };
        self.database.read(read).await
    }

    /// Hand `member` the `inputs` of the tree of `root`; returns the tree with the number of the
    /// last input the member answered for.
    ///
    /// None when they are held up. This then says why in [`Forwarding::held_up`], and lasts through
    /// the pause before they are to be handed over again.
    async fn hand_over(
        &self,
        member: NodeId,
        root: SessionId,
        inputs: WaitingInputs,
    ) -> (SessionId, Option<u64>) {
        match self.try_hand_over(member, &inputs).await {
            Ok(last) => {
                self.set_held_up(member, root, None);
                (root, last)
            }
            Err(cause) => {
                let inputs = inputs.len();
                self.set_held_up(member, root, Some(HeldUp { inputs, cause }));
                tokio::time::sleep(ASK_AGAIN_PAUSE).await;
                (root, None)
            }
        }
    }

    /// Hand `member`, which holds their tree, the first of `inputs`, as many as go together;
    /// returns the number of the last of them, or what held them up.
    ///
    /// One that it refuses leaves this node's Inbox: nothing will consume it.
    async fn try_hand_over(
        &self,
        member: NodeId,
        inputs: &[(u64, Event)],
    ) -> Result<Option<u64>, HeldUpCause> {
        let answers = self.ask_to_take(member, inputs).await?;
        let mut last = None;
        for ((number, event), answer) in inputs.iter().zip(answers) {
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
            let waiting = move |connection: &_| accept::waiting_inputs(connection, root, after);
            let inputs = self.database.read(waiting).await?;
            if inputs.is_empty() {
                return Ok(());
            }
            match self.ask_to_take(member, &inputs).await {
                Ok(answers) => {
                    let answered = inputs.iter().zip(answers).next_back();
                    after = answered.map(|((number, _), _)| *number);
                }
                Err(_) => tokio::time::sleep(ASK_AGAIN_PAUSE).await,
            }
        }
    }

    /// What became of the first of `inputs` at `member`, as many as go together, or why it took
    /// none.
    async fn ask_to_take(
        &self,
        member: NodeId,
        inputs: &[(u64, Event)],
    ) -> Result<Vec<InputAnswer>, HeldUpCause> {
        let events = inputs.iter().map(|(_, event)| event);
        match self.exchange.hand_over(member, events).await {
            Ok(InputsAnswer::Each(answers)) => Ok(answers),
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
