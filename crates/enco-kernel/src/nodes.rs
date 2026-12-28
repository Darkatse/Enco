//! Finding a node to work on by its name: only a full node is one, and whoever names another is
//! told why.
use crate::{ControlPlane, OtherNode, phrase::name_list};
use enco_core::{FullMember, Member, NodeId, NodeName, NodeRef};

/// Why a name is no full node's, so that no work can go to a node by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotFullNode {
    /// The Space has no node called so.
    Unknown,
    /// The node is a witness, which only votes.
    Witness,
}

impl ControlPlane {
    /// The members that are full nodes, in node-identity order.
    pub fn full_nodes(&self) -> impl Iterator<Item = FullMember<'_>> {
        self.members.iter().filter_map(Member::as_full)
    }

    /// The full node called `name`, or why there is none.
    pub(crate) fn full_node(&self, name: &NodeName) -> Result<FullMember<'_>, NotFullNode> {
        let mut members = self.members.iter();
        let member = members.find(|member| member.name == *name);
        member
            .ok_or(NotFullNode::Unknown)?
            .as_full()
            .ok_or(NotFullNode::Witness)
    }
}

/// The Space's other nodes, as a Session on this one sees them.
#[derive(Debug, Clone, Default)]
pub(crate) struct OtherNodes {
    /// The full nodes, in node-identity order: those the Session can go to or have its calls run
    /// on.
    pub full: Vec<OtherNode>,
    /// The witnesses, by name.
    pub witnesses: Vec<NodeName>,
}

impl OtherNodes {
    /// The nodes of `control` besides `here`.
    pub fn of(control: ControlPlane, here: NodeId) -> Self {
        let mut others = Self::default();
        for member in control.members {
            match member.as_full() {
                Some(full) if full.node == here => {}
                Some(full) => others.full.push(OtherNode {
                    uptime: full.uptime,
                    node: NodeRef {
                        id: member.node,
                        name: member.name,
                    },
                }),
                None => others.witnesses.push(member.name),
            }
        }
        others
    }

    /// The node to work on that is called `name`, or what to tell the Session that named it.
    pub fn named(&self, name: &str) -> Result<&NodeRef, String> {
        let mut full = self.full.iter().map(|other| &other.node);
        full.find(|node| node.name.as_str() == name)
            .ok_or_else(|| self.cannot_work_on(name))
    }

    /// What to tell a Session that named `name`, where it cannot work, with the nodes where it can.
    fn cannot_work_on(&self, name: &str) -> String {
        let known = name_list(self.full.iter().map(|other| &other.node.name));
        let known = match self.full.len() {
            0 => "Your Space has no other node you can work on now.".into(),
            1 => format!("The other node you can work on is {known}."),
            _ => format!("The other nodes you can work on are {known}."),
        };
        if self
            .witnesses
            .iter()
            .any(|witness| witness.as_str() == name)
        {
            format!("`{name}` only votes, so you cannot work there. {known}")
        } else {
            format!("Your Space has no node named `{name}`. {known}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enco_core::Uptime;

    /// A Session that names a node where it cannot work is told why, and where it can.
    #[test]
    fn a_session_is_told_why_it_cannot_work_on_a_node_it_named() {
        let other = |name: &str| OtherNode {
            node: NodeRef {
                id: NodeId::new(),
                name: name.parse().unwrap(),
            },
            uptime: Uptime::AlwaysOn,
        };
        let others = OtherNodes {
            full: vec![other("homelab"), other("mac")],
            witnesses: vec!["witness".parse().unwrap()],
        };
        assert_eq!(others.named("mac").unwrap().name.as_str(), "mac");
        assert_eq!(
            others.named("witness").unwrap_err(),
            "`witness` only votes, so you cannot work there. The other nodes you can work on are `homelab` and `mac`."
        );
        assert_eq!(
            others.named("nowhere").unwrap_err(),
            "Your Space has no node named `nowhere`. The other nodes you can work on are `homelab` and `mac`."
        );
    }
}
