//! `/status` renders the kernel's overview of the conversation's Session.
//!
//! A private conversation also shows this node's lines, from [`crate::status::NodeOverview`].
use super::*;
use crate::clock::local_time;
use enco_kernel::{
    ContextUsage, NoReplyModel, Place, ReplyModel, RunOverview, RunState, SessionOverview,
};

impl Connection {
    pub(super) async fn status(
        &mut self,
        mut state: State,
        key: String,
        target: &str,
        kind: &transport::ConversationKind,
    ) -> Result<Option<String>, ChannelError> {
        let (session, notice) = match self.addressed(&mut state, target, kind).await? {
            Ok(addressed) => addressed,
            Err(receipt) => return self.receipt(state, key, receipt).await,
        };
        let overview = self.kernel.session_overview(session).await?;
        let node = self.kernel.status().await?;
        let mut lines = self.session_lines(&overview, node.timezone);
        if kind.private() {
            lines.extend(self.node_overview.lines(&node).map_err(KernelError::from)?);
        }
        let receipt = conversation::with_notice(notice, &lines.join("\n"));
        self.receipt(state, key, receipt).await
    }

    /// A Session as `overview` has it. One that another node holds has no model and no Run to show
    /// here, and says where it is instead.
    fn session_lines(&self, overview: &SessionOverview, timezone: Tz) -> Vec<String> {
        let session = &overview.session;
        let named = format!("{} · profile {}", session.name, session.profile);
        let mut dir = format!("Working directory: {}", session.working_dir.path_str());
        match overview.children {
            0 => {}
            1 => dir.push_str(" · 1 child"),
            children => dir.push_str(&format!(" · {children} children")),
        }
        match &overview.place {
            Place::Here(run) => {
                if overview.children > 0 {
                    dir.push_str(&format!(", {} running", run.running_children));
                }
                vec![
                    format!("{named} · {}", model(run)),
                    run_line(&run.state, timezone),
                    context_line(&overview.context, run.reply.as_ref().ok()),
                    dir,
                ]
            }
            Place::Elsewhere(elsewhere) => {
                let node = &self.node_overview;
                let whereabouts = node.whereabouts(session, elsewhere, timezone);
                vec![
                    format!("{named} · {whereabouts}"),
                    context_line(&overview.context, None),
                    dir,
                ]
            }
        }
    }
}

/// The model the Session's next request goes to, or why there is none.
fn model(run: &RunOverview) -> String {
    match &run.reply {
        Ok(reply) => reply.model.clone(),
        Err(NoReplyModel::UnknownProfile) => "this profile is not in the configuration".into(),
        Err(NoReplyModel::Elsewhere) => {
            "no reply model of this profile is in effect on this node".into()
        }
    }
}

fn run_line(state: &RunState, timezone: Tz) -> String {
    let local = |at: &DateTime<Utc>| local_time(*at, timezone);
    match state {
        RunState::Idle { last_run: None } => "Idle; no Run has ended yet".into(),
        RunState::Idle {
            last_run: Some((at, end)),
        } => format!(
            "Idle since {}; last Run {}",
            local(at),
            projection::run_ended(end)
        ),
        RunState::Running { started_at, round } => {
            format!("Running since {}, Round {round}", local(started_at))
        }
        RunState::Leaving { to } => format!("Leaving for {to}"),
        RunState::Waiting { position } => {
            format!("Waiting its turn to run (position {position})")
        }
        RunState::Halted(halt) => match &halt.by {
            Some(by) => format!("Halted by {}", by.name),
            None => "Halted by the owner".into(),
        },
        RunState::Stopped { reason } => format!("Stopped after a failure: {reason}"),
    }
}

/// How much context the conversation uses, against the window of `reply`, the model the next
/// request goes to when this node knows it.
fn context_line(context: &ContextUsage, reply: Option<&ReplyModel>) -> String {
    let mut text = match &context.last_request {
        None => "Context: no requests in this conversation yet".into(),
        Some(last) => {
            let input = last.usage.input_tokens;
            let mut text = match reply {
                Some(reply) => format!(
                    "Context: {} of {} tokens in the last request ({}%)",
                    tokens(input),
                    tokens(u64::from(reply.window.get())),
                    input * 100 / u64::from(reply.window.get())
                ),
                None => format!("Context: {} tokens in the last request", tokens(input)),
            };
            if let Some(cached) = last.usage.cached_input_tokens.filter(|_| input > 0) {
                text.push_str(&format!(", {}% cached", cached * 100 / input));
            }
            if !reply.is_some_and(|reply| reply.model == last.model) {
                text.push_str(&format!(" (on {})", last.model));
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
    if let Some(reply) = reply
        && let Some(limit) = reply.service_limit
    {
        text.push_str(&format!(
            "\nThe service behind `{endpoint}` turned a request away: it accepts at most {} input tokens, fewer than its configured {}-token window leaves for input. Lower `window_tokens` for `{endpoint}`.",
            tokens(limit),
            tokens(u64::from(reply.window.get())),
            endpoint = reply.endpoint,
        ));
    }
    text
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
