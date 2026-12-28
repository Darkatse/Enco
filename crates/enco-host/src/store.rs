//! Enco's store: a SQLite database, with content-addressed files beside it for blobs and
//! components.
//!
//! It has two layers. [`SpaceStore`] is what every member keeps of its Space. [`FullNodeStore`],
//! the one implementation of the kernel's persistence port, adds the trees of Sessions on top.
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
mod forks;
mod forwarding;
mod holder;
mod log;
mod lookup;
pub(crate) mod manifest;
mod membership;
mod memories;
mod opening;
mod plans;
mod port;
mod registry;
mod roots;
mod rows;
mod schedules;
mod secrets;
mod session_exchange;
mod sessions;
mod space;
mod subtree;
#[cfg(test)]
mod test_link;
mod tree_commits;

use crate::{following::Following, sqlite::Ordered};
pub(crate) use baselines::{BaselineEntry, HomeBaselines};
use changes::ChangeSenders;
pub use consensus::{KnownNodes, Quorums};
pub use content::{CONTENT_MAX_BYTES, blob_path};
use copies::Copies;
use database::Database;
pub use database::{CreatedTo, JoinAs};
use enco_core::{Member, ProfileName, SessionId, SessionName, WorkingDir};
use enco_kernel::StoreError;
pub(crate) use error::BackendResult;
pub(in crate::store) use error::FoundedError;
pub use error::OpenStoreError;
pub(crate) use exchange::encoded;
use forwarding::Forwarding;
use lookup::Troubles;
pub use manifest::{InvalidManifest, InvalidSourcePath, Manifest, SourcePath};
pub(crate) use membership::MemberChange;
pub use membership::{DeclarationRefused, Entrant, JoinRefused, StillVotes, TicketRefused};
pub use opening::{Join, Joining, Opened, StorePaths};
pub(in crate::store) use rows::{encode, signed};
pub(crate) use secrets::{Outdated, SecretRecipient, StoredSecrets};
pub(crate) use session_exchange::{HoldQuestion, HostQuestion, TreeProfiles};
use session_exchange::{SessionExchange, Trees};
pub use space::SpaceStore;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

/// The store of a full node: what every member keeps of the Space, and beside it the trees of
/// Sessions.
///
/// They are in one database: the trees this node holds, and its copies of those that others hold.
pub struct FullNodeStore {
    space: Arc<SpaceStore>,
    /// This node, as secrets are sealed to it.
    as_recipient: SecretRecipient,
    /// The database of `space`.
    pub(crate) database: Ordered<Database>,
    /// Where the database tells which Sessions it changed.
    change_senders: ChangeSenders,
    /// What talks with the other nodes about Sessions.
    sessions: Arc<SessionExchange>,
    /// This node's copies of the trees other nodes hold.
    copies: Arc<Copies>,
    /// What hands the inputs accepted here to the nodes that hold their Sessions.
    forwarding: Arc<Forwarding>,
    /// The tasks that answer the other nodes through `sessions`, keep `copies` in step with their
    /// holders, and run `forwarding`.
    following: [Following; 3],
    /// Where a Session that starts on this node or comes to it works until the owner changes it.
    default_working_dir: WorkingDir,
}

impl FullNodeStore {
    /// The store of the full node of `space`; a root created through it starts in `workspace`.
    ///
    /// From then on it answers what the other nodes ask of trees, follows those they hold, and
    /// hands them the inputs for their Sessions. Fails for a witness, which has no trees.
    pub async fn over(space: Arc<SpaceStore>, workspace: PathBuf) -> Result<Self, StoreError> {
        let full = space.member.as_full();
        let full =
            full.ok_or_else(|| StoreError::backend("a witness has no store for Sessions"))?;
        let default_working_dir = WorkingDir::new(full.node, workspace).backend()?;
        let as_recipient = full.into();
        let database = space.database.clone();
        let change_senders = database
            .run(|database| database.change_senders.clone())
            .await
            .backend()?;
        let trees = Trees::new(database.clone(), change_senders.tree.clone());
        let sessions = SessionExchange::new(Arc::clone(&space.exchange), trees);
        let copies = Arc::new(Copies::new(&space, Arc::clone(&sessions)));
        let forwarding = Arc::new(Forwarding::new(
            &space,
            Arc::clone(&sessions),
            change_senders.clone(),
        ));
        Ok(Self {
            following: [
                Arc::clone(&sessions).answer_questions(),
                Arc::clone(&copies).follow(),
                Arc::clone(&forwarding).start(),
            ],
            space,
            as_recipient,
            database,
            change_senders,
            sessions,
            copies,
            forwarding,
            default_working_dir,
        })
    }

    /// What this node keeps of the Space, as every member does.
    pub fn space(&self) -> &Arc<SpaceStore> {
        &self.space
    }

    /// This node's member record, as it was when the store opened.
    pub fn member(&self) -> &Member {
        self.space.member()
    }

    /// What went wrong between this node and the trees other nodes hold, as it stands now.
    fn troubles(&self) -> Troubles {
        Troubles {
            stopped: self.copies.stopped(),
            held_up: self.forwarding.held_up(),
        }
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

    /// Stop what goes on between this node and the others for their trees, then close `space`.
    ///
    /// It returns once every task of each has ended and let go of the database. Call it last, once
    /// everything that writes to the store has stopped. The database can be opened again as soon as
    /// this store is then dropped. Fails when one of them had panicked, after the same wait.
    pub async fn close(&self) -> Result<(), StoreError> {
        let [answering, copying, forwarding] = &self.following;
        let (answering, copying, forwarding) = tokio::join!(
            answering.shutdown(),
            copying.shutdown(),
            forwarding.shutdown()
        );
        self.space.close().await?;
        answering.and(copying).and(forwarding).backend()
    }
}
