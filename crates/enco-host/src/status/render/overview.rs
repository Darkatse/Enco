//! What a channel or the command line shows of this node beside a Session: the node in a few lines,
//! and where a Session is that another node holds.
use super::{
    code,
    status::{connected, whereabouts},
};
use crate::{
    clock::local_time,
    status::{
        NodeOverview,
        attention::{ExecutionSituation, execution_situations},
    },
};
use enco_core::{SessionId, SessionName, SessionRecord, Tz};
use enco_kernel::{
    Elsewhere, HeldUp, HeldUpCause, Holder, KernelError, Store, StoreError, Takeover, Unavailable,
};

/// Why an input accepted on this node does not reach its Session soon.
pub struct Waiting {
    /// The other node, which holds the Session: it is not connected with this one, or was removed
    /// from the Space.
    pub holder: Holder,
    /// What to tell whoever sent the input.
    pub note: String,
}

impl NodeOverview {
    /// The build, then one line per situation in `execution` and in whether the control plane
    /// takes this node's commands, each pointing to `enco status`.
    ///
    /// Fails only for a fault of the store: a node that neither leads nor knows which member does.
    pub(crate) fn lines(
        &self,
        execution: &enco_kernel::Status,
    ) -> Result<Vec<String>, enco_kernel::StoreError> {
        let build = format!("Enco {} ({})", self.build.version, self.build.revision);
        let unavailable = self.store.space().unavailable()?;
        let situations = execution_situations(execution, unavailable.as_ref())
            .into_iter()
            .map(|situation| format!("{}; run enco status for details.", line(&situation)));
        Ok(std::iter::once(build).chain(situations).collect())
    }

    /// Where `session` is, which another node holds, in the words of the status.
    pub(crate) fn whereabouts(
        &self,
        session: &SessionRecord,
        elsewhere: &Elsewhere,
        timezone: Tz,
    ) -> String {
        whereabouts(session, elsewhere, &self.store.space().links(), timezone)
    }

    /// Why an input for `session` accepted here now does not reach it soon, for whoever sent it.
    ///
    /// None when this node holds the Session, or is connected with the node that does.
    pub async fn waiting(&self, session: SessionId) -> Result<Option<Waiting>, KernelError> {
        let Some(Elsewhere { holder, .. }) = self.store.elsewhere(session).await? else {
            return Ok(None);
        };
        let session = self.recorded(session).await?;
        let note = self.why_it_waits(&session, &holder);
        Ok(note.map(|note| Waiting { holder, note }))
    }

    /// What becomes of the halt of `session`, which `holder`, another node, holds, for whoever
    /// asked for it here.
    pub async fn halted_elsewhere(
        &self,
        session: SessionId,
        holder: &Holder,
    ) -> Result<String, KernelError> {
        let session = self.recorded(session).await?;
        let on_its_way = || {
            format!(
                "{} is on {}, which halts it and its children.",
                code(&session.name),
                code(&holder.name)
            )
        };
        Ok(self
            .why_it_waits(&session, holder)
            .unwrap_or_else(on_its_way))
    }

    /// What came of the owner's request that this node take over the tree of `root`, or what that
    /// would mean while they have yet to confirm it.
    pub fn takeover(&self, root: &SessionName, came_to: &Takeover, timezone: Tz) -> String {
        let (name, here) = (code(root), code(&self.store.node().name));
        let (holder, until) = match came_to {
            Takeover::Already => return format!("{name} is already on {here}."),
            Takeover::Done => return format!("{name} is on {here} now."),
            Takeover::Unconfirmed { holder, until } => (holder, until),
        };
        let node = code(&holder.name);
        let out_of_reach = if holder.removed {
            "was removed from the Space"
        } else {
            "is not connected now"
        };
        let (goes_on, left_out) = match until {
            Some(until) => (
                format!(
                    "The copy here ends at {}. If you take it over, {name} carries on here, on {here}, from there.",
                    local_time(*until, timezone)
                ),
                format!("What it did on {node} after that"),
            ),
            None => (
                format!(
                    "Nothing of it is here yet. If you take it over, {name} starts here, on {here}, with an empty history."
                ),
                format!("What it did on {node}"),
            ),
        };
        let fate = if holder.removed {
            "is lost.".into()
        } else {
            format!(
                "is not here. If {node} is still running it, it stops once it is back, and {name} is told what it did there."
            )
        };
        format!(
            "{name} is on {node}, which {out_of_reach}. {goes_on} {left_out} {fate}\n\nTo go ahead, run {}.",
            code(&format!("enco takeover {root} --confirm"))
        )
    }

    /// Why an input for `session`, which `holder` holds, does not reach it now; none when the two
    /// nodes are connected.
    fn why_it_waits(&self, session: &SessionRecord, holder: &Holder) -> Option<String> {
        let (name, node) = (code(&session.name), code(&holder.name));
        if holder.removed {
            let root: String = session.name.segments().take(1).collect();
            return Some(format!(
                "{name} is on {node}, which was removed from the Space, so no node takes this. Take it over with {} on the node where it is to go on, or archive {} to use the name again.",
                code(&format!("enco takeover {root}")),
                code(&root)
            ));
        }
        (!connected(session, &self.store.space().links())).then(|| {
            format!(
                "{name} is on {node}, which is not connected now. This waits here and goes to {node} once it is."
            )
        })
    }

    async fn recorded(&self, session: SessionId) -> Result<SessionRecord, StoreError> {
        let recorded = self.store.session(session).await?;
        recorded.ok_or(StoreError::UnknownSession(session))
    }
}

/// One situation of what the node executes as a clause, without what to do about it.
fn line(situation: &ExecutionSituation<'_>) -> String {
    match situation {
        ExecutionSituation::SafeMode => "Safe mode is on".into(),
        ExecutionSituation::ControlPlaneUnavailable { unavailable, .. } => match unavailable {
            Unavailable::Stopped { reason } => format!("The control plane stopped: {reason}"),
            Unavailable::Unreached { leader } => format!(
                "The control plane is out of reach: this node is not connected with {leader}, which leads it"
            ),
            Unavailable::SpaceVersion {
                leader,
                ours,
                theirs,
            } => format!(
                "The control plane is out of reach: {leader} speaks Space version {theirs}, and this node speaks {ours}"
            ),
        },
        ExecutionSituation::SchedulerStopped { reason } => {
            format!("The Scheduler stopped: {reason}")
        }
        ExecutionSituation::SessionStopped { name, reason } => {
            format!("Session {name} stopped: {reason}")
        }
        ExecutionSituation::CopyStopped {
            root,
            holder,
            reason,
        } => format!("The copy here of Session {root}, which is on {holder}, stopped: {reason}"),
        ExecutionSituation::InputsHeldUp {
            root,
            holder,
            held_up: HeldUp { inputs, cause },
        } => match cause {
            HeldUpCause::NotConnected => format!(
                "Inputs waiting for Session {root}: {inputs}; it is on {holder}, not connected"
            ),
            HeldUpCause::Unheard => format!(
                "Inputs waiting for Session {root}: {inputs}; it is on {holder}, and nothing it did there has arrived here yet"
            ),
            HeldUpCause::Failed { reason } => format!(
                "Inputs waiting for Session {root}: {inputs}; it is on {holder}, which has not taken them: {reason}"
            ),
        },
    }
}
