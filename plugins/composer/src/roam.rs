//! What the history says where the Session went on at another node, or was to and did not.
use crate::composer::*;

/// Where the Session was and is, on the entry that says it went on at another node. Without the
/// owner's context no node is named.
pub(super) fn arrived(change: Option<&HolderChange>, session: &Session) -> String {
    let Some(HolderChange { from, to, by }) = change else {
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
        RoamFailure::LeaderNotConnected(leader) => format!(
            "`{from}` was not connected with `{leader}`, which keeps track of where you are."
        ),
        RoamFailure::ControlPlaneStopped => {
            "Enco here has stopped keeping track of where you are, and goes on only after a restart."
                .into()
        }
        RoamFailure::NotRecorded(leader) => format!(
            "`{leader}`, which keeps track of where you are, could not record that you were leaving."
        ),
        RoamFailure::CopyIncomplete => {
            "it had not received all of your history in time. It goes on receiving it, so you can try again later."
                .into()
        }
        RoamFailure::Restarted => "Enco restarted here before you left.".into(),
    }
}

/// The name of the root this Session is under, its own for a root.
fn root_name(session: &Session) -> &str {
    session
        .name
        .split_once('/')
        .map_or(session.name.as_str(), |(root, _)| root)
}
