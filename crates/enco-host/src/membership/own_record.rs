//! This node's own member record: what the node declares of itself.
//!
//! Every member declares for itself alone, so this needs nothing but the node's place in the Space.
use crate::{
    link::{Link, RelayCertError},
    store::{DeclarationRefused, SpaceStore},
};
use enco_core::{Addresses, Member, RelayUrl, Uptime};
use enco_kernel::SubmitError;
use enco_space::RelayChange;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Where this node declares its own record.
pub struct OwnRecord {
    space: Arc<SpaceStore>,
    link: Arc<dyn Link>,
}

/// What this node is to declare of itself; what is left out stays as it declared it before.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Declaration {
    /// Where the other members dial it.
    pub addresses: Option<Addresses>,
    /// What becomes of the relay it runs. The URL of one to run is where it listens, and where
    /// the other members reach it.
    pub relay: RelayChange<RelayUrl>,
    /// Whether its machine is there all the time; for a full node alone.
    pub uptime: Option<Uptime>,
}

/// Why this node's declaration was not recorded.
#[derive(Debug, thiserror::Error)]
pub enum DeclareError {
    /// The control plane refused it, and nothing of it was recorded.
    #[error(transparent)]
    Refused(#[from] DeclarationRefused),
    /// The certificate of the relay could not be issued.
    #[error(transparent)]
    Certificate(#[from] RelayCertError),
    /// This node has no decision on the declaration, or its store failed.
    #[error(transparent)]
    Submit(#[from] SubmitError),
}

/// This node's record after a declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Declared {
    /// The record as the control plane holds it now.
    pub member: Member,
    /// The UDP ports the record declares that this node did not bind when Enco started, in
    /// ascending order; Enco binds them once it restarts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unbound_ports: Vec<u16>,
}

impl OwnRecord {
    /// The record of the node of `space`, whose relay key `link` keeps.
    pub fn new(space: Arc<SpaceStore>, link: Arc<dyn Link>) -> Self {
        Self { space, link }
    }

    /// Declare `declaration` of this node; its record then.
    ///
    /// All of it is recorded or none is. A relay gets a certificate of this node's relay key; one
    /// at the URL it runs already keeps its certificate. Fails when another member runs a relay at
    /// the URL, when the certificate cannot be issued, when an uptime is declared for a witness,
    /// and when no decision reaches this node.
    pub async fn declare(&self, declaration: Declaration) -> Result<Declared, DeclareError> {
        let Declaration {
            addresses,
            relay,
            uptime,
        } = declaration;
        let relay = match relay {
            RelayChange::Keep => RelayChange::Keep,
            RelayChange::Run(url) => {
                let running = self.now().await?.relay;
                RelayChange::Run(self.link.relay_record(url, running.as_ref()).await?)
            }
            RelayChange::Stop => RelayChange::Stop,
        };
        self.space.declare(addresses, relay, uptime).await??;
        let member = self.now().await?;
        let unbound_ports = self.link.unserved(&member).unbound_ports;
        Ok(Declared {
            member,
            unbound_ports,
        })
    }

    /// The record as the control plane holds it now.
    async fn now(&self) -> Result<Member, SubmitError> {
        let control = self.space.control_plane().await?;
        Ok(self.space.own_record(&control)?.clone())
    }
}
