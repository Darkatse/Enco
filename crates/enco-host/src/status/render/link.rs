//! The Space's members as the status lists them.
//!
//! Each line gives the addresses a member declares and, for every other member, how this node
//! stands with it and the registration it says it is at.
use super::code;
use crate::{
    link::{Apart, DialFailure, LinkState},
    status::{Asked, Status},
};
use enco_core::Member;

/// One line per member, in the order the control plane lists them.
pub(super) fn members(status: &Status) -> String {
    let node = &status.node;
    let line = |member: &Member| {
        let own = member.node == node.execution.node;
        let mut line = format!("- {}", code(&member.name));
        if own {
            line.push_str(" (this node)");
        }
        line.push_str(&format!(" · {}", addresses(member)));
        if let Some(link) = node.others.links().get(&member.node) {
            line.push_str(&format!(" · {}", state(member, link)));
        }
        if !own {
            line.push_str(&format!(" · {}", runs(node.others.report(member.node))));
        }
        line.push('\n');
        line
    };
    node.execution
        .control_plane
        .members
        .iter()
        .map(line)
        .collect()
}

/// What another node runs, as it said when this status asked it; a node that was not asked is
/// one this node is not connected with.
fn runs(asked: Option<&Asked>) -> String {
    match asked {
        Some(Asked::Reported(report)) => format!("at registration {}", report.followed),
        Some(Asked::Unanswered) => "it gave no answer, so what it runs is not known".into(),
        None => "what it runs is not known".into(),
    }
}

fn addresses(member: &Member) -> String {
    if member.addresses.is_empty() {
        return "declares no address".into();
    }
    let addresses = member.addresses.iter();
    let addresses: Vec<_> = addresses
        .map(|address| code(&address.to_string()))
        .collect();
    format!("declares {}", addresses.join(", "))
}

fn state(member: &Member, link: &LinkState) -> String {
    match link {
        LinkState::Connected => "connected".into(),
        LinkState::Apart(apart) => apart_state(member, apart),
    }
}

fn apart_state(member: &Member, apart: &Apart) -> String {
    match apart {
        Apart::Dialing { failed: None } => "not connected; this node is dialing it".into(),
        Apart::Dialing {
            failed: Some(failure),
        } => format!(
            "not connected; this node dials it, and its latest attempt failed: {}",
            dial_failure(member, failure, End::Dialed)
        ),
        Apart::Awaited { failed: None } => "not connected; it dials this node".into(),
        Apart::Awaited {
            failed: Some(failure),
        } => format!(
            "not connected; it dials this node, and its latest attempt failed: {}",
            dial_failure(member, failure, End::Accepted)
        ),
        Apart::NoRoute => {
            "not connected; neither node declares an address, so neither can dial the other".into()
        }
        Apart::InvalidRecord { reason } => {
            format!("not connected; this node cannot use its record: {reason}")
        }
    }
}

/// Which end of the attempt the state reports.
///
/// Version and no-connection read the same from both ends; what was not proven does not.
enum End {
    Dialed,
    Accepted,
}

fn dial_failure(member: &Member, failure: &DialFailure, end: End) -> String {
    match failure {
        DialFailure::NoConnection { reason } => format!("no connection came about ({reason})"),
        DialFailure::SpaceVersion { ours, theirs } => format!(
            "it speaks Space version {}, {} this node's version {}",
            theirs.0,
            if theirs.0 < ours.0 {
                "behind"
            } else {
                "ahead of"
            },
            ours.0
        ),
        DialFailure::Unproven => match end {
            End::Dialed => format!(
                "what answered at its addresses did not prove that it is {}",
                code(&member.name)
            ),
            End::Accepted => format!(
                "what dialed from its endpoint did not prove that it is {}",
                code(&member.name)
            ),
        },
        DialFailure::Refused => {
            "what answered at its addresses did not take this node for a member of the Space".into()
        }
    }
}
