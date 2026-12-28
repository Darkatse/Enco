//! The Space's members as `enco status` and the `enco node` commands show them.
//!
//! `enco node set` shows this node's record as it leaves it, and `enco node remove` what becomes
//! of the node it removed.
//!
//! Each line gives what a member declares, its addresses and its relay, and how this node stands
//! with the relay and with the member; the status adds the machine each member runs on, and the
//! registration each other member says it is at.
use super::{code, udp_ports, voters};
use crate::{
    clock::{local_time, local_time_of_day},
    link::{Apart, DialFailure, LinkState, NotServed, RelayFailure, RelayState},
    membership::Declared,
    status::{Asked, MemberStatus, SpaceView},
};
use enco_core::{Member, Tz, Uptime};
use enco_kernel::RemovedNode;

/// One line per member, in node-identity order, with what each said of itself.
pub(super) fn members(status: &MemberStatus, timezone: Tz) -> String {
    let space = &status.space;
    let line = |member: &Member| {
        let told = if member.node == space.this_node {
            status.host.machine.to_string()
        } else {
            told(member, status.reports.get(&member.node))
        };
        format!("{} · {told}\n", space.line(member, timezone))
    };
    let lines = space.members.iter().map(line);
    lines.chain(voters::who_votes(space)).collect()
}

impl SpaceView {
    /// One line per member, in node-identity order, as `enco node list` shows them, with times in
    /// `timezone`.
    pub fn document(&self, timezone: Tz) -> String {
        let members = self.members.iter();
        let lines = members.map(|member| format!("{}\n", self.line(member, timezone)));
        lines.chain(voters::who_votes(self)).collect()
    }

    /// The line of `member`: what it declares, whether it is out of contact, and how this node
    /// stands with its relay and with it.
    fn line(&self, member: &Member, timezone: Tz) -> String {
        let own = member.node == self.this_node;
        let mut line = format!("- {}", code(&member.name));
        if own {
            line.push_str(" (this node)");
        }
        // What is always there is what a node is unless its line says otherwise.
        if member.as_full().map(|full| full.uptime) != Some(Uptime::AlwaysOn) {
            line.push_str(&format!(" · {}", kind(member)));
        }
        line.push_str(&format!(" · {}", addresses(member)));
        if own && !self.unserved.unbound_ports.is_empty() {
            line.push_str(&format!(
                " (listens on {} once Enco restarts)",
                udp_ports(&self.unserved.unbound_ports)
            ));
        }
        if let Some(relay) = &member.relay {
            line.push_str(&format!(" · runs a relay at {}", code(relay.url.as_str())));
            let unserved = self.unserved.relay.as_ref().filter(|_| own);
            match (unserved, self.relays.get(&member.node)) {
                (Some(why), _) => line.push_str(&format!(" (not served: {})", not_served(why))),
                (None, Some(state)) => line.push_str(&format!(" ({})", relay_state(state))),
                (None, None) => {}
            }
        }
        if own && let Some(lost) = self.contact.lost() {
            line.push_str(&format!(
                " · out of contact since {}",
                local_time(lost.since, timezone)
            ));
            if member.as_full().is_some() {
                line.push_str(&if lost.trees_wait {
                    "; its Sessions wait until contact is back, or go on elsewhere".into()
                } else {
                    let until = local_time_of_day(lost.until, timezone);
                    format!("; its Sessions go on here until {until}")
                });
            }
        } else if let Some(absent) = self.contact.absence_of(member.node) {
            let since = local_time(absent.since, timezone);
            line.push_str(&format!(" · out of contact since {since}"));
        }
        if let Some(link) = self.links.get(&member.node) {
            line.push_str(&format!(" · {}", state(member, link)));
        }
        line
    }
}

impl Declared {
    /// This node's record as `enco node set` leaves it.
    pub fn document(&self) -> String {
        let member = &self.member;
        let relay = match &member.relay {
            Some(relay) => format!("runs a relay at {}", code(relay.url.as_str())),
            None => "runs no relay".into(),
        };
        let mut out = format!(
            "{} · {} · {} · {relay}\n",
            code(&member.name),
            kind(member),
            addresses(member)
        );
        if !self.unbound_ports.is_empty() {
            out.push_str(&format!(
                "Enco listens on {} once it restarts.\n",
                udp_ports(&self.unbound_ports)
            ));
        }
        out
    }
}

/// A removal as `enco node remove` shows it: what becomes of the node, and which secrets the owner
/// is to replace because the node knows them.
pub fn removal_document(removed: &RemovedNode) -> String {
    let mut out = format!(
        "{} is no longer a member of the Space. If it is connected with a member now, it is told so and stops for good. If not, it keeps running until it is: when the machine is at hand, stop Enco on it.\n",
        code(&removed.name)
    );
    if !removed.knows.is_empty() {
        out.push_str(&format!(
            "It still knows {}: replace each value at the service it is for, then set the new one with {}.\n",
            super::listed(&removed.knows),
            code("enco secret set <NAME>")
        ));
    }
    out
}

/// What `member` said of its machine and of what it runs when this status asked it; a member that
/// was not asked is one this node is not connected with.
fn told(member: &Member, asked: Option<&Asked>) -> String {
    // A witness runs nothing, so nothing of that is missing.
    let unknown = match member.as_full() {
        Some(_) => "its machine and what it runs are not known",
        None => "its machine is not known",
    };
    match asked {
        Some(Asked::Reported(report)) => match &report.runs {
            Some(runs) => format!("{} · at registration {}", report.machine, runs.followed),
            None => report.machine.to_string(),
        },
        Some(Asked::Unanswered) => format!("it gave no answer, so {unknown}"),
        None => unknown.into(),
    }
}

/// What `member` is there for: whether a full node is always on, or that a witness only votes.
fn kind(member: &Member) -> &'static str {
    match member.as_full().map(|full| full.uptime) {
        Some(Uptime::AlwaysOn) => "always on",
        Some(Uptime::OftenOffline) => "often offline",
        None => "only votes",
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

/// Why this node does not serve the relay its record declares, as a clause.
pub(super) fn not_served(why: &NotServed) -> String {
    match why {
        NotServed::Key { reason } => {
            format!("it has no usable key for the certificate in this node's record ({reason})")
        }
        NotServed::Listen { reason } => format!("it cannot listen at its port ({reason})"),
    }
}

fn relay_state(state: &RelayState) -> String {
    match state {
        RelayState::Connected => "this node is reached through it".into(),
        RelayState::Reachable => "reachable".into(),
        RelayState::Unreached { failed: None } => "connecting".into(),
        RelayState::Unreached {
            failed: Some(failure),
        } => format!("not reached: {}", relay_failure(failure)),
        RelayState::InvalidRecord { reason } => {
            format!("this node cannot use its record: {reason}")
        }
    }
}

fn relay_failure(failure: &RelayFailure) -> String {
    match failure {
        RelayFailure::Unreachable { reason } => format!("no connection came about ({reason})"),
        RelayFailure::TlsHandshake { reason } => format!("the TLS handshake failed ({reason})"),
        RelayFailure::Certificate { reason } => {
            format!("it presented another certificate than its record's ({reason})")
        }
        RelayFailure::ProtocolIncompatible => {
            "it speaks no relay protocol version this node accepts".into()
        }
        RelayFailure::Refused { reason } => format!("it refused this node ({reason})"),
        RelayFailure::Connection { reason } => {
            format!("this node's connection to it failed ({reason})")
        }
    }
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
            "not connected; neither node declares an address, and the Space runs no relay this node can use".into()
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
                "what answered at its endpoint did not prove that it is {}",
                code(&member.name)
            ),
            End::Accepted => format!(
                "what dialed from its endpoint did not prove that it is {}",
                code(&member.name)
            ),
        },
        DialFailure::Refused => {
            "what answered at its endpoint did not take this node for a member of the Space".into()
        }
    }
}
