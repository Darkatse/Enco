//! What is said of nodes that lost contact with the rest of the Space: the one the Session is on,
//! and what Enco writes to it of any.
use crate::composer::*;
use crate::history::instant;
use chrono_tz::Tz;
use enco_sdk::types::{Datetime, Failure};

/// Who the inputs that Enco itself writes are from.
const FROM_ENCO: &str = "This message is from Enco, not from the owner.";

/// That the node the Session is on is out of contact, until when it goes on, and what to do and
/// leave meanwhile; absent while the node is in contact.
pub(super) fn lost(input: &ComposeInput, timezone: Tz) -> Result<Option<String>, Failure> {
    let Some(LostContact { since, until }) = &input.lost_contact else {
        return Ok(None);
    };
    let (since, until) = (
        to_the_minute(since, timezone)?,
        to_the_minute(until, timezone)?,
    );
    let here = match &input.owner_context {
        Some(owner) => format!("`{}`, the node you are on,", owner.node.name),
        None => "the machine you are on".into(),
    };
    Ok(Some(format!(
        "Since {since}, {here} has been out of contact with the rest of your Space. You go on here as you are until {until}. If contact is not back by then, you stop here, and your work goes on at another node if one can take it, from the last thing that had reached it. Until contact is back, what you say may not reach the owner. Look first at what changed on this machine shortly before {since}, and hold off on what cannot be taken back or would be done twice, such as sending, paying or pushing."
    )))
}

/// That the work of the Session was cut off as it was `on` a node, which is not named without the
/// owner's context.
pub(super) fn cut_off(on: Option<&str>) -> String {
    match on {
        Some(node) => format!(
            "{FROM_ENCO} Your work on `{node}` was cut off when `{node}` lost contact with your Space, and no one has asked you for anything new. Go on with what can be done from here, or ask the owner what they would like."
        ),
        None => format!(
            "{FROM_ENCO} Your work was cut off when the machine you were on lost contact, and no one has asked you for anything new. Go on with what can be done from here."
        ),
    }
}

/// What became of a node's contact, as a notice has it, for a Session that is on the node `here`.
/// Neither node is named without the owner's context.
pub(super) fn changed(
    ContactNotice { node, change }: &ContactNotice,
    here: Option<&str>,
    timezone: Tz,
) -> Result<String, Failure> {
    let (who, it) = match node {
        Some(node) => (format!("`{node}`"), format!("`{node}`")),
        None => ("A machine in your Space".into(), "that machine".into()),
    };
    let told = match change {
        ContactChange::Gone(GoneNode { since, only_votes }) => {
            let since = to_the_minute(since, timezone)?;
            let what = if *only_votes {
                "It only votes, so no work waits on it. But the fewer voting nodes are in contact, the sooner your Space can decide nothing any more.".into()
            } else {
                format!(
                    "Decide what comes first: going on with what you were doing, finding out what is wrong with {it}, or telling the owner."
                )
            };
            format!(
                "{who} has been out of contact since {since}, and the owner may not know. {what}"
            )
        }
        ContactChange::Lost(at) => {
            let at = to_the_minute(at, timezone)?;
            let lost = match node {
                Some(node) => format!(
                    "`{node}` lost contact with the rest of your Space while you were on it"
                ),
                None => "the machine you were on lost contact with the rest of your Space".into(),
            };
            format!(
                "At {at} {lost}, and the owner may not know. The note on your node says how things stand now. If {it} is still out of contact, see whether you can bring it back."
            )
        }
        ContactChange::Back => {
            let elsewhere = here.filter(|here| node.as_deref().is_some_and(|node| node != *here));
            let elsewhere = elsewhere
                .map(|here| format!(" You are on `{here}`; whether to go to {it} is up to you."));
            format!("{who} is back in contact.{}", elsewhere.unwrap_or_default())
        }
    };
    Ok(format!("{FROM_ENCO} {told}"))
}

/// `at` in the owner's time zone, to the minute.
pub(super) fn to_the_minute(at: &Datetime, timezone: Tz) -> Result<String, Failure> {
    let local = instant(at)?.with_timezone(&timezone);
    Ok(local.format("%Y-%m-%d %H:%M").to_string())
}
