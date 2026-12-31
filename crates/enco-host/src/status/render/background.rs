//! The commands in the background that have not ended yet, as the status lists them and as `/status`
//! does for one Session.
use super::code;
use crate::{
    clock::local_time,
    link::{LinkState, is_connected},
    status::{NodeOverview, SpaceView},
    store::OngoingBackgroundCommand,
};
use enco_core::{BackgroundCommand, NodeId, NodeRef, SessionId, Tz};
use enco_kernel::{KernelError, Store};
use std::collections::BTreeMap;

/// What the status says of `commands` on a node that sees the Space as `space`.
pub(super) fn background_commands(
    out: &mut String,
    commands: &[OngoingBackgroundCommand],
    space: &SpaceView,
    timezone: Tz,
) {
    if !commands.is_empty() {
        out.push_str("\nCommands in the background:\n");
    }
    for OngoingBackgroundCommand {
        session,
        call,
        command,
    } in commands
    {
        let BackgroundCommand {
            node,
            line,
            started_at,
            output_file,
        } = command;
        out.push_str(&format!(
            "- {} · Session {} · since {} · {} · id {} · output in {}\n",
            code(line),
            code(&session.name),
            local_time(*started_at, timezone),
            on_node(node, space.this_node, &space.links),
            code(&call.to_string()),
            code(output_file)
        ));
    }
}

impl NodeOverview {
    /// The commands of `session` that go on in the background, each as a phrase that says since when
    /// and where.
    pub(crate) async fn background_commands(
        &self,
        session: SessionId,
    ) -> Result<Vec<String>, KernelError> {
        let (this_node, links) = (self.store.node().id, self.store.space().links());
        let commands = self.background.ongoing(Some(session)).await?;
        let phrases = commands.iter().map(|ongoing| {
            let command = &ongoing.command;
            format!(
                "{} since {}, {}",
                code(&command.line),
                local_time(command.started_at, self.timezone()),
                on_node(&command.node, this_node, &links)
            )
        });
        Ok(phrases.collect())
    }
}

/// Where a command runs. When that is another node than `this_node`, and `links` hold no connection
/// with it, this says so: the command may have ended by now.
fn on_node(node: &NodeRef, this_node: NodeId, links: &BTreeMap<NodeId, LinkState>) -> String {
    let on = format!("on {}", code(&node.name));
    if node.id == this_node || is_connected(links, node.id) {
        on
    } else {
        format!("{on}, not connected")
    }
}
