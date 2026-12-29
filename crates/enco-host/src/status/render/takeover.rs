//! What there is for this node to take over, and what came of taking one over, as a channel and the
//! command line tell the owner.
use super::{
    cannot_hold, capitalized, code,
    overview::OwnerAt,
    status::{copy_ends, out_of_reach},
};
use crate::{
    clock::{local_time, local_time_of_day},
    status::NodeOverview,
};
use enco_core::SessionName;
use enco_kernel::{HolderOutOfReach, Store, Takeover, TakeoverCandidate};

impl NodeOverview {
    /// The trees this node can take over from `holders`, and how the owner has it take one over
    /// from where they read this, or why it can take over none now.
    pub fn takeover_candidates(&self, holders: &[HolderOutOfReach], owner: OwnerAt) -> String {
        let here = code(&self.store.node().name);
        if holders.is_empty() {
            return format!(
                "There is no Session to take over: each is here, on {here}, or on a node that it can come from by itself."
            );
        }
        let listed = holders.iter().map(|there| self.held_out_of_reach(there));
        let listed = listed.collect::<Vec<_>>().join("\n\n");
        let how = match self.store.space().unavailable() {
            Some(unavailable) => {
                format!("For now none of them can go on here, on {here}, because {unavailable}.")
            }
            None => format!(
                "To have one go on here, on {here}, {}. It goes on from where the copy here ends. What it did on its own node after that, or still does, is not here; it is told what that was if that node comes back.",
                owner.takes_over("<name>")
            ),
        };
        format!("These Sessions are on nodes that are out of reach.\n\n{listed}\n\n{how}")
    }

    /// The node `there`, what becomes of its trees without the owner, and how far each has come
    /// here.
    fn held_out_of_reach(&self, there: &HolderOutOfReach) -> String {
        let HolderOutOfReach {
            holder,
            absence,
            roots,
        } = there;
        let timezone = self.timezone();
        let on = capitalized(&out_of_reach(holder, absence.as_ref(), timezone));
        let goes_on =
            "goes on by itself at a node that can take it, once there is something to do in it";
        let node = match absence {
            Some(absence) if absence.gone => format!("{on}. Each {goes_on}:"),
            Some(absence) => format!(
                "{on}. From {} on, each {goes_on}:",
                local_time_of_day(absence.until, timezone)
            ),
            None => format!("{on}:"),
        };
        let roots = roots.iter().map(|root| self.takeover_candidate(root));
        std::iter::once(node)
            .chain(roots)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// How far the tree of `candidate` has come here, and what keeps this node from going on with
    /// it.
    fn takeover_candidate(&self, candidate: &TakeoverCandidate) -> String {
        let TakeoverCandidate {
            root,
            until,
            obstacle,
        } = candidate;
        let listed = format!("- {}: {}.", code(root), copy_ends(*until, self.timezone()));
        match obstacle {
            Some(obstacle) => format!(
                "{listed} {} cannot go on with it: {}.",
                code(&self.store.node().name),
                cannot_hold(obstacle, "there")
            ),
            None => listed,
        }
    }

    /// What came of the owner's request that this node take over the tree of `root`.
    pub fn takeover(&self, root: &SessionName, came_to: &Takeover) -> String {
        let (name, here) = (code(root), code(&self.store.node().name));
        let Takeover::Done { holder, until } = came_to else {
            return format!("{name} is already on {here}.");
        };
        let node = code(&holder.name);
        let (goes_on, left_out) = match until {
            Some(until) => (
                format!(
                    "{name} is on {here} now, and goes on from {}.",
                    local_time(*until, self.timezone())
                ),
                format!("What it did on {node} after that"),
            ),
            None => (
                format!("{name} is on {here} now, with an empty history: nothing of it was here."),
                format!("What it did on {node}"),
            ),
        };
        if holder.removed {
            return format!("{goes_on} {left_out} is lost.");
        }
        format!("{goes_on} {left_out} is not here; it is told what that was if {node} comes back.")
    }
}
