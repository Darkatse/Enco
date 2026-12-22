//! Why opening, founding or joining a store's database failed, and how a failure of the storage
//! engine or filesystem becomes a fault of the store.
use enco_kernel::StoreError;
use std::fmt::Display;

/// Why opening, founding or joining a store's database could not proceed.
#[derive(Debug, Clone, thiserror::Error)]
pub enum OpenStoreError {
    /// The authority uses another schema version; opening it never deletes or migrates data.
    #[error(
        "database schema version {found} does not match this Enco ({expected}); {}",
        if .found > .expected { "upgrade Enco" } else { "migrate the database by hand or recreate it" }
    )]
    SchemaVersion {
        /// Version recorded in the database.
        found: u32,
        /// Version understood by this binary.
        expected: u32,
    },
    /// Another store has the database open; a database is used by one at a time.
    #[error("the database is already open in another Enco")]
    InUse,
    /// The Space was founded at another version than this host speaks; nothing was changed.
    #[error("Space version {found} does not match this Enco ({expected})")]
    SpaceVersion {
        /// Version the Space records.
        found: u32,
        /// Version this binary speaks.
        expected: u32,
    },
    /// The store's Space has not been founded, and the store opens only a founded one.
    #[error("the store's Space is not founded")]
    NotFounded,
    /// The store was created to join a Space, and this node's own record has not reached it.
    #[error("the store was created to join a Space, and has not finished joining it")]
    JoinUnfinished,
    /// The store was created to found a Space of its own; a node joins one with a new store.
    #[error("the store was created to found a Space of its own, not to join one")]
    CreatedToFound,
    /// The store was created to join a Space; a node founds one with a new store.
    #[error("the store was created to join a Space, not to found one")]
    CreatedToJoin,
    /// The store's node was removed from its Space, which nothing takes back; its machine joins
    /// again as another node, with a new store.
    #[error("this node was removed from its Space")]
    Removed,
    /// This node's own store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Reading the Space's version and records failed: either another Space version or a storage fault.
#[derive(Debug)]
pub(in crate::store) enum FoundedError {
    /// The Space was founded at another version than this host speaks.
    SpaceVersion {
        /// Version the Space records.
        found: u32,
        /// Version this binary speaks.
        expected: u32,
    },
    /// Reading the database failed.
    Store(StoreError),
}

impl From<StoreError> for FoundedError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<FoundedError> for OpenStoreError {
    fn from(error: FoundedError) -> Self {
        match error {
            FoundedError::SpaceVersion { found, expected } => {
                Self::SpaceVersion { found, expected }
            }
            FoundedError::Store(error) => Self::Store(error),
        }
    }
}

impl FoundedError {
    /// Collapse into a runtime [`StoreError`]: an open store has already verified the Space
    /// version, so a mismatch afterwards is a storage fault.
    pub(in crate::store) fn into_store(self) -> StoreError {
        match self {
            Self::Store(error) => error,
            Self::SpaceVersion { found, expected } => {
                StoreError::backend(OpenStoreError::SpaceVersion { found, expected })
            }
        }
    }
}

/// A `Result` of the storage engine or filesystem, whose failure is a fault of the store.
pub(crate) trait BackendResult<T> {
    /// The value, or the failure as [`StoreError::Backend`].
    fn backend(self) -> Result<T, StoreError>;
}

impl<T, E: Display> BackendResult<T> for Result<T, E> {
    fn backend(self) -> Result<T, StoreError> {
        self.map_err(StoreError::backend)
    }
}
