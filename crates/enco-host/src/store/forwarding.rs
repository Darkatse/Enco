//! Forwarding the inputs this node accepted for Sessions that other nodes hold.
//!
//! An input waits in this node's Inbox until this node's copy of its Session shows it consumed.
//! Until then the node hands it to whoever holds the Session. The inputs of a tree that wait are
//! handed over together, in the order they were accepted, and those accepted meanwhile go next; no
//! tree waits for another. Which inputs a holder took is remembered here alone: after a restart,
//! and to another holder, they are handed over again, and who has them already takes them once.
use super::{
    Database, StoreError, accept,
    changes::ChangeSenders,
    exchange::{ASK_AGAIN_PAUSE, Exchange, InputAnswer, InputsAnswer},
};
use crate::{following::Following, link::Unreached, sqlite::Ordered};
use enco_core::{Event, EventId, NodeId, SessionId};
use enco_kernel::{HeldUp, HeldUpCause, SessionChanges};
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
        // Listened to before the Inbox is read, so no input accepted after that is missed.
        let mut accepted = SessionChanges::of(&self.change_senders.inbox);
        let mut applied = self.applied.clone();
        let mut taken = BTreeSet::new();
        let mut under_way = BTreeSet::new();
        let mut hand_overs = FuturesUnordered::new();
        while !stop.is_cancelled() && self.exchange.member_name(member).is_some() {
            applied.mark_unchanged();
            let read = match self.waiting_for(member, &mut taken).await {
                Ok(trees) => {
                    for (root, inputs) in trees {
                        if under_way.insert(root) {
                            hand_overs.push(self.hand_tree(member, root, inputs));
                        }
                    }
                    true
                }
                Err(error) => {
                    tracing::error!(%error, %member, "the inputs for a member were not read");
                    false
                }
            };
            tokio::select! {
                Some((root, handed)) = hand_overs.next() => {
                    under_way.remove(&root);
                    taken.extend(handed);
                }
                _ = accepted.next() => {}
                Ok(()) = applied.changed() => {}
                () = tokio::time::sleep(ASK_AGAIN_PAUSE), if !read => {}
                () = stop.cancelled() => {}
            }
        }
        self.lock().remove(&member);
    }

    /// The inputs that wait here for `member` and are not among `taken`, those it took before, by the
    /// root of each tree.
    ///
    /// `taken` and what is held up keep only what still waits.
    async fn waiting_for(
        &self,
        member: NodeId,
        taken: &mut BTreeSet<EventId>,
    ) -> Result<BTreeMap<SessionId, Vec<Event>>, StoreError> {
        let waiting = move |connection: &_| accept::waiting_for(connection, member);
        let waiting = self.database.read(waiting).await?;
        let still_waits: BTreeSet<_> = waiting.iter().map(|(_, event)| event.id).collect();
        taken.retain(|event| still_waits.contains(event));
        let mut trees: BTreeMap<SessionId, Vec<Event>> = BTreeMap::new();
        for (root, event) in waiting {
            if !taken.contains(&event.id) {
                trees.entry(root).or_default().push(event);
            }
        }
        if let Some(held_up) = self.lock().get_mut(&member) {
            held_up.retain(|root, _| trees.contains_key(root));
        }
        Ok(trees)
    }

    /// Hand `member` the `inputs` of the tree of `root`; returns the tree with those it took.
    ///
    /// When they are held up, this says why in [`Forwarding::held_up`], and lasts through the pause
    /// before they are to be handed over again.
    async fn hand_tree(
        &self,
        member: NodeId,
        root: SessionId,
        inputs: Vec<Event>,
    ) -> (SessionId, Vec<EventId>) {
        match self.hand_over(member, &inputs).await {
            Ok(taken) => {
                self.lock().entry(member).or_default().remove(&root);
                (root, taken)
            }
            Err(cause) => {
                let inputs = inputs.len();
                let held_up = HeldUp { inputs, cause };
                self.lock().entry(member).or_default().insert(root, held_up);
                tokio::time::sleep(ASK_AGAIN_PAUSE).await;
                (root, Vec::new())
            }
        }
    }

    /// Hand `member` the first of `inputs`, as many as go together; returns those it took, or what
    /// held them up.
    ///
    /// One that it refuses for good leaves this node's Inbox: nothing will consume it.
    async fn hand_over(
        &self,
        member: NodeId,
        inputs: &[Event],
    ) -> Result<Vec<EventId>, HeldUpCause> {
        let failed = |reason| HeldUpCause::Failed { reason };
        let answers = match self.exchange.hand_over(member, inputs).await {
            Ok(InputsAnswer::Each(answers)) => answers,
            Ok(InputsAnswer::NotNow(reason)) => return Err(failed(reason)),
            Err(Unreached::Apart(_)) => return Err(HeldUpCause::NotConnected),
            Err(unanswered) => return Err(failed(unanswered.to_string())),
        };
        let mut taken = Vec::new();
        for (input, answer) in inputs.iter().zip(answers) {
            let id = input.id;
            match answer {
                InputAnswer::Taken => taken.push(id),
                InputAnswer::Refused => {
                    let remove =
                        move |database: &mut Database| accept::remove(&database.connection, id);
                    let removed = self.database.write(remove).await;
                    removed.map_err(|error| failed(error.to_string()))?;
                }
            }
        }
        Ok(taken)
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<NodeId, HeldUpInputs>> {
        self.held_up.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
