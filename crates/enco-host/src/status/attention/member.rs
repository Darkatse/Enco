//! The situations in what every member's status says.
//!
//! They are a control plane that takes no command here, a voter that the others cannot do without,
//! members that are absent though they are meant to be there, what the node's record declares and
//! the node does not serve, and what the other members said of themselves.
//!
//! What a member says is its own words, which decide no step here: its own status lists what to do
//! there. Only a node whose control plane has stopped needs the owner, who restarts it.
use crate::{
    link::NotServed,
    status::{
        Asked, Attention, AttentionKind, MemberStatus, OwnerAction, Report, Said, SpaceView, Step,
        Steps, control_plane_steps,
    },
};
use enco_core::NodeName;
use enco_kernel::{AbsentKind, AbsentNode, Unavailable};
use enco_space::{indispensable_voters, voting_members};

/// The situation of a control plane that takes no command from this node.
pub(super) fn unavailable<'a>(unavailable: Unavailable) -> Attention<'a> {
    Attention {
        next: Steps::sequence(control_plane_steps(&unavailable)),
        kind: AttentionKind::ControlPlaneUnavailable { unavailable },
    }
}

/// The situations of what this node's record declares and this node does not serve.
pub(super) fn unserved<'a>(space: &'a SpaceView, out: &mut Vec<Attention<'a>>) {
    let restart = || Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]);
    let unserved = &space.unserved;
    if !unserved.unbound_ports.is_empty() {
        out.push(Attention {
            kind: AttentionKind::PortsUnbound {
                ports: &unserved.unbound_ports,
            },
            next: restart(),
        });
    }
    let relay = space.own_record().and_then(|member| member.relay.as_ref());
    if let (Some(relay), Some(why)) = (relay, &unserved.relay) {
        let next = match why {
            NotServed::Key { .. } => Steps::sequence(vec![Step::AskOwner(OwnerAction::SetRelay {
                url: relay.url.clone(),
            })]),
            NotServed::Listen { .. } => restart(),
        };
        out.push(Attention {
            kind: AttentionKind::RelayNotServed {
                url: &relay.url,
                why,
            },
            next,
        });
    }
}

/// The situations of the voters that the others that vote cannot do without.
pub(super) fn indispensable<'a>(space: &'a SpaceView, out: &mut Vec<Attention<'a>>) {
    for voter in indispensable_voters(&space.members, &space.voters) {
        let others = voting_members(&space.members, &space.voters);
        let others = others.filter(|other| other.node != voter.node);
        let others: Vec<_> = others.map(|other| other.name.clone()).collect();
        out.push(Attention {
            next: Steps::sequence(vec![Step::AskOwner(OwnerAction::MakeReachable {
                nodes: others.clone(),
            })]),
            kind: AttentionKind::VoterIndispensable {
                node: &voter.name,
                others,
            },
        });
    }
}

/// The situations of the other members that are meant to be there and are out of contact.
pub(super) fn absent<'a>(space: &'a SpaceView, out: &mut Vec<Attention<'a>>) {
    let absent = space.contact.absent.iter();
    let missed = absent.filter(|absent| absent.kind.is_missed());
    out.extend(missed.map(|AbsentNode { node, kind, .. }| Attention {
        kind: AttentionKind::NodeAbsent {
            node: &node.name,
            only_votes: *kind == AbsentKind::Witness,
        },
        next: Steps::sequence(vec![Step::AskOwner(OwnerAction::BringBack {
            node: node.name.clone(),
        })]),
    }));
}

/// What each other member said of itself, with its name, in node-identity order.
pub(super) fn reports(status: &MemberStatus) -> impl Iterator<Item = (&NodeName, &Report)> {
    let members = status.space.members.iter();
    members.filter_map(|member| match status.reports.get(&member.node)? {
        Asked::Reported(report) => Some((&member.name, report)),
        Asked::Unanswered => None,
    })
}

/// The situation of `node`, which said in `report` that its replica of the control plane stopped.
pub(super) fn stopped<'a>(node: &'a NodeName, report: &'a Report) -> Option<Attention<'a>> {
    let reason = report.control_plane_stopped.as_ref()?;
    let restart = OwnerAction::RestartNode { node: node.clone() };
    Some(Attention {
        kind: AttentionKind::OtherNode {
            node,
            says: Said::ControlPlaneStopped { reason },
        },
        next: Steps::sequence(vec![Step::AskOwner(restart)]),
    })
}

/// The situations of `node` in what it runs, as it said in `report`.
pub(super) fn runs<'a>(node: &'a NodeName, report: &'a Report, out: &mut Vec<Attention<'a>>) {
    let Some(runs) = &report.runs else {
        return;
    };
    let mut says = |says| {
        out.push(Attention {
            kind: AttentionKind::OtherNode { node, says },
            next: Steps::status_of(node),
        });
    };
    if let Some(stays) = &runs.behind {
        says(Said::Behind {
            registration: runs.followed,
            latest: stays.latest,
            reason: &stays.reason,
        });
    }
    if !runs.not_as_registered.is_empty() {
        let lines = &runs.not_as_registered;
        says(Said::NotAsRegistered { lines });
    }
}
