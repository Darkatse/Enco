//! The Space's members as the status lists them: the addresses each declares, and how this node
//! stands with every other one.
use super::code;
use crate::{
    link::{DialFailure, LinkStanding},
    status::Status,
};
use enco_core::Member;

/// One line per member, in the order the control plane lists them.
pub(super) fn members(status: &Status) -> String {
    let node = &status.node;
    let line = |member: &Member| {
        let mut line = format!("- {}", code(&member.name));
        if member.node == node.execution.node {
            line.push_str(" (this node)");
        }
        line.push_str(&format!(" · {}", addresses(member)));
        if let Some(link) = node.links.get(&member.node) {
            line.push_str(&format!(" · {}", standing(member, link)));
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

fn standing(member: &Member, link: &LinkStanding) -> String {
    match link {
        LinkStanding::Connected => "connected".into(),
        LinkStanding::Dialing { failed: None } => "not connected; this node is dialing it".into(),
        LinkStanding::Dialing {
            failed: Some(failure),
        } => format!(
            "not connected; this node dials it, and its latest attempt failed: {}",
            dial_failure(member, failure, End::Dialed)
        ),
        LinkStanding::Awaited { failed: None } => "not connected; it dials this node".into(),
        LinkStanding::Awaited {
            failed: Some(failure),
        } => format!(
            "not connected; it dials this node, and its latest attempt failed: {}",
            dial_failure(member, failure, End::Accepted)
        ),
        LinkStanding::NoRoute => {
            "not connected; neither node declares an address, so neither can dial the other".into()
        }
        LinkStanding::InvalidRecord { reason } => {
            format!("not connected; this node cannot use its record: {reason}")
        }
    }
}

/// Which end of the attempt the standing reports.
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
