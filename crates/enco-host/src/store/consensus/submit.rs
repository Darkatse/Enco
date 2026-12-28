//! How a command of this node comes to be decided, whichever node records it.
//!
//! It is handed under one identity to whoever leads, this node included, again and again until its
//! decision is in this node's own database. So the one that submits it need not know who leads,
//! nor that this changed on the way.
use super::{
    network,
    recorder::{Admission, Proposal, Recorder},
    replica::Replica,
    standing::Standing,
    wire::{Question, Submitted},
};
use crate::{
    link::Unreached,
    sqlite::Ordered,
    store::{
        Database,
        content::{Content, Contents},
        control,
    },
};
use enco_core::{CommandId, NodeId};
use enco_kernel::{ControlError, NotTaken, StoreError, SubmitError, Unavailable};
use enco_space::Command;
use std::{
    collections::{BTreeMap, BTreeSet},
    convert::Infallible,
    sync::Arc,
    time::Duration,
};
use tokio::{sync::watch, time::Instant};

/// How long this node tries to have a command decided before it gives up.
///
/// It is far longer than electing a leader anew takes, and a decision over a connection that holds.
/// Bringing the leader content it lacks has a time of its own, after which this begins anew.
pub(super) const DECISION_DEADLINE: Duration = Duration::from_secs(30);

/// How long this node waits before it hands a command, or a piece of its content, to the same
/// leader again.
///
/// One that found no answer may have arrived, so the pause lets its decision reach this node before
/// the next one is sent.
const RESEND_PAUSE: Duration = Duration::from_secs(1);

/// How long this node brings one leader content that it lacks, from its first answer that it does.
///
/// That is to outlast a connection that drops and a leader that restarts in between, which then
/// lacks anew the artifacts it had taken.
const HANDOFF_DEADLINE: Duration = Duration::from_secs(30);

/// A command that this node hands over, and what the answers so far came to.
struct Pending {
    command: CommandId,
    /// Why its decision is not known here, once a node may have taken it; none while it is certain
    /// that nothing happened.
    maybe_taken: Option<String>,
    /// The nodes that answered that their replica has stopped, each with why. They take nothing
    /// until their hosts restart.
    stopped: BTreeMap<NodeId, String>,
}

impl Pending {
    /// Whether `node` may still help to decide the command; `reached` tells whether this node is
    /// connected with it.
    ///
    /// Once a node may have taken the command, one that is not connected may come back with the
    /// decision. One that has stopped does not.
    fn counts_on(&self, node: NodeId, reached: impl Fn() -> bool) -> bool {
        !self.stopped.contains_key(&node) && (self.maybe_taken.is_some() || reached())
    }

    /// The failure of the command when it is given up now: `nothing` unless a node may have taken
    /// it.
    fn given_up(&self, nothing: impl Into<ControlError>) -> SubmitError {
        match &self.maybe_taken {
            Some(reason) => self.undecided(reason.clone()),
            None => SubmitError::Control(nothing.into()),
        }
    }

    /// The failure of the command when this node's replica has stopped, for `reason`.
    ///
    /// Whatever became of the command elsewhere, that is why this node does not hear of it.
    fn stopped_here(&self, reason: String) -> SubmitError {
        match &self.maybe_taken {
            Some(_) => self.undecided(reason),
            None => SubmitError::Control(Unavailable::Stopped { reason }.into()),
        }
    }

    /// The failure of the command, which a node may have taken, for `reason`.
    fn undecided(&self, reason: String) -> SubmitError {
        SubmitError::Control(ControlError::DecisionUnknown {
            command: self.command,
            reason,
        })
    }
}

/// What has the control plane decide this node's commands.
pub(super) struct Submitter {
    replica: Replica,
    /// Records them while this node leads.
    recorder: Arc<Recorder>,
    database: Ordered<Database>,
    /// This node's content: a registration goes on only while it holds what the registration
    /// names, and what the one that records it lacks is brought from here.
    contents: Arc<Contents>,
}

impl Submitter {
    /// What has the commands of the node of `replica`, whose store `database` and `contents` are,
    /// decided; `recorder` records them while it leads.
    pub(super) fn new(
        replica: Replica,
        recorder: Arc<Recorder>,
        database: Ordered<Database>,
        contents: Arc<Contents>,
    ) -> Self {
        Self {
            replica,
            recorder,
            database,
            contents,
        }
    }

    /// Have the control plane decide `command`.
    ///
    /// When this returns `Ok`, the database holds the command's decision, the rows it added and
    /// this node's Session rows as they follow them. A command this node has seen decided is
    /// decided: nothing is recorded or sent for it again, which is how a caller that derives a
    /// command's identity from its cause settles it after a crash.
    ///
    /// While enough voters are connected it waits for one of them to lead, for at most
    /// [`DECISION_DEADLINE`]; when no one is left to decide it, it fails at once. A failure says
    /// what is known to have happened. After [`ControlError::Unavailable`],
    /// [`ControlError::TookNothing`] and [`ControlError::Unclaimed`], nothing happened. After
    /// [`ControlError::DecisionUnknown`], the command was taken, or may have been, and no decision
    /// reached this node: it may have taken effect, or may yet. A registration naming content this
    /// node does not hold fails with [`StoreError::Artifact`] or [`StoreError::Blob`] for the first
    /// of it, and nothing is recorded or sent.
    pub(in crate::store) async fn submit(&self, command: Command) -> Result<(), SubmitError> {
        let id = command.id;
        // Subscribed before the database is read, so no decision applied after that is missed.
        let applied = self.replica.published.applied();
        let proposal = match self.recorder.admit(command).await? {
            Admission::Decided => return Ok(()),
            Admission::Lacking(lacking) => return Err(lacking.missing().into()),
            Admission::Open(proposal) => proposal,
        };
        let given_up = tokio::select! {
            biased;
            decided = self.decided_here(id, applied) => return Ok(decided?),
            given_up = self.hand_over(proposal) => given_up,
        };
        // Its decision may have been applied just before the replica stopped or the time was up,
        // and what the database holds is what counts.
        if let Ok(true) = self.holds_decision(id).await {
            return Ok(());
        }
        given_up.map(|never| match never {})
    }

    /// Whether this node's database holds the decision of the command `id`.
    async fn holds_decision(&self, id: CommandId) -> Result<bool, StoreError> {
        let decided = move |connection: &_| control::is_decided(connection, id);
        self.database.read(decided).await
    }

    /// Resolve once this node's database holds the decision of the command `id`, which it did not
    /// before `applied` was subscribed.
    async fn decided_here(
        &self,
        id: CommandId,
        mut applied: watch::Receiver<Option<u64>>,
    ) -> Result<(), StoreError> {
        while applied.changed().await.is_ok() {
            if self.holds_decision(id).await? {
                return Ok(());
            }
        }
        // A replica that has stopped applies nothing more; handing the command over ends by it.
        std::future::pending().await
    }

    /// Hand `proposal` to whoever leads until this is given up; the failure of the command then.
    ///
    /// Its decision reaches this node with the log, which ends it from outside.
    async fn hand_over(&self, proposal: Proposal) -> Result<Infallible, SubmitError> {
        let replica = &self.replica;
        let mut pending = Pending {
            command: proposal.command().id,
            maybe_taken: None,
            stopped: BTreeMap::new(),
        };
        let mut deadline = Instant::now() + DECISION_DEADLINE;
        let mut bringing: Option<(NodeId, Instant)> = None;
        // The one that was asked since the last pause. What it answered left the command undecided,
        // so until it is to be asked again it does not count as leading.
        let mut asked: Option<NodeId> = None;
        loop {
            let (leader, links) = (replica.leader(), replica.exchange.links());
            let to_ask = leader.filter(|leader| asked != Some(*leader));
            let there = |node| pending.counts_on(node, || replica.reaches(&links, node));
            match replica.standing_with(to_ask, there) {
                Standing::Stopped { reason } => return Err(pending.stopped_here(reason)),
                Standing::TooFew { missing } => {
                    let unavailable = replica.out_of_reach(&missing, &links, &pending.stopped);
                    if let Some(unavailable) = unavailable {
                        return Err(pending.given_up(unavailable));
                    }
                }
                Standing::Unled { .. } => {}
                Standing::LedBy(leader) => {
                    let answer = self.ask(leader, &proposal, deadline).await;
                    asked = Some(leader);
                    if let Some(lacking) = self.take_answer(&mut pending, leader, answer)? {
                        let until = match bringing {
                            Some((node, until)) if node == leader => until,
                            _ => Instant::now() + HANDOFF_DEADLINE,
                        };
                        bringing = Some((leader, until));
                        self.bring(&pending, leader, &proposal, &lacking, until)
                            .await?;
                        deadline = Instant::now() + DECISION_DEADLINE;
                        asked = None;
                    }
                    continue;
                }
            }
            tokio::select! {
                biased;
                reason = replica.ended() => return Err(pending.stopped_here(reason)),
                () = tokio::time::sleep_until(deadline) => {
                    return Err(pending.given_up(self.unclaimed()));
                }
                () = replica.next_leader(leader) => {}
                () = tokio::time::sleep(RESEND_PAUSE) => {
                    asked = None;
                    // Its host may have restarted since it answered that it has stopped.
                    if let Some(leader) = leader {
                        pending.stopped.remove(&leader);
                    }
                }
            }
        }
    }

    /// Take what `leader` answered, or that it did not, into `pending`; the content it lacks, when
    /// that is its answer.
    ///
    /// Fails when the answer settles that the command is given up.
    fn take_answer(
        &self,
        pending: &mut Pending,
        leader: NodeId,
        answer: Result<Submitted, Unreached>,
    ) -> Result<Option<Vec<Content>>, SubmitError> {
        let answered = |what: &str| match self.replica.exchange.member_name(leader) {
            Some(name) if leader != self.replica.node => format!("`{name}` answered: {what}"),
            _ => what.to_owned(),
        };
        match answer {
            Err(Unreached::Apart(_)) | Ok(Submitted::NotLeading) => {}
            Err(Unreached::Unanswered { reason }) => pending.maybe_taken = Some(reason),
            Ok(Submitted::Lacking { content }) => return Ok(Some(content)),
            Ok(Submitted::Decided) => pending.maybe_taken = Some(answered("it is decided")),
            Ok(Submitted::DecisionUnknown { reason }) => {
                pending.maybe_taken = Some(answered(&reason));
            }
            Ok(Submitted::Stopped { reason }) if leader == self.replica.node => {
                return Err(pending.stopped_here(reason));
            }
            Ok(Submitted::Stopped { reason }) => {
                pending.stopped.insert(leader, reason);
            }
            Ok(Submitted::Failed { reason }) => {
                return Err(if pending.maybe_taken.is_some() {
                    pending.undecided(answered(&reason))
                } else if leader == self.replica.node {
                    // A failure of this node's own store, not of the control plane.
                    StoreError::backend(reason).into()
                } else {
                    SubmitError::Control(self.took_nothing(leader, NotTaken::Failed { reason })?)
                });
            }
        }
        Ok(None)
    }

    /// Ask `leader`, which may be this node, to have the command of `proposal` decided; its answer.
    ///
    /// Once this replica has ended, another node leads or `deadline` has passed, the answer is not
    /// waited for any more: `leader` may have taken the command all the same.
    async fn ask(
        &self,
        leader: NodeId,
        proposal: &Proposal,
        deadline: Instant,
    ) -> Result<Submitted, Unreached> {
        let replica = &self.replica;
        let answer = async {
            if leader == replica.node {
                return Ok(self.recorder.record(proposal.clone()).await);
            }
            let question = Question::Submit(proposal.command().clone());
            network::ask(&replica.exchange, leader, &question).await
        };
        let reason = tokio::select! {
            biased;
            answer = answer => return answer,
            reason = replica.ended() => reason,
            () = replica.next_leader(Some(leader)) => "another node leads now".into(),
            () = tokio::time::sleep_until(deadline) => {
                format!("timed out after {}s", DECISION_DEADLINE.as_secs())
            }
        };
        Err(Unreached::Unanswered { reason })
    }

    /// Bring `leader` what it lacks of the content `proposal` names, `lacking`, until `until`.
    ///
    /// It ends early when another node leads, which may hold it. What it sends is content alone and
    /// nothing of the command, so the command is where the leader's answer left it.
    async fn bring(
        &self,
        pending: &Pending,
        leader: NodeId,
        proposal: &Proposal,
        lacking: &[Content],
        until: Instant,
    ) -> Result<(), SubmitError> {
        let command = proposal.command();
        let content = self.contents.to_bring(command, lacking).await?;
        tokio::select! {
            biased;
            reason = self.replica.ended() => Err(pending.stopped_here(reason)),
            brought = self.put_each(leader, command.id, &content) => Ok(brought?),
            () = self.replica.next_leader(Some(leader)) => Ok(()),
            () = tokio::time::sleep_until(until) => {
                let nothing = match self.replica.unavailable(&self.replica.exchange.links()) {
                    Some(unavailable) => unavailable.into(),
                    None => self.took_nothing(leader, NotTaken::Lacking)?,
                };
                Err(pending.given_up(nothing))
            }
        }
    }

    /// Have `leader` store each of `content` for the command `id`, from this node's own.
    ///
    /// Fails with [`Content::missing`] for content this node does not hold. A put that fails is
    /// tried again after each pause; the caller bounds how long this may take.
    async fn put_each(
        &self,
        leader: NodeId,
        id: CommandId,
        content: &BTreeSet<Content>,
    ) -> Result<(), StoreError> {
        for &item in content {
            let bytes = self.contents.get(item).await?;
            let exchange = &self.replica.exchange;
            while exchange.put(leader, id, item.kind, &bytes).await.is_err() {
                tokio::time::sleep(RESEND_PAUSE).await;
            }
        }
        Ok(())
    }

    /// That no node took a command in time: for the nodes this one misses now, when it misses any.
    fn unclaimed(&self) -> ControlError {
        let unavailable = self.replica.unavailable(&self.replica.exchange.links());
        unavailable.map_or(
            ControlError::Unclaimed {
                seconds: DECISION_DEADLINE.as_secs(),
            },
            ControlError::Unavailable,
        )
    }

    /// That `leader`, another node, took nothing of the command, for `cause`.
    fn took_nothing(&self, leader: NodeId, cause: NotTaken) -> Result<ControlError, StoreError> {
        let node = self.replica.exchange.member_name(leader).ok_or_else(|| {
            StoreError::backend(format!("this node has no record of {leader}, which leads"))
        })?;
        Ok(ControlError::TookNothing { node, cause })
    }
}
