//! Enco's store, the one implementation of the kernel's persistence port: a SQLite database, with
//! content-addressed files beside it for blobs and components.
mod accept;
mod baselines;
mod changes;
mod commit;
mod connections;
mod consensus;
mod content;
mod control;
mod copies;
mod database;
mod error;
mod evidence;
mod exchange;
mod forwarding;
mod log;
mod lookup;
pub(crate) mod manifest;
mod membership;
mod opening;
mod plans;
mod port;
mod registry;
mod roam;
mod roots;
mod rows;
mod schedules;
mod secrets;
mod sessions;
mod subtree;
mod tree_commits;

use crate::{following::Following, sqlite::Ordered};
pub(crate) use baselines::{BaselineEntry, HomeBaselines};
use changes::ChangeSenders;
pub use consensus::KnownNodes;
use consensus::{Consensus, Published};
use content::Contents;
pub use content::{CONTENT_MAX_BYTES, blob_path};
use copies::Copies;
pub use database::CreatedTo;
use database::Database;
use enco_core::{Member, ProfileName, SessionId, SessionName, WorkingDir};
use enco_kernel::StoreError;
pub(crate) use error::BackendResult;
pub(in crate::store) use error::FoundedError;
pub use error::OpenStoreError;
use exchange::Exchange;
pub(crate) use exchange::{HoldQuestion, Question, TreeProfiles};
use forwarding::Forwarding;
use lookup::Troubles;
pub use manifest::{InvalidManifest, InvalidSourcePath, Manifest, SourcePath};
pub(crate) use membership::MemberChange;
pub use membership::{Entrant, JoinRefused, RelayTaken, StillVotes, TicketRefused};
pub use opening::{Join, Joining, Opened, StorePaths};
pub(in crate::store) use rows::{encode, signed};
pub(crate) use secrets::{Outdated, StoredSecrets};
use std::{collections::BTreeMap, sync::Arc};

/// Enco's store: the SQLite database, with the content files and the node's membership that go
/// with it.
///
/// It also runs this node's replica of the Space's control plane, whose log and records live in
/// the same database.
pub struct SqliteStore {
    pub(crate) database: Ordered<Database>,
    consensus: Consensus,
    /// What talks with the other members: content this node lacks is fetched through it.
    exchange: Arc<Exchange>,
    published: Published,
    /// Where the database tells which Sessions it changed.
    change_senders: ChangeSenders,
    contents: Arc<Contents>,
    /// This node's copies of the trees other nodes hold.
    copies: Arc<Copies>,
    /// What hands the inputs accepted here to the nodes that hold their Sessions.
    forwarding: Arc<Forwarding>,
    /// The tasks that keep `copies` in step with their holders and run `forwarding`.
    following: [Following; 2],
    /// This node's record in the Space, as it was when the store opened; a node keeps its name.
    member: Member,
    /// What this store's database was created to do: found a Space or join one.
    created_to: CreatedTo,
    /// Where a Session that starts on this node or comes to it works until the owner changes it.
    default_working_dir: WorkingDir,
}

impl SqliteStore {
    /// This node's member record, as it was when the store opened.
    pub fn member(&self) -> &Member {
        &self.member
    }

    /// What this store's database was created to do: found a Space or join one.
    pub fn created_to(&self) -> CreatedTo {
        self.created_to
    }

    /// What went wrong between this node and the trees other nodes hold, as it stands now.
    fn troubles(&self) -> Troubles {
        Troubles {
            stopped: self.copies.stopped(),
            held_up: self.forwarding.held_up(),
        }
    }

    /// Whether this node's copy of the tree of `root` stopped, until Enco restarts.
    pub(crate) fn copy_stopped(&self, root: SessionId) -> bool {
        self.copies.stopped().contains_key(&root)
    }

    /// The profiles that the tree of `root` uses as this node has it, each with one of the Sessions
    /// that use it; those that the commands waiting here name count too.
    pub(crate) async fn profiles_in_tree(
        &self,
        root: SessionId,
    ) -> Result<BTreeMap<ProfileName, SessionName>, StoreError> {
        self.database
            .read(move |connection| sessions::profiles_in_tree(connection, root))
            .await
    }

    /// Wait until this node knows that it was removed from its Space.
    ///
    /// It learns so from its own log, or from a member that says so over the link. Its store is
    /// then not opened again: every later try fails with [`OpenStoreError::Removed`].
    pub async fn removed(&self) {
        self.published.removed().cancelled().await;
    }

    /// Stop what reaches the other nodes for their trees, then this node's replica.
    ///
    /// It returns once every task of each has ended and let go of the database. Call it last, once
    /// everything that writes to the store has stopped. The database can be opened again as soon as
    /// this store is then dropped. Fails when one of them, or an answer to another member, had
    /// panicked, after the same wait.
    pub async fn close(&self) -> Result<(), StoreError> {
        let [copying, forwarding] = &self.following;
        let ended = tokio::join!(copying.shutdown(), forwarding.shutdown());
        self.consensus.stop().await?;
        ended.0.and(ended.1).backend()
    }
}
