//! `enco node`: the subcommands, and the daemon's side of listing the Space's members and of
//! declaring where this node is reached.
use crate::{
    compose_root::Application,
    daemon::{CommandError, render},
    protocol::{Command, Output},
};
use anyhow::Result;
use clap::Subcommand;
use enco_core::{Addresses, RelayUrl};
use enco_host::membership::RelayChange;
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
    /// Declare where the other members reach this node: the addresses they dial, and the relay
    /// this node runs. What is not given stays as it is.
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
    },
}

/// The daemon's command for `action`.
pub(crate) fn command(action: NodeAction) -> Result<Command> {
    Ok(match action {
        NodeAction::Invite => Command::Invite {},
        NodeAction::List { json } => Command::Nodes {
            output: Output::for_json(json),
        },
        NodeAction::Set {
            json,
            addresses,
            no_addresses,
            relay,
            no_relay,
        } => Command::SetNode {
            output: Output::for_json(json),
            addresses: match (no_addresses, addresses.is_empty()) {
                (true, _) => Some(Addresses::default()),
                (false, true) => None,
                (false, false) => Some(Addresses::new(addresses)?),
            },
            relay: match (relay, no_relay) {
                (Some(url), _) => RelayChange::Run { url },
                (None, true) => RelayChange::Stop,
                (None, false) => RelayChange::Keep,
            },
        },
    })
}

/// The Space's members as `enco node list` shows them.
pub(crate) async fn list(application: &Application, output: Output) -> Result<Value, CommandError> {
    let listed = application.membership.list().await.map_err(failed)?;
    Ok(render(output, &listed, || listed.document()))
}

/// Declare where this node is reached, as `enco node set` asks; this node's record then.
pub(crate) async fn set(
    application: &Application,
    output: Output,
    addresses: Option<Addresses>,
    relay: RelayChange,
) -> Result<Value, CommandError> {
    let updated = application
        .membership
        .set_reachability(addresses, relay)
        .await
        .map_err(failed)?;
    Ok(render(output, &updated, || updated.document()))
}

fn failed(error: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "node",
        message: error.to_string(),
    }
}
