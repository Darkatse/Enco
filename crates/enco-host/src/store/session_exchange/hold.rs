//! Whether another member can hold a tree that this node holds, as its host says.
use super::{Kind, SessionExchange, unread};
use crate::{link::Unreached, store::encode};
use enco_core::{HoldObstacle, NodeId, ProfileName, SessionId, SessionName};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The question whether a node can hold a tree that another holds.
///
/// Its format, and that of the answer, is JSON and part of what a Space version covers.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct HoldQuestion {
    /// The tree, by its root.
    pub(crate) root: SessionId,
    /// The profiles the tree uses, each of which the node must have a reply model for.
    pub(crate) profiles: TreeProfiles,
}

/// How the node that is asked whether it can hold a tree learns which profiles the tree uses.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TreeProfiles {
    /// The node that asks says them, each with one of the Sessions that use it.
    ///
    /// It holds the tree, and the copy of the other may not have come as far.
    Told(BTreeMap<ProfileName, SessionName>),
    /// The node that is asked looks them up in its own store: its copy is complete.
    ///
    /// Only that node knows of the commands for the tree that it accepted and that have not reached
    /// the holder.
    LookUp,
}

impl SessionExchange {
    /// What keeps `member` from holding the tree of `question`, as its host says; none when nothing
    /// does.
    pub(in crate::store) async fn ask_if_it_can_hold(
        &self,
        member: NodeId,
        question: &HoldQuestion,
    ) -> Result<Option<HoldObstacle>, Unreached> {
        let question = encode(question).map_err(|error| Unreached::Unanswered {
            reason: error.to_string(),
        })?;
        let answer = self.ask(member, Kind::Hold, &question).await?;
        serde_json::from_slice(&answer).map_err(|_| unread("question whether it can hold a tree"))
    }
}
