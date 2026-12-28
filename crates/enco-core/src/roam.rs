//! A tree going from one node to another: what the Logs of its Sessions record of it, and the roam
//! that its root has not seen the end of.
use crate::{
    AbsenceId, CallAction, CommandId, DateTime, Entry, EntryBody, EventBody, LogPos, NodeId,
    NodeName, NodeRef, ProfileName, SessionName, SessionRef, Utc,
};
use serde::{Deserialize, Serialize};

/// Why a tree changed its holder.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HolderChangeCause {
    /// Its root went to another node, and every Session under it went along.
    Roam {
        /// The root, when it decided to go; absent when the owner asked it to.
        by: Option<SessionRef>,
    },
    /// Another node took the tree over, for the one that held it was out of reach.
    Takeover {
        /// What allowed it.
        by: TakeoverBy,
    },
}

/// What allows a tree to be taken over from the node that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TakeoverBy {
    /// The owner confirmed it. That node may be going on with the tree all the while.
    Owner,
    /// That node was away for so long that it goes on with nothing any more.
    Absence {
        /// The absence, which had not ended.
        absence: AbsenceId,
    },
}

/// Why a Session goes on at another node than the one its Log was last written at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArrivalCause {
    /// Its root went there, and every Session under it went along.
    Roam {
        /// The root, when it decided to go; absent when the owner asked it to.
        by: Option<SessionRef>,
    },
    /// The tree was taken over there.
    ///
    /// Whatever the node that held it had done and the other had not received is missing before
    /// this.
    Takeover {
        /// The node the tree was taken over from.
        holder: NodeRef,
        /// Whether that node was no member of the Space any more.
        removed: bool,
        /// Since when that node was out of contact, where that alone had the tree taken over; none
        /// where the owner did.
        absent_since: Option<DateTime<Utc>>,
    },
}

/// What stands in the way of a tree that is to go to another node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoamObstacle {
    /// The other node is no member of the Space.
    NotMember,
    /// The node that holds the tree is not connected with the other.
    NotConnected,
    /// The other node is out of contact with the rest of the Space, so nothing it did would be
    /// recorded.
    OutOfContact,
    /// The node that holds the tree is not connected with nodes that it takes to record where the
    /// tree goes.
    ControlPlaneOutOfReach {
        /// The nodes it is not connected with, at least one.
        nodes: Vec<NodeName>,
    },
    /// The control plane stopped on the node that holds the tree, until Enco restarts there.
    ControlPlaneStopped,
    /// The other node could not go on with the tree.
    #[serde(untagged)]
    CannotHold(HoldObstacle),
}

impl From<HoldObstacle> for RoamObstacle {
    fn from(obstacle: HoldObstacle) -> Self {
        Self::CannotHold(obstacle)
    }
}

/// What keeps a node from going on with a tree, as the node itself says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HoldObstacle {
    /// It can use none of the reply models of a profile that the tree uses.
    NoReplyModel {
        /// A Session of the tree that uses the profile.
        session: SessionName,
        /// The profile none of whose reply models can be used there.
        profile: ProfileName,
    },
    /// Its copy of the tree stopped, until Enco restarts there.
    CopyStopped,
}

/// Why a tree is still where it was, though it was to go to another node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoamFailure {
    /// The control plane was asked for the change of holder and recorded none in time.
    NotRecorded,
    /// The other node's copy of the tree was not complete in time.
    CopyIncomplete,
    /// Enco restarted on the node that holds the tree before the tree left it.
    Restarted,
    /// Something stood in the way.
    #[serde(untagged)]
    Obstacle(RoamObstacle),
}

impl From<RoamObstacle> for RoamFailure {
    fn from(obstacle: RoamObstacle) -> Self {
        Self::Obstacle(obstacle)
    }
}

/// A roam that a root is to carry out, or is in the middle of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsettledRoam {
    /// Where the tree is to go.
    pub to: NodeRef,
    /// The root, when it decided to go; absent when the owner asked it to.
    pub by: Option<SessionRef>,
    /// The command that asks for the change of holder, once it may have been handed over; none
    /// while it certainly was not.
    pub command: Option<CommandId>,
}

/// What a fact, read newest first, settles about a roam.
enum Roam<'a> {
    /// Whatever was asked before it has ended or is superseded.
    Over,
    /// The root is to go there, as the owner asked or as it decided itself.
    Asked { to: &'a NodeRef, by_owner: bool },
    /// The root is leaving.
    Started(UnsettledRoam),
}

/// The latest entry that settles whether the root is to go somewhere, and how.
///
/// No Round starts while a roam is unsettled, so the latest Round's start says that none is.
fn decision(entries: &[Entry]) -> Option<(LogPos, Roam<'_>)> {
    entries.iter().rev().find_map(|entry| {
        let roam = match &entry.body {
            EntryBody::EventConsumed { event } => match &event.body {
                EventBody::Roam { to } => Roam::Asked { to, by_owner: true },
                body if body.supersedes_inputs() => Roam::Over,
                _ => return None,
            },
            EntryBody::ToolCallSettled {
                action: Some(CallAction::Roam { to }),
                ..
            } => Roam::Asked {
                to,
                by_owner: false,
            },
            EntryBody::RoamStarted { to, by, command } => Roam::Started(UnsettledRoam {
                to: to.clone(),
                by: by.clone(),
                command: Some(*command),
            }),
            EntryBody::RoundStarted { .. }
            | EntryBody::RoamFailed { .. }
            | EntryBody::HolderChanged { .. } => Roam::Over,
            _ => return None,
        };
        Some((entry.pos, roam))
    })
}

/// The roam that `root`, on node `here`, is to carry out, by the end of its Log.
///
/// The latest request counts. One to go where the root is asks for nothing, and a halt or a
/// backtrack consumed after a request supersedes it as it does the inputs before it.
pub fn unsettled_roam(entries: &[Entry], root: &SessionRef, here: NodeId) -> Option<UnsettledRoam> {
    match decision(entries)?.1 {
        Roam::Over => None,
        Roam::Asked { to, by_owner } => (to.id != here).then(|| UnsettledRoam {
            to: to.clone(),
            by: (!by_owner).then(|| root.clone()),
            command: None,
        }),
        Roam::Started(roam) => Some(roam),
    }
}

/// How far back `unsettled_roam` reads: to the latest request, step or end of a roam, or start of a
/// Round; `None` when `entries` hold none of them.
pub fn unsettled_roam_reach(entries: &[Entry]) -> Option<LogPos> {
    decision(entries).map(|(pos, _)| pos)
}

#[cfg(test)]
mod tests;
