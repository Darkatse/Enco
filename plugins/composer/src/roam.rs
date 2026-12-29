//! What the history says where the Session went on at another node, or was to and did not.
use crate::composer::*;
use crate::contact::to_the_minute;
use chrono_tz::Tz;
use enco_sdk::types::Failure;

/// Where the Session was and is, on the entry that says it went on at another node. Without the
/// owner's context no node is named.
pub(super) fn arrived(
    change: &HolderChange,
    session: &Session,
    timezone: Tz,
) -> Result<String, Failure> {
    match change {
        HolderChange::Roam(roam) => Ok(went(roam.as_ref(), session)),
        HolderChange::Takeover(takeover) => taken_over(takeover.as_ref(), session, timezone),
    }
}

fn went(roam: Option<&Roam>, session: &Session) -> String {
    let Some(Roam { from, to, by }) = roam else {
        return "From here on you are on another machine; paths and output above are from the one before."
            .into();
    };
    let where_it_is = format!("Up to here you were on `{from}`; from here on you are on `{to}`.");
    let root = root_name(session);
    if session.name != root {
        return format!("`{root}` went to `{to}`, and you went with it. {where_it_is}");
    }
    match by {
        Some(_) => where_it_is,
        None => format!("The owner asked you to continue on `{to}`. {where_it_is}"),
    }
}

/// That another node took the Session over from what had arrived there, who had it do so, and what
/// may be missing.
fn taken_over(
    takeover: Option<&Takeover>,
    session: &Session,
    timezone: Tz,
) -> Result<String, Failure> {
    let Some(Takeover {
        from,
        removed,
        to,
        absent_since,
    }) = takeover
    else {
        return Ok("The machine you were on could not be reached, so you carry on here, on another one, from the last thing that had arrived. You may have done more there after this point, so what looks unfinished here may be finished there. Paths and output above may be from another machine."
            .into());
    };
    let root = root_name(session);
    let is_root = session.name == root;
    let on = format!("carry on here, on `{to}`,");
    let carry_on = match (absent_since, is_root) {
        (None, true) => format!("so the owner had you {on}"),
        (None, false) => format!("so the owner had `{root}` {on} and you with it,"),
        (Some(_), true) => format!("so you {on}"),
        (Some(_), false) => format!("so `{root}` carries on here, on `{to}`, and you with it,"),
    };
    let why = match absent_since {
        _ if *removed => "is no longer in your Space".into(),
        None => "could not be reached".into(),
        Some(since) => format!(
            "lost contact with your Space at {}",
            to_the_minute(since, timezone)?
        ),
    };
    let whom = if is_root {
        "you".into()
    } else {
        format!("`{root}`")
    };
    let missing = if *removed {
        "; what that was will not arrive, and neither will files that are only there.".into()
    } else {
        format!(
            ", so what looks unfinished here may be finished there; if it comes back, {whom} will be told what. Files that are only on `{from}` are out of reach until then."
        )
    };
    Ok(format!(
        "`{from}` {why}, {carry_on} from the last thing that had arrived. You may have done more on `{from}` after this point{missing}"
    ))
}

/// What the next message is when it tells what the Session and those under it had done elsewhere.
pub(super) fn done_elsewhere(notice: &ForkNotice, node: Option<&str>) -> String {
    let (who, whose) = if notice.by_children {
        ("you and your child Sessions", "your own work and theirs")
    } else {
        ("you", "your own work")
    };
    let (place, there) = match node {
        Some(node) => (format!("`{node}`"), format!("`{node}`")),
        None => (
            "the machine you were on before".into(),
            "That machine".into(),
        ),
    };
    format!(
        "The next message is the rest of what {who} did on {place}, which had not arrived when you went on elsewhere. It is {whose}, missing from the history above. Its effects may already be in place, so check before doing any of it again. {there} was back in contact when it sent this, so what is only there may be within reach again."
    )
}

/// That the root is still where it was, and why.
pub(super) fn stayed(failed: &RoamFailed, session: &Session) -> String {
    let RoamFailed {
        from,
        to,
        by,
        failure,
    } = failed;
    let outcome = match by {
        Some(_) => format!("You did not get to `{to}`"),
        None => format!("The owner asked you to continue on `{to}`, but you did not get there"),
    };
    let reason = reason(failure, from, session);
    format!("{outcome}: {reason} You are still on `{from}`.")
}

/// What kept the root on `from`, as a sentence that goes on after a colon.
fn reason(failure: &RoamFailure, from: &str, session: &Session) -> String {
    match failure {
        RoamFailure::NotMember => "it is no longer in your Space.".into(),
        RoamFailure::NotConnected => format!("it was not connected with `{from}`."),
        RoamFailure::OutOfContact => {
            "it was itself out of contact with the rest of your Space.".into()
        }
        RoamFailure::NoReplyModel(UnusableProfile {
            session: unable,
            profile,
        }) => {
            let models =
                format!("none of the reply models of profile `{profile}` is available there now.");
            match unable.strip_prefix(session.name.as_str()) {
                Some(below) if !below.is_empty() => format!(
                    "your child Session `{}` could not work there: {models}",
                    below.trim_start_matches('/')
                ),
                _ => models,
            }
        }
        RoamFailure::CopyStopped => {
            "its copy of your history has stopped, and goes on only after Enco restarts there."
                .into()
        }
        RoamFailure::ControlPlaneOutOfReach(nodes) => format!(
            "`{from}` was not connected with {}, which {} keep track of where you are.",
            names(nodes),
            if nodes.len() == 1 { "helps" } else { "help" },
        ),
        RoamFailure::ControlPlaneStopped => {
            "Enco here has stopped keeping track of where you are, and goes on only after a restart."
                .into()
        }
        RoamFailure::NotRecorded => {
            "your Space did not record in time that you were leaving.".into()
        }
        RoamFailure::CopyIncomplete => {
            "it had not received all of your history in time. It goes on receiving it, so you can try again later."
                .into()
        }
        RoamFailure::Restarted => "Enco restarted here before you left.".into(),
    }
}

/// `nodes` as one phrase: "`a`", "`a` and `b`", or "`a`, `b` and `c`".
fn names(nodes: &[String]) -> String {
    let nodes: Vec<_> = nodes.iter().map(|node| format!("`{node}`")).collect();
    match nodes.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => nodes.concat(),
    }
}

/// The name of the root this Session is under, its own for a root.
fn root_name(session: &Session) -> &str {
    session
        .name
        .split_once('/')
        .map_or(session.name.as_str(), |(root, _)| root)
}
