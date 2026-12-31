//! What a node had done in a tree that another node took over without it, told to the root.
//!
//! The root is told of it as of its own work: a list with one thing on a line, in the order they
//! happened, a part for each Session. It names what a Session took in, what it said, what the owner
//! had it do, and each call with what that came to, and where when another node ran it. The entries
//! themselves go along as they were recorded.
use crate::{
    limits::{FORK_TEXT_BYTES, FORK_WORDS_CHARS},
    phrase::{one_line, required_arguments},
};
use enco_core::*;
use std::collections::HashMap;

/// The most characters that one argument of a call takes on its line.
const ARGUMENT_CHARS: usize = 60;

/// One Session's part of a fork, as the node that did it still has it.
#[derive(Debug, Clone)]
pub struct ForkPart {
    /// The Session whose part it is, by its name there.
    pub session: SessionName,
    /// Whether it was created in that part, and so does not exist where the tree went on.
    pub created: bool,
    /// Whether the owner archived it in that part.
    pub archived: bool,
    /// The entries of the Round in which the part starts, up to there.
    ///
    /// They are no part of the fork, but a call that started among them may have come to its result
    /// in it.
    pub round: Vec<Entry>,
    /// Its entries in the fork, in order.
    pub entries: Vec<Entry>,
}

/// What the root is told of a fork: of `parts`, its own first, and of the `unread` inputs; none
/// when there is nothing to tell.
///
/// `unread` holds what no Session had taken yet, with the Session each is for. `plans` are those
/// that the entries name, by which a call is told with the arguments its tool requires. All of it
/// is in `record`, whose items can be read at `path`.
pub fn fork_notice(
    parts: &[ForkPart],
    unread: &[(SessionName, Event)],
    plans: &HashMap<ContentHash, ContextPlan>,
    record: ForkRecord,
    path: &str,
) -> Option<ForkNotice> {
    let mut sections = Vec::new();
    let mut by_children = false;
    for part in parts {
        let who = Who::in_own_part(&part.session);
        let things = things(part, &who, plans);
        by_children |= !who.is_root() && !things.is_empty();
        sections.push((heading(part), things));
    }
    let left = unread
        .iter()
        .filter_map(|(session, event)| taken(event, &Who::by_name(session)));
    sections.push((Some("Still unread there:".into()), left.collect()));
    sections.retain(|(_, things)| !things.is_empty());
    (!sections.is_empty()).then(|| ForkNotice {
        text: written(sections, path),
        by_children,
        record,
    })
}

/// The `sections`, each under its heading, with as many of the last things as fit; the others are
/// only in the file at `path`.
fn written(sections: Vec<(Option<String>, Vec<String>)>, path: &str) -> String {
    let things = sections.iter().flat_map(|(_, things)| things).rev();
    let sizes = things.scan(0, |total, thing| {
        *total += thing.len();
        Some(*total)
    });
    let fitting = sizes.take_while(|total| *total <= FORK_TEXT_BYTES).count();
    let all: usize = sections.iter().map(|(_, things)| things.len()).sum();
    let mut to_skip = all - fitting;
    let mut paragraphs = Vec::new();
    match to_skip {
        0 => {}
        1 => paragraphs.push("The first thing is only in the file named at the end.".into()),
        count => paragraphs.push(format!(
            "The first {count} things are only in the file named at the end."
        )),
    }
    for (heading, things) in sections {
        let skipped = to_skip.min(things.len());
        to_skip -= skipped;
        let things = &things[skipped..];
        if things.is_empty() {
            continue;
        }
        paragraphs.push(match heading {
            Some(heading) => format!("{heading}\n- {}", things.join("\n- ")),
            None => things.join("\n"),
        });
    }
    paragraphs.push(format!("All of it as it was recorded: {path}"));
    paragraphs.join("\n\n")
}

/// What stands above the part of a child; none for the root's own.
fn heading(part: &ForkPart) -> Option<String> {
    let child = below_root(&part.session)?;
    let created = match (part.created, child.contains('/')) {
        (true, false) => ", which you created there and which does not exist any more",
        (true, true) => ", which was created there and does not exist any more",
        (false, _) => "",
    };
    Some(format!("Your child Session `{child}`{created}:"))
}

/// The name of a child as its root calls it; none for a root.
fn below_root(session: &SessionName) -> Option<&str> {
    session.split_once('/').map(|(_, child)| child)
}

/// How a Session is spoken of to its root.
struct Who {
    /// The parent, as the one who does something; none for the root itself.
    parent: Option<String>,
    /// As the one who does something, at the start of a sentence.
    subject: String,
    object: String,
    possessive: &'static str,
}

impl Who {
    /// In the part that is about `session` alone.
    fn in_own_part(session: &SessionName) -> Self {
        let who = Self::by_name(session);
        if who.is_root() {
            return who;
        }
        Self {
            subject: "It".into(),
            object: "it".into(),
            ..who
        }
    }

    /// Among other Sessions.
    fn by_name(session: &SessionName) -> Self {
        let Some(child) = below_root(session) else {
            return Self {
                parent: None,
                subject: "You".into(),
                object: "you".into(),
                possessive: "your",
            };
        };
        let parent = child.rsplit_once('/');
        let parent = parent.map_or("You".into(), |(parent, _)| format!("`{parent}`"));
        Self {
            parent: Some(parent),
            subject: format!("`{child}`"),
            object: format!("`{child}`"),
            possessive: "its",
        }
    }

    fn is_root(&self) -> bool {
        self.parent.is_none()
    }
}

/// A call that a reply asked for.
struct Call<'a> {
    call: &'a ToolCall,
    /// The plan that disclosed its tool.
    plan: Option<&'a ContextPlan>,
    /// Who ran it; none until it started.
    executor: Option<&'a Executor>,
    /// Its place among the things told; none until it is one of them.
    told_at: Option<usize>,
}

/// What `part` tells of, each a sentence or a call with its outcome.
fn things(part: &ForkPart, who: &Who, plans: &HashMap<ContentHash, ContextPlan>) -> Vec<String> {
    let mut things: Vec<String> = Vec::new();
    let mut plan = None;
    let mut reply = String::new();
    let mut calls: HashMap<CallId, Call<'_>> = HashMap::new();
    let before = part.round.iter().map(|entry| (entry, false));
    let in_fork = part.entries.iter().map(|entry| (entry, true));
    for (entry, is_told) in before.chain(in_fork) {
        match &entry.body {
            EntryBody::EventConsumed { event } if is_told => things.extend(taken(event, who)),
            EntryBody::AttemptStarted { plan: named, .. } => plan = plans.get(named),
            EntryBody::AttemptSettled {
                result: AttemptResult::Completed { message, .. },
                ..
            } => {
                reply = message.joined_text();
                calls.extend(message.tool_calls().map(|call| {
                    let asked = Call {
                        call,
                        plan,
                        executor: None,
                        told_at: None,
                    };
                    (call.id, asked)
                }));
            }
            EntryBody::ToolCallStarted { call, executor, .. } => {
                let Some(call) = calls.get_mut(call) else {
                    continue;
                };
                call.executor = Some(executor);
                if is_told {
                    call.told_at = Some(things.len());
                    things.push(call.told(who, "outcome unknown"));
                }
            }
            EntryBody::ToolCallSettled { call, result, .. } if is_told => {
                let call = calls.get(call).filter(|call| call.executor.is_some());
                let Some((call, outcome)) = call.zip(own_outcome(result)) else {
                    continue;
                };
                let told = call.told(who, &outcome);
                match call.told_at {
                    Some(at) => things[at] = told,
                    None => things.push(told),
                }
            }
            EntryBody::RoundEnded {
                end: RoundEnd::Replied,
                ..
            } if is_told => things.push(format!("{} replied: {}", who.subject, quoted(&reply))),
            _ => {}
        }
    }
    if part.archived {
        things.push(format!("The owner archived {}.", who.object));
    }
    things
}

impl Call<'_> {
    /// The call, with what it came to.
    fn told(&self, who: &Who, outcome: &str) -> String {
        let name = &self.call.name;
        let arguments = match (self.plan, Arguments::parse(&self.call.arguments)) {
            (Some(plan), Arguments::Object(arguments)) => {
                let given = required_arguments(plan, name, &arguments).into_iter();
                let given =
                    given.map(|argument| format!("`{}`", one_line([&*argument], ARGUMENT_CHARS)));
                given.collect::<Vec<_>>().join(", ")
            }
            _ => String::new(),
        };
        let arguments = if arguments.is_empty() {
            arguments
        } else {
            format!(" ({arguments})")
        };
        let place = match self.executor {
            Some(Executor::Remote { node }) => format!(" on `{}`", node.name),
            Some(Executor::Local { .. }) | None => String::new(),
        };
        let subject = &who.subject;
        format!("{subject} ran `{name}`{arguments}{place}: {outcome}")
    }
}

/// What a call came to; none when its settlement only says that it was cut off, which the Log says
/// where the tree went on as well.
fn own_outcome(result: &StoredOutcome) -> Option<String> {
    match &result.outcome {
        Settlement::Ok if result.background.is_some() => Some("still running then".into()),
        Settlement::Ok => Some("ok".into()),
        Settlement::Failed { failure } | Settlement::Unknown { failure }
            if [code::INTERRUPTED, code::NOT_DISPATCHED].contains(&failure.code.as_str()) =>
        {
            None
        }
        Settlement::Failed { failure } => Some(format!(
            "failed: {}",
            one_line([failure.message.as_str()], FORK_WORDS_CHARS)
        )),
        Settlement::Unknown { .. } => Some("outcome unknown".into()),
    }
}

/// `event` as `who` took it, or was to; none for what another line says already.
///
/// Such is a halt that a call asked for, or that came along with that of a Session above.
fn taken(event: &Event, who: &Who) -> Option<String> {
    let is_root = who.is_root();
    let Who {
        object, possessive, ..
    } = who;
    let to = if is_root {
        String::new()
    } else {
        format!(" to {object}")
    };
    let sender = || sender(event, who);
    Some(match &event.body {
        EventBody::UserMessage {
            text, attachments, ..
        } => {
            let files = attachments.iter().map(|attachment| match attachment {
                Attachment::Image(_) => "an image".into(),
                Attachment::File(file) => format!("`{}`", file.name),
            });
            let files = files.collect::<Vec<_>>().join(", ");
            let with = if files.is_empty() {
                files
            } else {
                format!(", with {files}")
            };
            format!("{} wrote{to}: {}{with}", sender(), quoted(text))
        }
        EventBody::SessionMessage(message) => {
            let to = if is_root { " to you" } else { &to };
            format!("{} wrote{to}: {}", sender(), quoted(&message.text))
        }
        EventBody::ChildRunEnded { .. } => format!("{} stopped before finishing.", sender()),
        EventBody::Reminder { text, .. } => format!(
            "A reminder that {} set came due: {}",
            if is_root { "you had" } else { "it had" },
            quoted(text)
        ),
        EventBody::PluginRolledBack { text, .. } => {
            format!("The plugin registry told {object}: {}", quoted(text))
        }
        EventBody::Fork(notice) => format!(
            "You were told what else you had done elsewhere, which is not in your history either:\n  {}",
            notice.text.replace('\n', "\n  ")
        ),
        // The root may be without the owner's context, and is to know no node by its name then.
        EventBody::WorkCutOff { .. } => {
            format!("Enco told {object} that {possessive} work had been cut off.")
        }
        EventBody::Contact(ContactNotice { change, .. }) => format!(
            "Enco told {object} that a node {}.",
            match change {
                ContactChange::Gone { .. } | ContactChange::Lost { .. } => "had lost contact",
                ContactChange::Back => "was back in contact",
            }
        ),
        EventBody::BackgroundCommandEnded(BackgroundCommandEnded { command, end, .. }) => {
            let command = one_line([command.line.as_str()], FORK_WORDS_CHARS);
            format!("Enco told {object} that {possessive} command `{command}` {end}.")
        }
        EventBody::Backtrack { to: Some(_) } => {
            format!("The owner went back in {possessive} conversation.")
        }
        EventBody::Backtrack { to: None } => {
            format!("The owner started {possessive} conversation over.")
        }
        EventBody::Compact => {
            format!("The owner asked for {possessive} conversation to be compacted.")
        }
        EventBody::Halt(Halt { root, by: None }) if root.id == event.session => {
            format!("The owner halted {object} and {possessive} child Sessions.")
        }
        EventBody::Halt(..) => return None,
        EventBody::SetProfile { profile } => {
            format!("The owner set {possessive} profile to `{profile}`.")
        }
        EventBody::SetWorkingDir { working_dir } => format!(
            "The owner set {possessive} working directory to `{}`.",
            working_dir.path_str()
        ),
        EventBody::CancelSchedule { .. } => {
            format!("The owner cancelled one of {possessive} schedules.")
        }
        EventBody::Roam { .. } => format!("The owner asked {object} to go to another node."),
    })
}

/// Who wrote the words of `event`, which `who` took.
fn sender(event: &Event, who: &Who) -> String {
    match &event.source {
        EventSource::Child(child) => {
            let child = below_root(&child.name).unwrap_or(&child.name);
            format!("`{child}`")
        }
        // The root has none, so nothing comes to it from one.
        EventSource::Parent => who.parent.clone().unwrap_or_default(),
        EventSource::Channel {
            owner: false,
            sender,
            sender_name,
            ..
        } => format!(
            "`{}`, a member of a group chat,",
            sender_name.as_ref().unwrap_or(sender)
        ),
        EventSource::Cli
        | EventSource::Channel { .. }
        | EventSource::Enco
        | EventSource::Scheduler
        | EventSource::Registry
        | EventSource::ControlPlane
        | EventSource::FormerHolder(..) => "The owner".into(),
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", one_line([text], FORK_WORDS_CHARS))
}

#[cfg(test)]
mod tests;
