//! What a channel or the command line shows of this node beside a Session.
//!
//! It is the node in a few lines, where a Session is that another node holds, and why what is said
//! to one waits.
use super::{
    cannot_hold, code, sentence,
    status::{connected, whereabouts},
};
use crate::{
    clock::{local_time, local_time_of_day},
    status::{
        NodeOverview,
        attention::{ExecutionSituation, execution_situations},
    },
};
use enco_core::{SessionId, SessionName, SessionRecord, Tz};
use enco_kernel::{
    Elsewhere, Halted, HeldUp, HeldUpCause, Holder, HolderAbsence, KernelError, LostContact, Place,
    Store, StoreError, Takeover, Unavailable, why_missing,
};

/// Why an input accepted on this node does not reach its Session soon.
pub struct Waiting {
    /// The node that holds the Session, this one or another.
    pub holder: Holder,
    /// What to tell whoever sent the input.
    pub note: String,
}

impl NodeOverview {
    /// The build, then one line per situation in what this node executes and in whether the control
    /// plane takes its commands, each pointing to `enco status`.
    pub(crate) async fn lines(&self) -> Result<Vec<String>, KernelError> {
        let build = format!("Enco {} ({})", self.build.version, self.build.revision);
        let execution = self.kernel.status().await?;
        let unavailable = self.store.space().unavailable();
        let situations = execution_situations(&execution, unavailable.as_ref())
            .into_iter()
            .map(|situation| format!("{}; run enco status for details.", line(&situation)));
        Ok(std::iter::once(build).chain(situations).collect())
    }

    /// Where `session` is, which another node holds, in the words of the status; `absence` is how
    /// that node is absent.
    pub(crate) fn whereabouts(
        &self,
        session: &SessionRecord,
        elsewhere: &Elsewhere,
        absence: Option<&HolderAbsence>,
    ) -> String {
        let links = self.store.space().links();
        whereabouts(session, elsewhere, absence, &links, self.timezone())
    }

    /// Why an input for `session` accepted here now does not reach it soon, for whoever sent it.
    ///
    /// None when it does: this node holds the Session and may write to it, or is connected with the
    /// node that does, or goes on with it now in place of one that is gone.
    pub async fn waiting(&self, session: SessionId) -> Result<Option<Waiting>, KernelError> {
        let session = self.recorded(session).await?;
        let Some(Elsewhere { holder, .. }) = self.store.elsewhere(session.id).await? else {
            let lost = self.store.contact().borrow().trees_wait();
            return Ok(lost.map(|lost| Waiting {
                holder: Holder {
                    name: self.store.node().name,
                    removed: false,
                },
                note: self.stands_still(&session, lost),
            }));
        };
        let absence = self.kernel.holder_absence(&session).await?;
        let note = self.why_it_waits(&session, &holder, absence.as_ref());
        Ok(note.map(|note| Waiting { holder, note }))
    }

    /// Why the owner's halt of `session`, which came to `halted` here, has not taken effect yet,
    /// for whoever asked for it; none when it has.
    pub async fn why_halt_waits(
        &self,
        session: SessionId,
        halted: &Place<Halted>,
    ) -> Result<Option<String>, KernelError> {
        let session = self.recorded(session).await?;
        let holder = match halted {
            Place::Here(halted) => {
                let lost = halted.lost_contact;
                return Ok(lost.map(|lost| self.stands_still(&session, lost)));
            }
            Place::Elsewhere(Elsewhere { holder, .. }) => holder,
        };
        let absence = self.kernel.holder_absence(&session).await?;
        let on_its_way = || {
            let (name, node) = (code(&session.name), code(&holder.name));
            match &absence {
                Some(_) => format!(
                    "{name} is on {node}, {}. It comes here now, to {}, and is halted with its children.",
                    why_absent(holder),
                    code(&self.store.node().name)
                ),
                None => format!("{name} is on {node}, which halts it and its children."),
            }
        };
        Ok(Some(
            self.why_it_waits(&session, holder, absence.as_ref())
                .unwrap_or_else(on_its_way),
        ))
    }

    /// What came of the owner's request that this node take over the tree of `root`, or what that
    /// would mean while they have yet to confirm it.
    pub fn takeover(&self, root: &SessionName, came_to: &Takeover) -> String {
        let (name, here) = (code(root), code(&self.store.node().name));
        let (holder, until, absence) = match came_to {
            Takeover::Already => return format!("{name} is already on {here}."),
            Takeover::Done => return format!("{name} is on {here} now."),
            Takeover::Unconfirmed {
                holder,
                until,
                absence,
            } => (holder, until, absence),
        };
        let timezone = self.timezone();
        let node = code(&holder.name);
        let out_of_reach = match absence {
            _ if holder.removed => "was removed from the Space".into(),
            Some(absence) => format!(
                "has been out of contact since {}",
                local_time(absence.since, timezone)
            ),
            None => "is not connected now".into(),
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
        let by_itself = absence.as_ref().map(|absence| {
            let from = if absence.gone {
                "Once".into()
            } else {
                let until = local_time_of_day(absence.until, timezone);
                format!("From {until} on, as soon as")
            };
            format!(
                " {from} there is something to do in it, it goes on by itself at a node that can take it."
            )
        });
        format!(
            "{name} is on {node}, which {out_of_reach}. {goes_on} {left_out} {fate}{}\n\nTo go ahead, run {}.",
            by_itself.unwrap_or_default(),
            code(&format!("enco takeover {root} --confirm"))
        )
    }

    /// Why an input for `session`, which `holder` holds, does not reach it now; none when it does.
    /// `absence` is how the holder is absent.
    fn why_it_waits(
        &self,
        session: &SessionRecord,
        holder: &Holder,
        absence: Option<&HolderAbsence>,
    ) -> Option<String> {
        let (name, node) = (code(&session.name), code(&holder.name));
        let here = code(&self.store.node().name);
        let on = format!("{name} is on {node}");
        if let Some(absence) = absence {
            let root = session.name.segments().next().unwrap_or_default();
            let take_over = code(&format!("enco takeover {root}"));
            let on = format!("{on}, {}. This waits here.", why_absent(holder));
            if let Some(obstacle) = &absence.obstacle {
                return Some(format!(
                    "{on} {here} cannot go on with it: {}. Take it over on another node with {take_over}.",
                    cannot_hold(obstacle, "there")
                ));
            }
            if absence.holder.gone {
                return None;
            }
            let until = local_time_of_day(absence.holder.until, self.timezone());
            let from = if holder.removed {
                format!("From {until} on")
            } else {
                format!("If {node} is not back by {until}")
            };
            return Some(format!(
                "{on} {from}, {name} goes on here, on {here}, by itself. To have it go on here now, run {take_over}."
            ));
        }
        if holder.removed {
            return Some(format!(
                "{on}, which was removed from the Space. This waits here until a node goes on with it."
            ));
        }
        if connected(session, &self.store.space().links()) {
            return None;
        }
        Some(match self.store.contact().borrow().lost() {
            Some(lost) => format!(
                "{on}. {} This waits here and goes to {node} once contact is back.",
                self.lost_contact(lost)
            ),
            None => format!(
                "{on}, which is not connected now. This waits here and goes to {node} once it is."
            ),
        })
    }

    /// Why nothing goes on in `session`, which this node holds and has `lost` contact for too long
    /// to write to.
    fn stands_still(&self, session: &SessionRecord, lost: LostContact) -> String {
        format!(
            "{} is on {}. {} This waits until contact is back.",
            code(&session.name),
            code(&self.store.node().name),
            self.lost_contact(lost)
        )
    }

    /// That this node has `lost` contact, since when, and which nodes it misses.
    fn lost_contact(&self, lost: LostContact) -> String {
        let since = local_time(lost.since, self.timezone());
        let missing = match self.store.space().unavailable() {
            Some(Unavailable::OutOfReach { missing }) => {
                format!(" {}", sentence(&why_missing(&missing)))
            }
            Some(Unavailable::Stopped { .. }) | None => String::new(),
        };
        format!(
            "This node has been out of contact with the rest of the Space since {since}.{missing}"
        )
    }

    /// The timezone of the configuration this node runs, in which the owner reads times.
    pub(crate) fn timezone(&self) -> Tz {
        self.kernel.registry().view().config.kernel.timezone
    }

    async fn recorded(&self, session: SessionId) -> Result<SessionRecord, StoreError> {
        let recorded = self.store.session(session).await?;
        recorded.ok_or(StoreError::UnknownSession(session))
    }
}

/// Why `holder` is absent, as what follows its name.
fn why_absent(holder: &Holder) -> &'static str {
    if holder.removed {
        "which was removed from the Space"
    } else {
        "which is out of contact"
    }
}

/// One situation of what the node executes as a clause, without what to do about it.
fn line(situation: &ExecutionSituation<'_>) -> String {
    match situation {
        ExecutionSituation::SafeMode => "Safe mode is on".into(),
        ExecutionSituation::ControlPlaneUnavailable { unavailable, .. } => match unavailable {
            Unavailable::Stopped { reason } => format!("The control plane stopped: {reason}"),
            Unavailable::OutOfReach { .. } => super::capitalized(&unavailable.to_string()),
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
            ..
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
        ExecutionSituation::CannotGoOn {
            root,
            holder,
            obstacle,
        } => format!(
            "This node cannot go on with Session {root} in place of {holder}: {}",
            cannot_hold(obstacle, "here")
        ),
    }
}
