//! What `enco serve` runs: a full node or a witness, as the node's member record says.
use crate::{
    full_node::{self, FullNode},
    paths::Paths,
    witness::{self, Witness},
};
use anyhow::{Context, Result};
use enco_core::{MemberKind, Tz};
use enco_host::{
    MachineClock, Opened, SpaceStore,
    membership::OwnRecord,
    status::{Host, HostBuild},
};
use enco_link::{IrohLink, Keys};
use enco_space::SPACE_VERSION;
use std::sync::Arc;

/// What runs on this node.
pub(crate) enum Application {
    /// A full node, which runs Sessions.
    Full(Box<FullNode>),
    /// A witness, which only takes part in what the Space decides.
    Witness(Box<Witness>),
}

/// What runs on every member: its place in the Space, over its link to the other members.
pub(crate) struct Base {
    pub host: Host,
    pub space: Arc<SpaceStore>,
    pub link: Arc<IrohLink>,
    pub own_record: OwnRecord,
}

impl Application {
    /// Start what the member record of the home at `paths` calls for.
    pub(crate) async fn start(paths: &Paths) -> Result<Self> {
        let base = Base::start(paths).await?;
        Ok(match base.space.member().kind {
            MemberKind::Full { .. } => Self::Full(Box::new(full_node::compose(base, paths).await?)),
            MemberKind::Witness => Self::Witness(Box::new(witness::compose(base))),
        })
    }

    /// The timezone in which the owner reads times here.
    pub(crate) fn timezone(&self) -> Tz {
        match self {
            Self::Full(node) => node.kernel.registry().view().config.kernel.timezone,
            Self::Witness(witness) => witness.timezone(),
        }
    }

    /// What runs on every member.
    pub(crate) fn base(&self) -> &Base {
        match self {
            Self::Full(node) => &node.base,
            Self::Witness(witness) => &witness.base,
        }
    }

    /// Stop everything in the order that leaves no writer behind, waiting for `connections` on the
    /// way.
    pub(crate) async fn shutdown(&self, connections: impl Future<Output = ()>) -> Result<()> {
        match self {
            Self::Full(node) => node.shutdown(connections).await,
            Self::Witness(witness) => witness.shutdown(connections).await,
        }
    }
}

impl Base {
    /// Open the store of the home at `paths` and serve it over the node's link to the other
    /// members.
    ///
    /// The link is bound from the members' records alone, and the replica then runs over it.
    async fn start(paths: &Paths) -> Result<Self> {
        let opened = SpaceStore::open(paths.store())
            .await
            .map_err(|error| crate::home::guided(error.into()))?;
        let link = Arc::new(link(paths, &opened).await?);
        let space = opened.serve(link.clone(), Arc::new(MachineClock)).await?;
        Ok(Self {
            host: Host {
                build: HostBuild {
                    version: env!("CARGO_PKG_VERSION").into(),
                    revision: env!("ENCO_REVISION").into(),
                },
                home: paths.home.to_path_buf(),
                machine: enco_host::this_machine().await,
            },
            own_record: OwnRecord::new(space.clone(), link.clone()),
            space,
            link,
        })
    }
}

/// This node's link to the other members of its Space, by the newest records of them that the store
/// goes on seeing.
async fn link(paths: &Paths, store: &Opened) -> Result<IrohLink> {
    let keys = Keys::open(&paths.link_keys(), store.member())
        .context("open this node's keys for its link to the Space's other members")?;
    IrohLink::bind(keys, SPACE_VERSION, store.newest_nodes())
        .await
        .context("bind this node's link to the Space's other members")
}
