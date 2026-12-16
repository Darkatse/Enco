//! How a store comes to open: founding its Space, and opening a founded one.
use super::*;

/// What a node brings to the Space it founds besides its identity.
#[derive(Debug, Clone)]
pub struct Founder {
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

impl SqliteStore {
    /// Open the authority of a founded Space and start this node's voter in its control plane.
    ///
    /// A root created through this store starts in `workspace` on this node. Fails with
    /// [`StoreError::NotFounded`] when the Space was never founded, which [`SqliteStore::found`]
    /// does: a store without a database is refused before anything is created, and a founding
    /// that a crash left committed counts. Fails as well when another store has the database
    /// open, or when the database has another schema version, or its Space another version,
    /// than this host speaks.
    pub async fn open(paths: StorePaths, workspace: PathBuf) -> Result<Self, StoreError> {
        // Founding creates the database, so one that does not exist was never founded.
        if !exists(&paths).await? {
            return Err(StoreError::NotFounded);
        }
        let (database, node) = database(&paths).await?;
        let consensus = Consensus::start(&database, node).await?;
        let admitted = async {
            // The voter has recovered, so a founding that a crash left committed is applied.
            let member = member_of(&database, node)
                .await?
                .ok_or(StoreError::NotFounded)?;
            let default_working_dir = WorkingDir::new(node, workspace).map_err(backend)?;
            Ok((member, default_working_dir))
        }
        .await;
        match admitted {
            Ok((member, default_working_dir)) => Ok(Self {
                consensus,
                database,
                paths,
                member,
                default_working_dir,
            }),
            Err(refused) => stopped(&consensus, Err(refused)).await,
        }
    }

    /// Make sure the Space of the store at `paths` is founded; returns this node's member
    /// record as the Space holds it.
    ///
    /// A founded Space is left as it is: no voter runs, nothing is written and `founder` is not
    /// asked, so the record may differ from what `founder` would give. Otherwise this node
    /// founds the Space as its first member with what `founder` gives, and the voter has stopped
    /// when this returns. A new database is created only once `founder` has given its answer,
    /// and a founding that a crash left committed is recovered, not repeated. Fails like
    /// [`SqliteStore::open`] when the database is in use or of another version.
    pub async fn found<E: From<StoreError>>(
        paths: &StorePaths,
        founder: impl FnOnce() -> Result<Founder, E>,
    ) -> Result<Member, E> {
        if exists(paths).await? {
            return found_in(paths, founder).await;
        }
        // Nothing is created for a founder that cannot be given.
        let founder = founder()?;
        found_in(paths, || Ok(founder)).await
    }
}

/// Found the Space of the database at `paths`, which is created when it is new, unless the
/// Space is founded; `founder` is asked only when this founds it.
async fn found_in<E: From<StoreError>>(
    paths: &StorePaths,
    founder: impl FnOnce() -> Result<Founder, E>,
) -> Result<Member, E> {
    let (database, node) = database(paths).await?;
    if let Some(member) = member_of(&database, node).await? {
        return Ok(member);
    }
    // The tables hold no founding; the voter's recovery applies one a crash left committed.
    let consensus = Consensus::start(&database, node).await?;
    let founded = async {
        if let Some(member) = member_of(&database, node).await? {
            return Ok(member);
        }
        let Founder {
            name,
            sealing_key,
            identity_key,
            endpoint,
            addresses,
        } = founder()?;
        let founder = Member {
            node,
            name,
            sealing_key,
            identity_key,
            endpoint,
            addresses,
        };
        consensus.submit(Command::found(founder)).await?;
        let member = member_of(&database, node)
            .await?
            .ok_or_else(|| backend("the founding was applied and the Space is not founded"))?;
        Ok(member)
    }
    .await;
    stopped(&consensus, founded).await
}

/// Whether the store at `paths` has a database, which founding creates.
async fn exists(paths: &StorePaths) -> Result<bool, StoreError> {
    tokio::fs::try_exists(&paths.db).await.map_err(backend)
}

/// Create the store's directories and open its database, creating the schema and the node
/// identity when it is new.
async fn database(paths: &StorePaths) -> Result<(Ordered<Database>, NodeId), StoreError> {
    if let Some(parent) = paths.db.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(backend)?;
    }
    tokio::fs::create_dir_all(&paths.blobs)
        .await
        .map_err(backend)?;
    tokio::fs::create_dir_all(&paths.artifacts)
        .await
        .map_err(backend)?;
    let db = paths.db.clone();
    let (database, node) = tokio::task::spawn_blocking(move || database::open(&db))
        .await
        .map_err(backend)??;
    Ok((Ordered::new(database), node))
}

/// The member record of `node`, whose store this is; none while its Space is not founded.
async fn member_of(
    database: &Ordered<Database>,
    node: NodeId,
) -> Result<Option<Member>, StoreError> {
    database
        .run(move |database| control::member(&database.connection, node))
        .await
        .map_err(backend)?
}

/// Stop the voter and give `outcome`, whose own failure is reported before one of stopping.
async fn stopped<T, E: From<StoreError>>(
    consensus: &Consensus,
    outcome: Result<T, E>,
) -> Result<T, E> {
    let stopped = consensus.stop().await;
    let value = outcome?;
    stopped?;
    Ok(value)
}
