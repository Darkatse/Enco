//! `/status` renders the kernel's overview of the conversation's Session.
//!
//! A private conversation also shows this node's build and what is wrong with it, from
//! [`crate::status::NodeOverview`].
use super::{input::Asked, *};
use crate::clock::local_time;
use enco_kernel::{
    ContextUsage, NoReplyModel, Place, ReplyModel, RunOverview, RunState, SessionOverview,
};

impl Connection {
    pub(super) async fn status(
        &mut self,
        mut state: State,
        asked: Asked,
    ) -> Result<Option<String>, ChannelError> {
        let (session, notice) = match self.addressed(&mut state, &asked).await? {
            Ok(addressed) => addressed,
            Err(receipt) => return self.receipt(state, asked.key, receipt).await,
        };
        let overview = self.kernel.session_overview(session).await?;
        let (name, profile) = (&overview.session.name, &overview.session.profile);
        let title = format!("**{}** · profile {}", code(name), code(profile.as_str()));
        let mut facts = self.facts(&overview);
        let commands = self.node_overview.background_commands(session).await?;
        if !commands.is_empty() {
            facts.push(("In the background", commands.join("; ")));
        }
        let mut notes = Vec::from_iter(input_limit(&overview));
        if asked.kind.private() {
            facts.push(("Enco", self.node_overview.build()));
            notes.extend(self.node_overview.situations().await?);
        }
        let facts = facts
            .into_iter()
            .map(|(label, fact)| format!("- **{label}:** {fact}"))
            .collect::<Vec<_>>()
            .join("\n");
        let report = conversation::paragraphs([title, facts].into_iter().chain(notes));
        let receipt = conversation::with_notice(notice, report);
        self.receipt(state, asked.key, receipt).await
    }

    /// A Session as `overview` has it, each fact under its label. One that another node holds has
    /// no model and no Run to show here, and says where it is instead.
    fn facts(&self, overview: &SessionOverview) -> Vec<(&'static str, String)> {
        let (session, timezone) = (&overview.session, self.node_overview.timezone());
        let mut facts = match &overview.place {
            Place::Here(run) => {
                let reply = run.reply.as_ref().ok();
                vec![
                    ("State", state_line(&run.state, timezone)),
                    ("Model", model(run)),
                    ("Context", context_line(&overview.context, reply)),
                ]
            }
            Place::Elsewhere(elsewhere) => {
                let node = &self.node_overview;
                let absence = overview.holder_absence.as_ref();
                vec![
                    ("State", node.whereabouts(session, elsewhere, absence)),
                    ("Context", context_line(&overview.context, None)),
                ]
            }
        };
        facts.push(("Directory", code(session.working_dir.path_str())));
        if overview.children > 0 {
            let running = match &overview.place {
                Place::Here(run) => format!(", {} running", run.running_children),
                Place::Elsewhere(_) => String::new(),
            };
            facts.push(("Children", format!("{}{running}", overview.children)));
        }
        facts
    }
}

/// The model the Session's next request goes to, or why there is none.
fn model(run: &RunOverview) -> String {
    match &run.reply {
        Ok(reply) => code(&reply.model),
        Err(NoReplyModel::UnknownProfile) => "this profile is not in the configuration".into(),
        Err(NoReplyModel::Elsewhere) => {
            "no reply model of this profile is in effect on this node".into()
        }
    }
}

fn state_line(state: &RunState, timezone: Tz) -> String {
    let local = |at: &DateTime<Utc>| local_time(*at, timezone);
    match state {
        RunState::Idle { last_run: None } => "idle; no Run has ended yet".into(),
        RunState::Idle {
            last_run: Some((at, end)),
        } => format!("idle since {}; last Run {end}", local(at)),
        RunState::Running { started_at, round } => {
            format!("running since {}, Round {round}", local(started_at))
        }
        RunState::Leaving { to } => format!("leaving for {}", code(to)),
        RunState::Waiting { position } => {
            format!("waiting its turn to run (position {position})")
        }
        RunState::Halted(halt) => match &halt.by {
            Some(by) => format!("halted by {}", code(&by.name)),
            None => "halted by the owner".into(),
        },
        RunState::Stopped { reason } => format!("stopped after a failure: {reason}"),
    }
}

/// How much context the conversation uses, against the window of `reply`, the model the next
/// request goes to when this node knows it.
fn context_line(context: &ContextUsage, reply: Option<&ReplyModel>) -> String {
    let mut text = match &context.last_request {
        None => "no requests in this conversation yet".into(),
        Some(last) => {
            let input = last.usage.input_tokens;
            let mut text = match reply {
                Some(reply) => format!(
                    "{} of {} tokens in the last request ({}%)",
                    tokens(input),
                    tokens(u64::from(reply.window.get())),
                    input * 100 / u64::from(reply.window.get())
                ),
                None => format!("{} tokens in the last request", tokens(input)),
            };
            if let Some(cached) = last.usage.cached_input_tokens.filter(|_| input > 0) {
                text.push_str(&format!(", {}% cached", cached * 100 / input));
            }
            if !reply.is_some_and(|reply| reply.model == last.model) {
                text.push_str(&format!(" (on {})", code(&last.model)));
            }
            if last.compacted_since {
                text.push_str("; compacted since that request");
            }
            text
        }
    };
    if context.compaction_requested {
        text.push_str("; compaction requested for the next Run");
    }
    text
}

/// That the service accepts less input than the window configured for the next request's model
/// leaves, once it turned a request away for that.
fn input_limit(overview: &SessionOverview) -> Option<String> {
    let Place::Here(run) = &overview.place else {
        return None;
    };
    let reply = run.reply.as_ref().ok()?;
    let limit = reply.service_limit?;
    Some(format!(
        "The service behind `{endpoint}` turned a request away: it accepts at most {} input tokens, fewer than its configured {}-token window leaves for input. Lower `window_tokens` for `{endpoint}`.",
        tokens(limit),
        tokens(u64::from(reply.window.get())),
        endpoint = reply.endpoint,
    ))
}

/// A token count in thousands with one decimal, such as `61.2k`; exact below a thousand.
fn tokens(n: u64) -> String {
    if n < 1000 {
        return n.to_string();
    }
    let tenths = (n + 50) / 100;
    if tenths.is_multiple_of(10) {
        format!("{}k", tenths / 10)
    } else {
        format!("{}.{}k", tenths / 10, tenths % 10)
    }
}
