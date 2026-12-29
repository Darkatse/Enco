//! How work stopped before it was finished: a Run's end and a halt, as the inputs that follow tell.
use crate::composer::*;

/// How the Agent's work before an input stopped; none when it was finished.
///
/// When the Session was `taken_over` since, the history has that work as far as it had arrived, and
/// nothing here tells whether it was finished where it was done.
pub(super) fn previous_work(end: &RunEnd, taken_over: bool) -> Option<String> {
    if taken_over && matches!(end, RunEnd::Interrupted) {
        return Some("Your previous work may have gone on elsewhere after the tool results above; nothing of that has arrived here. So do not say what is still to do: say up to where you know it, and that the rest may be done by now. Some actions remain uncertain.".into());
    }
    reason(end).map(|reason| format!(
        "Your previous work {reason} before it finished. The tool results above show what you did and which actions remain uncertain."
    ))
}

/// How a Run stopped before finishing; absent when it completed.
pub(super) fn reason(end: &RunEnd) -> Option<String> {
    Some(match end {
        RunEnd::Completed => return None,
        RunEnd::Interrupted => "was interrupted".into(),
        RunEnd::Cancelled => "was cancelled".into(),
        RunEnd::Backtracked => "was stopped when the owner went back in the conversation".into(),
        RunEnd::Halted => "was halted".into(),
        RunEnd::BudgetExhausted => "reached the step limit".into(),
        RunEnd::Failed(failure) => format!("failed ({}: {})", failure.code, failure.message),
    })
}

/// Who halted which Sessions, by the full names the halt records, and the inputs it superseded.
pub(super) fn halted(Halt { root, by }: &Halt, session: &Session, unanswered: usize) -> String {
    let who = by
        .as_ref()
        .map_or_else(|| "The owner".into(), |by| format!("`{by}`"));
    let what = if *root == session.name {
        "this Session and its children".into()
    } else {
        format!("`{root}` and its children, including this Session")
    };
    let mut text = format!("{who} halted {what}.");
    match unanswered {
        0 => {}
        1 => text.push_str(" The last message above was not answered."),
        count => text.push_str(&format!(
            " The last {count} messages above were not answered."
        )),
    }
    text
}
