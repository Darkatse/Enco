//! Who votes on what the control plane decides, as the lists of the Space's nodes and
//! `enco node voters` tell it.
use super::{DECLARE_ADDRESS, DECLARE_RELAY, code};
use crate::{membership::NamedVoters, status::SpaceView};
use enco_core::NodeName;
use enco_kernel::name_list;
use enco_space::voting_members;

/// Which of the Space's nodes vote, to follow the list of them; none for a node that is alone.
pub(super) fn who_votes(space: &SpaceView) -> Option<String> {
    if space.members.len() == 1 {
        return None;
    }
    let voters = voting_members(&space.members, &space.voters);
    let voters: Vec<_> = voters.map(|voter| &voter.name).collect();
    let alone = voters.len() == 1;
    let voters = name_list(voters);
    Some(if space.voters_changing {
        format!(
            "\n{} The change is still under way: until it is complete, those that voted before are needed as well.\n",
            are_to_vote(&voters, alone)
        )
    } else {
        format!("\n{voters} {}.\n", if alone { "votes" } else { "vote" })
    })
}

impl NamedVoters {
    /// Who votes, and what may keep them from deciding anything.
    pub fn document(&self) -> String {
        let voters = name_list(&self.voters);
        let alone = self.voters.len() == 1;
        if self.changing {
            return format!(
                "{} This is recorded, and the change is still under way; {} shows when it is complete.\n",
                are_to_vote(&voters, alone),
                code("enco node list")
            );
        }
        if alone {
            return format!(
                "{voters} votes now. While it is away, nothing can be decided in your Space.\n"
            );
        }
        let majority = number(self.voters.len() / 2 + 1);
        let mut out = format!(
            "{voters} vote now. Your Space goes on as long as any {majority} of them are in contact.\n"
        );
        for node in &self.indispensable {
            out.push_str(&format!(
                "\n{} Declare an address on one of them with {}, or run a relay on one that can be reached from outside with {}.\n",
                indispensable(node, &self.others(node)),
                code(DECLARE_ADDRESS),
                code(DECLARE_RELAY)
            ));
        }
        for node in &self.often_offline {
            let others = self.others(node);
            let needed = match others.as_slice() {
                [_, _] => format!("{} both", name_list(&others)),
                others => format!("{majority} of {}", name_list(others)),
            };
            out.push_str(&format!(
                "\n{} votes and is often offline. While it is away, {needed} have to be in contact for anything to be decided.\n",
                code(node)
            ));
        }
        out
    }

    /// The voters besides `node`.
    fn others(&self, node: &NodeName) -> Vec<NodeName> {
        let others = self.voters.iter().filter(|voter| *voter != node);
        others.cloned().collect()
    }
}

/// That those listed as `voters`, or the one that is `alone`, vote once a change is complete.
fn are_to_vote(voters: &str, alone: bool) -> String {
    let are = if alone { "is" } else { "are" };
    format!("{voters} {are} to vote.")
}

/// What it means that the voter `node` is one that `others`, the rest of the voters, cannot do
/// without.
pub(super) fn indispensable(node: &NodeName, others: &[NodeName]) -> String {
    let apart = match others {
        [_, _] => "cannot reach each other",
        _ => "do not all reach one another",
    };
    format!(
        "If {} is away, nothing can be decided in your Space: {} {apart} without it.",
        code(node),
        name_list(others)
    )
}

/// `number` as a word, as far as anyone counts voters.
fn number(number: usize) -> String {
    match number {
        2 => "two".into(),
        3 => "three".into(),
        4 => "four".into(),
        _ => number.to_string(),
    }
}
