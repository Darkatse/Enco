//! The note on a command that went on in the background and has ended.
use crate::{composer::*, contact::to_the_minute, history::instant};
use chrono::TimeDelta;
use chrono_tz::Tz;
use enco_sdk::types::{Datetime, Failure};

/// Says how the command ended and where its output is. The last part of that output is the message
/// after this note.
///
/// The input came at `received_at`, which is when the command ended unless it was cut off.
pub(super) fn ended(
    ended: &BackgroundCommandEnded,
    received_at: &Datetime,
    timezone: Tz,
) -> Result<String, Failure> {
    let BackgroundCommandEnded {
        command,
        node,
        started_at,
        end,
        output_file,
        output,
    } = ended;
    let on_node = node
        .as_ref()
        .map_or_else(String::new, |node| format!(" on `{node}`"));
    let lasted = span(instant(received_at)? - instant(started_at)?);
    let came_to = match end {
        BackgroundCommandEnd::Exited(Some(code)) => {
            format!("ended with exit code {code} after {lasted}.")
        }
        BackgroundCommandEnd::Exited(None) => {
            format!("ended after {lasted} without an exit code: something killed it.")
        }
        BackgroundCommandEnd::Stopped => format!("was stopped after {lasted}, as you asked."),
        BackgroundCommandEnd::CutOff => format!(
            "was cut off: Enco stopped{on_node} while it ran. What it had done stays done, and nothing says how far it came; it may even have gone on by itself. Look before you run it again. If it is what stopped Enco, do not run it the same way again."
        ),
    };
    let mut text = format!(
        "Your command `{command}`, which you started at {}{on_node}, {came_to} Its output is in `{output_file}`{on_node}.",
        to_the_minute(started_at, timezone)?
    );
    text.push_str(match (output.is_empty(), end) {
        (false, _) => " The next message is the last part of it, not something the owner wrote.",
        // Its file may be gone, so this need not mean that it wrote nothing.
        (true, BackgroundCommandEnd::CutOff) => "",
        (true, _) => " It wrote nothing.",
    });
    Ok(text)
}

/// `time` in the largest unit that still says something of it.
fn span(time: TimeDelta) -> String {
    let (count, unit) = match time.num_seconds().max(0) {
        seconds @ ..120 => (seconds, "seconds"),
        seconds @ 120..7200 => (seconds / 60, "minutes"),
        seconds @ 7200..172_800 => (seconds / 3600, "hours"),
        seconds => (seconds / 86400, "days"),
    };
    format!("{count} {unit}")
}
