//! How a store comes to serve: founding its Space or joining one, then opening its database and
//! starting this node's replica over the link to the other members.
use super::{
    BackendResult, KnownNodes, OpenStoreError, SqliteStore,
    consensus::{AppliedSpace, Consensus, Published},
    content::Contents,
    copies::Copies,
    database::{self, CreatedTo, Database},
    exchange::{Exchange, Trees},
};
use crate::{
    link::{Link, Unlinked},
    sqlite::Ordered,
};
use enco_core::*;
use enco_kernel::{StoreError, SubmitError};
use enco_space::{Command, MemberRecord};
use rusqlite::Connection;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Files owned by the persistence adapter.
pub struct StorePaths {
    /// SQLite authority.
    pub db: PathBuf,
    /// Content-addressed files the Agent and the owner read by path; removable history.
    pub blobs: PathBuf,
    /// Retained content-addressed components.
    pub artifacts: PathBuf,
}

/// What a node brings to a Space besides its identity, whether it founds the Space or joins
/// it.
#[derive(Debug, Clone)]
pub struct Entrant {
    /// The node's name in the Space.
    pub name: NodeName,
    /// The public half of the key pair the node receives secrets with.
    pub sealing_key: SealingKey,
    /// The public half of the key pair the node proves itself with to other members.
    pub identity_key: IdentityKey,
    /// What other members address the node's end of a connection by.
    pub endpoint: EndpointId,
    /// Where other members can dial the node.
    pub addresses: Addresses,
}

impl Entrant {
    /// The record of `node` that brings this; it runs no relay until it declares one.
    pub fn member(self, node: NodeId) -> Member {
        let Self {
            name,
            sealing_key,
            identity_key,
            endpoint,
            addresses,
        } = self;
        Member {
            node,
            name,
            sealing_key,
            identity_key,
            endpoint,
            addresses,
            relay: None,
        }
    }
}

/// The store of a member, with its database open and its replica not started.
///
/// It gives what the node's link to the other members is bound from; [`Opened::serve`] then
/// starts the replica over that link.
pub struct Opened {
    database: Ordered<Database>,
    paths: StorePaths,
    member: Member,
    created_to: CreatedTo,
    published: Published,
}

/// The store of a node that joins a Space, with its database open and its replica not started.
pub struct Joining {
    database: Ordered<Database>,
    contents: Arc<Contents>,
    own: Member,
    published: Published,
}

/// How far a store created to join a Space has come.
pub enum Join {
    /// The node has joined: the database holds its record.
    Joined(Member),
    /// The node has not joined yet; its store takes the Space's log.
    Underway(Joining),
}

impl SqliteStore {
    /// Open the database of a store whose node is a member of its Space.
    ///
    /// Nothing is written. Fails with [`OpenStoreError::NotFounded`] when the store has no
    /// database or its Space was never founded, which [`SqliteStore::found`] does and recovers,
    /// and with [`OpenStoreError::JoinUnfinished`] when the database was created to join a Space
    /// and does not hold its node's record yet. Fails with [`OpenStoreError::Removed`] once the
    /// node knows that it was removed from its Space. Fails as well when another store has the
    /// database open, or when the database has another schema version, or its Space another
    /// version, than this host speaks.
    pub async fn open(paths: StorePaths) -> Result<Opened, OpenStoreError> {
        // Founding and joining create the database, so one that does not exist did neither.
        if !exists(&paths).await? {
            return Err(OpenStoreError::NotFounded);
        }
        let (database, node) = database(&paths).await?;
        let (member, created_to, published) = read(&database, move |connection| {
            let tx = connection.transaction().backend()?;
            let space = AppliedSpace::read(&tx)?;
            let (member, created_to) =
                member_in(&tx, &space, node)?.ok_or(OpenStoreError::NotFounded)?;
            Ok((member, created_to, Published::from_space(space)))
        })
        .await?;
        Ok(Opened {
            database,
            paths,
            member,
            created_to,
            published,
        })
    }

    /// Make sure the Space of the store at `paths` is founded; returns this node's member
    /// record as the Space holds it.
    ///
    /// A founded Space is left as it is: no replica runs, nothing is written and `entrant` is
    /// not asked, so the record may differ from what `entrant` would give. Otherwise this node
    /// founds the Space as its first member with what `entrant` gives, and the replica has
    /// stopped when this returns. A new database is created only once `entrant` has given its
    /// answer, and a founding that a crash left committed is recovered, not repeated. Fails like
    /// [`SqliteStore::open`] when the database is in use or of another version, with
    /// [`OpenStoreError::JoinUnfinished`] when it was created to join a Space it has not finished
    /// joining, and with [`OpenStoreError::CreatedToJoin`] when it has: a store created to join is
    /// not founded.
    pub async fn found<E: From<OpenStoreError>>(
        paths: &StorePaths,
        entrant: impl FnOnce() -> Result<Entrant, E>,
    ) -> Result<Member, E> {
        if exists(paths).await.map_err(OpenStoreError::from)? {
            return found_in(paths, entrant).await;
        }
        // Nothing is created for an entrant that cannot be given.
        let entrant = entrant()?;
        found_in(paths, || Ok(entrant)).await
    }

    /// Open the database of a store whose node joins a Space, creating it with a new node
    /// identity when the store has none; how far the join has come.
    ///
    /// `entrant` is asked first when the store has no database, and nothing is created when it
    /// cannot answer; it is asked again while the join is under way, and the node keeps the
    /// identity the database holds. It is not asked at all when the database was created to
    /// found a Space, which fails with [`OpenStoreError::CreatedToFound`], nor when the database
    /// already holds the node's record, which is then the answer. Fails like
    /// [`SqliteStore::open`] when the database is in use or of another version.
    pub async fn joining<E: From<OpenStoreError>>(
        paths: &StorePaths,
        entrant: impl FnOnce() -> Result<Entrant, E>,
    ) -> Result<Join, E> {
        if exists(paths).await.map_err(OpenStoreError::from)? {
            return joining_in(paths, entrant).await;
        }
        // Nothing is created for an entrant that cannot be given.
        let entrant = entrant()?;
        joining_in(paths, || Ok(entrant)).await
    }
}

impl Opened {
    /// This node's record in the Space, as the database holds it.
    pub fn member(&self) -> &Member {
        &self.member
    }

    /// The nodes the Space has records of, as the store goes on applying them.
    pub fn nodes(&self) -> watch::Receiver<Arc<KnownNodes>> {
        self.published.nodes()
    }

    /// Start this node's replica of the Space's control plane, which reaches the other members
    /// over `link`.
    ///
    /// A root created through the store starts in `workspace` on this node. On the node that
    /// founded the Space this returns once its replica leads and the database reflects
    /// everything committed before. On a node that joined, the replica takes the log as the
    /// leader sends it, and the database may lag behind what the Space has decided.
    pub async fn serve(
        self,
        link: Arc<dyn Link>,
        workspace: PathBuf,
    ) -> Result<SqliteStore, StoreError> {
        let Self {
            database,
            paths,
            member,
            created_to,
            published,
        } = self;
        let default_working_dir = WorkingDir::new(member.node, workspace).backend()?;
        let contents = Arc::new(Contents::new(&paths));
        let trees = Trees::over(&database).await?;
        let exchange = Exchange::new(
            link,
            member.node,
            published.nodes(),
            contents.clone(),
            trees,
        );
        let consensus = Consensus::start(
            &database,
            member.node,
            created_to,
            Arc::clone(&exchange),
            published.clone(),
            contents.clone(),
        )
        .await?;
        let change_senders = database
            .run(|database| database.change_senders.clone())
            .await
            .backend()?;
        let copies = Arc::new(Copies::new(
            member.node,
            database.clone(),
            contents.clone(),
            Arc::clone(&exchange),
            published.applied(),
        ));
        Ok(SqliteStore {
            following: Arc::clone(&copies).follow(),
            copies,
            change_senders,
            database,
            consensus,
            exchange,
            published,
            contents,
            member,
            created_to,
            default_working_dir,
        })
    }
}

impl Joining {
    /// The record this node asks the Space to hold.
    pub fn own(&self) -> &Member {
        &self.own
    }

    /// Take the Space's log over `link` until this node's database holds the node's own
    /// record, and return that record; none when `give_up` is cancelled first.
    ///
    /// The replica has stopped and let go of the database when this returns. What it took
    /// stays: a join given up is taken up again by calling this on the store once more. Fails
    /// with [`OpenStoreError::Removed`] when the node learns first that it was removed again, and
    /// with [`OpenStoreError::Store`], carrying the replica's own reason, when the replica stops
    /// before the record is held.
    pub async fn follow(
        self,
        link: Arc<dyn Link>,
        give_up: &CancellationToken,
    ) -> Result<Option<Member>, OpenStoreError> {
        let Self {
            database,
            contents,
            own,
            published,
        } = self;
        let node = own.node;
        let mut nodes = published.nodes();
        let removed = published.removed().clone();
        let own_member = |nodes: &Arc<KnownNodes>| {
            let mut members = nodes.members.iter();
            members.find(|member| member.node == node).cloned()
        };
        let trees = Trees::over(&database).await?;
        let exchange = Exchange::new(link, node, published.nodes(), contents.clone(), trees);
        let consensus = Consensus::start(
            &database,
            node,
            CreatedTo::Join,
            exchange,
            published,
            contents,
        )
        .await?;
        let held = |nodes: &Arc<KnownNodes>| own_member(nodes).is_some();
        let member = tokio::select! {
            biased;
            Ok(nodes) = nodes.wait_for(held) => Ok(own_member(&nodes)),
            () = removed.cancelled() => Err(OpenStoreError::Removed),
            reason = consensus.ended() => Err(StoreError::backend(reason).into()),
            () = give_up.cancelled() => Ok(None),
        };
        stopped(&consensus, member).await
    }
}

/// Found the Space of the database at `paths`, which is created when it is new, unless the
/// Space is founded; `entrant` is asked only when this founds it.
async fn found_in<E: From<OpenStoreError>>(
    paths: &StorePaths,
    entrant: impl FnOnce() -> Result<Entrant, E>,
) -> Result<Member, E> {
    let (database, node) = database(paths).await?;
    let own_member = move |connection: &mut Connection| match member(connection, node)? {
        Some((_, CreatedTo::Join)) => Err(OpenStoreError::CreatedToJoin),
        Some((member, CreatedTo::Found)) => Ok(Some(member)),
        None => Ok(None),
    };
    if let Some(member) = read(&database, own_member).await? {
        return Ok(member);
    }
    // The tables hold no founding; the replica's recovery applies one a crash left committed.
    let published = read(&database, |connection| {
        database::create_to(connection, CreatedTo::Found)?;
        Ok(Published::read(connection)?)
    })
    .await?;
    let unlinked = Arc::new(Unlinked);
    let contents = Arc::new(Contents::new(paths));
    let trees = Trees::over(&database).await.map_err(OpenStoreError::from)?;
    let exchange = Exchange::new(unlinked, node, published.nodes(), contents.clone(), trees);
    let consensus = Consensus::start(
        &database,
        node,
        CreatedTo::Found,
        exchange,
        published,
        contents,
    )
    .await
    .map_err(OpenStoreError::from)?;
    let founded = async {
        if let Some(member) = read(&database, own_member).await? {
            return Ok(member);
        }
        let founder = entrant()?.member(node);
        // This node is the only voter on its founding, so a founding the control plane did not
        // decide is a fault of this store.
        consensus
            .submit(Command::found(founder))
            .await
            .map_err(|error| match error {
                SubmitError::Store(error) => OpenStoreError::Store(error),
                SubmitError::Control(error) => OpenStoreError::Store(StoreError::backend(error)),
            })?;
        let member = read(&database, own_member).await?.ok_or_else(|| {
            OpenStoreError::Store(StoreError::backend(
                "the founding was applied and the Space is not founded",
            ))
        })?;
        Ok(member)
    }
    .await;
    stopped(&consensus, founded).await
}

/// Open the database of a store whose node joins a Space, creating it when it is new; `entrant`
/// is asked only while the join is under way.
async fn joining_in<E: From<OpenStoreError>>(
    paths: &StorePaths,
    entrant: impl FnOnce() -> Result<Entrant, E>,
) -> Result<Join, E> {
    let (database, node) = database(paths).await?;
    let published = read(&database, move |connection| {
        match database::create_to(connection, CreatedTo::Join)? {
            CreatedTo::Join => Ok(Published::read(connection)?),
            CreatedTo::Found => Err(OpenStoreError::CreatedToFound),
        }
    })
    .await?;
    let record = published
        .nodes()
        .borrow()
        .members
        .iter()
        .find(|member| member.node == node)
        .cloned();
    match record {
        Some(member) => Ok(Join::Joined(member)),
        None => {
            let own = entrant()?.member(node);
            Ok(Join::Underway(Joining {
                database,
                contents: Arc::new(Contents::new(paths)),
                own,
                published,
            }))
        }
    }
}

/// Whether the store at `paths` has a database, which founding and joining create.
async fn exists(paths: &StorePaths) -> Result<bool, StoreError> {
    tokio::fs::try_exists(&paths.db).await.backend()
}

/// Create the store's directories and open its database, creating the schema and the node
/// identity when it is new.
///
/// Opening, founding and joining all pass here, so a node that knows it was removed from its
/// Space does none of them: it fails with [`OpenStoreError::Removed`].
async fn database(paths: &StorePaths) -> Result<(Ordered<Database>, NodeId), OpenStoreError> {
    if let Some(parent) = paths.db.parent() {
        tokio::fs::create_dir_all(parent).await.backend()?;
    }
    tokio::fs::create_dir_all(&paths.blobs).await.backend()?;
    tokio::fs::create_dir_all(&paths.artifacts)
        .await
        .backend()?;
    let db = paths.db.clone();
    let (database, node) = tokio::task::spawn_blocking(move || {
        let (database, node) = database::open(&db)?;
        match database::is_removed(&database.connection)? {
            true => Err(OpenStoreError::Removed),
            false => Ok((database, node)),
        }
    })
    .await
    .backend()??;
    Ok((Ordered::new(database), node))
}

async fn read<T: Send + 'static>(
    database: &Ordered<Database>,
    read: impl FnOnce(&mut Connection) -> Result<T, OpenStoreError> + Send + 'static,
) -> Result<T, OpenStoreError> {
    database
        .run(move |database| read(&mut database.connection))
        .await
        .backend()?
}

/// The member record of `node`, whose database this is, and what the database was created to
/// do.
///
/// None while the database has founded no Space and was not created to join one. A database
/// created to join a Space holds the record once the node has joined, and fails with
/// [`OpenStoreError::JoinUnfinished`] before. A founded Space's store belongs to its founder, so
/// one without that record is at fault. Fails as well when the Space has another version than
/// this host speaks.
fn member(
    connection: &mut Connection,
    node: NodeId,
) -> Result<Option<(Member, CreatedTo)>, OpenStoreError> {
    let tx = connection.transaction().backend()?;
    let space = AppliedSpace::read(&tx)?;
    member_in(&tx, &space, node)
}

/// As [`member`] reads it, from `space`, which the caller's transaction read.
fn member_in(
    connection: &Connection,
    space: &AppliedSpace,
    node: NodeId,
) -> Result<Option<(Member, CreatedTo)>, OpenStoreError> {
    let founded = space.records.is_some();
    let record = space
        .records
        .iter()
        .flatten()
        .filter_map(MemberRecord::current)
        .find(|member| member.node == node)
        .cloned();
    match (record, database::created_to(connection)?) {
        (Some(member), Some(created_to)) => Ok(Some((member, created_to))),
        (None, Some(CreatedTo::Join)) => Err(OpenStoreError::JoinUnfinished),
        (None, Some(CreatedTo::Found) | None) if !founded => Ok(None),
        (None, Some(CreatedTo::Found) | None) => Err(StoreError::backend(format!(
            "node {node} is not a member of the Space its store founded"
        ))
        .into()),
        (Some(_), None) => Err(StoreError::backend(
            "the database holds its node's record, and not what it was created to do",
        )
        .into()),
    }
}

/// Stop the replica and give `outcome`, whose own failure is reported before one of stopping.
async fn stopped<T, E: From<OpenStoreError>>(
    consensus: &Consensus,
    outcome: Result<T, E>,
) -> Result<T, E> {
    let stopped = consensus.stop().await;
    let value = outcome?;
    stopped.map_err(OpenStoreError::from)?;
    Ok(value)
}
