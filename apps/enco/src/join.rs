//! `enco join`: this home's node joins the Space of the member that issued the ticket.
use crate::{home, paths::Paths};
use anyhow::{Context, Result, bail};
use enco_core::{MemberKind, NodeName};
use enco_host::{Join, JoinAs, SpaceStore, membership::Ticket};
use enco_link::IrohLink;
use enco_space::SPACE_VERSION;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Join the Space of the member that issued `ticket`, with this home as a new node named
/// `name` or, when none is given, after its host; as a witness when `witness` says so.
///
/// What a home joins as is settled before it first asks to: run again, this goes on as it began.
///
/// The node presents the ticket, becomes a member, and takes the Space's log, which an
/// interrupt gives up: the command then runs again with the same ticket. Once the node's
/// record is in the store, the home of a full node is prepared, and `enco serve` starts the node
/// as the member it is.
#[expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "printing the result is this command's interface"
)]
pub(crate) async fn join(
    paths: &Paths,
    ticket: &Ticket,
    name: Option<NodeName>,
    witness: bool,
) -> Result<()> {
    let join_as = if witness {
        JoinAs::Witness
    } else {
        JoinAs::FullNode
    };
    let entrant = |join_as| match join_as {
        JoinAs::FullNode => home::full_node(paths, name.as_ref()),
        JoinAs::Witness => home::witness(paths, name.as_ref()),
    };
    let joining = SpaceStore::joining(&paths.store(), join_as, entrant)
        .await
        .map_err(home::guided)?;
    let own = match &joining {
        Join::Joined(member) => member,
        Join::Underway(joining) => joining.own(),
    };
    // Left out, `--witness` asks for nothing: a home goes on as what it was created to join as.
    if witness && own.as_full().is_some() {
        bail!(
            "this home was created for a full node, and stays one; to join as a witness, set ENCO_HOME to another directory"
        );
    }
    let member = match joining {
        // The node joined already, perhaps with an interrupted first run: nothing is dialed,
        // and the home is finished below. A node is not renamed.
        Join::Joined(member) => {
            if let Some(name) = &name {
                home::not_renamed(&member.name, name)?;
            }
            member
        }
        Join::Underway(joining) => {
            let link = IrohLink::join(&paths.link_keys(), SPACE_VERSION, ticket, joining.own())
                .await
                .context("join with the ticket")?;
            let link = Arc::new(link);
            eprintln!("This node is a member of the Space now, and is taking the Space's log.");
            let give_up = CancellationToken::new();
            let follow = joining.follow(link.clone(), &give_up);
            tokio::pin!(follow);
            let followed = tokio::select! {
                followed = &mut follow => followed,
                _ = tokio::signal::ctrl_c() => {
                    give_up.cancel();
                    follow.await
                }
            };
            let closed = link.close().await;
            let followed = followed.map_err(|error| home::guided(error.into()))?;
            closed.context("close the link")?;
            match followed {
                Some(member) => member,
                // Given up before the record was held: the command runs again.
                None => {
                    bail!("the join was interrupted; run `enco join` again with the same ticket")
                }
            }
        }
    };
    let kind = match member.kind {
        MemberKind::Full { .. } => {
            home::prepare(paths).await?;
            "a member of its Space"
        }
        MemberKind::Witness => "a witness of its Space, which only votes",
    };
    println!(
        "Enco home: {}\nThis node: {}, {kind}.\nRun `enco serve`.",
        paths.home.display(),
        member.name
    );
    Ok(())
}
