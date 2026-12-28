//! `enco node`: the subcommands, and the daemon's side of listing the Space's members, of
//! removing one, of naming those that vote and of what this node declares of itself.
use crate::{
    application::Base,
    commands::{CommandError, render},
    full_node::FullNode,
    protocol::{Command, FullNodeCommand, Output},
};
use anyhow::Result;
use clap::Subcommand;
use enco_core::{Addresses, NodeName, RelayUrl, Tz, Uptime};
use enco_host::{
    membership::Declaration,
    status::{SpaceView, removal_document},
};
use enco_space::RelayChange;
use serde_json::Value;

#[derive(Subcommand)]
pub(crate) enum NodeAction {
    /// Issue a ticket that lets one new node join this node's Space with `enco join`; it is
    /// valid for ten minutes.
    Invite,
    /// List the Space's members, where each is reached, and how this node stands with each and
    /// with the relay each runs.
    List {
        #[arg(long)]
        json: bool,
    },
    /// Remove a member from the Space, such as a machine that was lost or is no longer used. It
    /// stops once it learns of it, and does not come back: its machine joins as a new node.
    ///
    /// Its name is free for another node. The removed node keeps what it has read, so replace the
    /// secrets it knows, which this command lists.
    Remove {
        /// The member's name, as `enco node list` shows it; not this node.
        name: NodeName,
        #[arg(long)]
        json: bool,
    },
    /// Name the members that vote on what the Space decides, all of them, in place of those that
    /// vote now. It answers once they do.
    ///
    /// The Space goes on as long as more than half of them are in contact with one another. Name an
    /// odd number, most of them full nodes, each connected with this node now.
    Voters {
        /// Every member that is to vote, by the names `enco node list` shows.
        #[arg(required = true)]
        names: Vec<NodeName>,
        #[arg(long)]
        json: bool,
    },
    /// Declare where the other members reach this node, and whether its machine is there all the
    /// time. What is not given stays as it is.
    #[command(group(clap::ArgGroup::new("change").required(true).multiple(true)))]
    Set {
        #[arg(long)]
        json: bool,
        /// An address `<ip:port>` the other members dial this node at; repeat it for each. They
        /// replace the addresses this node declares. Enco listens at a new port once it
        /// restarts.
        #[arg(long = "address", group = "change", conflicts_with = "no_addresses")]
        addresses: Vec<std::net::SocketAddr>,
        /// Declare no address: the other members reach this node through a relay, or once it
        /// dials them.
        #[arg(long, group = "change")]
        no_addresses: bool,
        /// Run a relay for the Space at the HTTPS origin `<https://host:port>`, which listens
        /// at that port from now on.
        #[arg(long, group = "change", conflicts_with = "no_relay")]
        relay: Option<RelayUrl>,
        /// Run no relay.
        #[arg(long, group = "change")]
        no_relay: bool,
        /// Say that this machine is often offline, such as a laptop.
        #[arg(long, group = "change", conflicts_with = "always_on")]
        often_offline: bool,
        /// Say that this machine is there all the time, as every node is until its owner says
        /// otherwise.
        #[arg(long, group = "change")]
        always_on: bool,
    },
}

/// The daemon's command for `action`.
pub(crate) fn command(action: NodeAction) -> Result<Command> {
    Ok(match action {
        NodeAction::Invite => FullNodeCommand::Invite {}.into(),
        NodeAction::List { json } => Command::Nodes {
            output: Output::for_json(json),
        },
        NodeAction::Remove { name, json } => FullNodeCommand::RemoveNode {
            output: Output::for_json(json),
            name,
        }
        .into(),
        NodeAction::Voters { names, json } => FullNodeCommand::SetVoters {
            output: Output::for_json(json),
            names,
        }
        .into(),
        NodeAction::Set {
            json,
            addresses,
            no_addresses,
            relay,
            no_relay,
            often_offline,
            always_on,
        } => Command::SetNode {
            output: Output::for_json(json),
            declaration: Declaration {
                addresses: match (no_addresses, addresses.is_empty()) {
                    (true, _) => Some(Addresses::default()),
                    (false, true) => None,
                    (false, false) => Some(Addresses::new(addresses)?),
                },
                relay: match (relay, no_relay) {
                    (Some(url), _) => RelayChange::Run(url),
                    (None, true) => RelayChange::Stop,
                    (None, false) => RelayChange::Keep,
                },
                uptime: match (often_offline, always_on) {
                    (true, _) => Some(Uptime::OftenOffline),
                    (false, true) => Some(Uptime::AlwaysOn),
                    (false, false) => None,
                },
            },
        },
    })
}

/// The Space's members as `enco node list` shows them, with times in `timezone`.
pub(crate) async fn list(base: &Base, timezone: Tz, output: Output) -> Result<Value, CommandError> {
    let seen = SpaceView::read(&base.space).await.map_err(failed)?;
    Ok(render(output, &seen, || seen.document(timezone)))
}

/// Remove the member `name`, as `enco node remove` asks; the removed node, with the secrets it
/// still knows.
pub(crate) async fn remove(
    node: &FullNode,
    output: Output,
    name: NodeName,
) -> Result<Value, CommandError> {
    let removed = node.membership.remove(&name).await.map_err(failed)?;
    Ok(render(output, &removed, || removal_document(&removed)))
}

/// Have the members `names` vote, as `enco node voters` asks; who votes then.
pub(crate) async fn set_voters(
    node: &FullNode,
    output: Output,
    names: &[NodeName],
) -> Result<Value, CommandError> {
    let named = node.membership.set_voters(names).await.map_err(failed)?;
    Ok(render(output, &named, || named.document()))
}

/// Declare `declaration` of this node, as `enco node set` asks; this node's record then.
pub(crate) async fn set(
    base: &Base,
    output: Output,
    declaration: Declaration,
) -> Result<Value, CommandError> {
    let declared = base.own_record.declare(declaration).await.map_err(failed)?;
    Ok(render(output, &declared, || declared.document()))
}

fn failed(error: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "node",
        message: error.to_string(),
    }
}
