//! Recording a command, on the node that leads: the one way a command enters the log.
//!
//! It deduplicates by the command's identity, so a command that comes again under the same one is
//! decided once. A registration is recorded only where the content it names is held.
use super::{
    replica::Replica,
    standing::Standing,
    wire::{self, Submitted},
};
use crate::{
    sqlite::Ordered,
    store::{
        Database,
        content::{Contents, Lacking},
        control,
    },
};
use enco_kernel::StoreError;
use enco_space::Command;
use openraft::{errors::ClientWriteError, impls::ProgressResponder};
use std::{fmt, sync::Arc};

/// A command that passed [`Recorder::admit`], as the data of a log entry.
///
/// openraft names an entry's data in its traces, and a command is named by its identity.
#[derive(Debug, Clone)]
pub(in crate::store) struct Proposal(Box<Command>);

impl Proposal {
    /// The command of an entry that is in a log already, which was admitted before it entered.
    pub(super) fn logged(command: Box<Command>) -> Self {
        Self(command)
    }

    pub(super) fn command(&self) -> &Command {
        &self.0
    }
}

impl fmt::Display for Proposal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "command {}", self.0.id)
    }
}

/// Where a command stands before anything is done about it, as this node knows.
pub(super) enum Admission {
    /// This node has seen the command decided: nothing is recorded or sent for it again.
    Decided,
    /// The command names content this node does not hold.
    Lacking(Lacking),
    /// The command waits for its decision, and this node holds all it names.
    Open(Proposal),
}

/// What records commands whenever this node leads, its own and those of the other members alike.
pub(super) struct Recorder {
    replica: Replica,
    database: Ordered<Database>,
    contents: Arc<Contents>,
}

impl Recorder {
    /// What records commands through `replica` into `database`, as long as `contents` holds what
    /// they name.
    pub(super) fn new(
        replica: Replica,
        database: Ordered<Database>,
        contents: Arc<Contents>,
    ) -> Self {
        Self {
            replica,
            database,
            contents,
        }
    }

    /// Where `command` stands: the one gate it passes, on the node it is submitted to and on the
    /// one it is handed to.
    ///
    /// A registration is open only when this node holds every piece of content it names, as
    /// [`Contents::lacking`] lists it. That stays so until its decision is read here: no cleanup
    /// removes what a registration that waits for one names. Fails for a command too large to enter
    /// the log, here as for whoever prepares one, so a member fails fast instead of sending it.
    pub(super) async fn admit(&self, command: Command) -> Result<Admission, StoreError> {
        let id = command.id;
        let decided = self
            .database
            .read(move |connection| control::is_decided(connection, id))
            .await?;
        if decided {
            return Ok(Admission::Decided);
        }
        // What enters the log must reach every member, one entry to a message at the least.
        let bytes = wire::payload_bytes(&command)?;
        if bytes > wire::COMMAND_MAX_BYTES {
            return Err(StoreError::backend(format!(
                "command {id} takes {bytes} bytes, and the control plane takes at most {}",
                wire::COMMAND_MAX_BYTES
            )));
        }
        if let Some(lacking) = self.contents.lacking(&command).await? {
            return Ok(Admission::Lacking(lacking));
        }
        Ok(Admission::Open(Proposal(Box::new(command))))
    }

    /// Record `command`, which another member hands over, when this node leads; what became of it.
    ///
    /// There is always an answer: a fault met with silence would keep the one that asked waiting,
    /// and nothing was recorded for one. It carries what happened, not this node's words for it.
    pub(super) async fn take(&self, command: Command) -> Submitted {
        let replica = &self.replica;
        match replica.standing(&replica.exchange.links()) {
            Standing::Stopped { reason } => return Submitted::Stopped { reason },
            Standing::LedBy(leader) if leader == replica.node => {}
            Standing::LedBy(_) | Standing::Unled { .. } | Standing::TooFew { .. } => {
                return Submitted::NotLeading;
            }
        }
        match self.admit(command).await {
            Ok(Admission::Decided) => Submitted::Decided,
            Ok(Admission::Lacking(lacking)) => Submitted::Lacking {
                content: lacking.into_content(),
            },
            Ok(Admission::Open(proposal)) => self.record(proposal).await,
            Err(error) => Submitted::Failed {
                reason: error.to_string(),
            },
        }
    }

    /// Record `proposal`, and wait until its decision is in this node's database; what became of
    /// it.
    pub(super) async fn record(&self, proposal: Proposal) -> Submitted {
        let (responder, decided) = ProgressResponder::complete_only();
        let raft = &self.replica.raft;
        if let Err(stopped) = raft.client_write_ff(proposal, Some(responder)).await {
            return Submitted::Stopped {
                reason: stopped.to_string(),
            };
        }
        match decided.await {
            Ok(Ok(_)) => Submitted::Decided,
            // Refused before an entry was written: this replica leads no more, or no majority has
            // answered it for a while.
            Ok(Err(ClientWriteError::ForwardToLeader(_))) => Submitted::NotLeading,
            // Its entry was written, then dropped for another leader's, which may still hold it.
            Ok(Err(discarded @ ClientWriteError::LogEntryDiscarded(_))) => {
                Submitted::DecisionUnknown {
                    reason: discarded.to_string(),
                }
            }
            // Refused before an entry was written, for a fault of the command or the store.
            Ok(Err(refused)) => Submitted::Failed {
                reason: refused.to_string(),
            },
            // The replica let go of the command without an answer, which it does only as it stops.
            Err(_) => Submitted::DecisionUnknown {
                reason: self.replica.ended().await,
            },
        }
    }
}
