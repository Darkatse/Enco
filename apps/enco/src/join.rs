//! `enco join`: this home's node joins the Space of the member that issued the ticket.
use crate::{home, paths::Paths};
use anyhow::{Context, Result, bail};
use enco_core::NodeName;
use enco_host::{Join, SqliteStore, membership::Ticket};
use enco_link::IrohLink;
use enco_space::SPACE_VERSION;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Join the Space of the member that issued `ticket`, with this home as a new node named
/// `name` or, when none is given, after its host.
///
/// The node presents the ticket, becomes a member, and takes the Space's log, which an
/// interrupt gives up: the command then runs again with the same ticket. Once the node's
/// record is in the store, the home is prepared and `enco serve` starts it as a member.
#[expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "printing the result is this command's interface"
)]
pub(crate) async fn join(paths: &Paths, ticket: &Ticket, name: Option<NodeName>) -> Result<()> {
    let joining = SqliteStore::joining(&paths.store(), || home::entrant(paths, name.as_ref()))
        .await
        .map_err(home::guided)?;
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
    home::prepare(paths).await?;
    println!(
        "Enco home: {}\nThis node: {}, a member of its Space.\nRun `enco serve`.",
        paths.home.display(),
        member.name
    );
    Ok(())
}
