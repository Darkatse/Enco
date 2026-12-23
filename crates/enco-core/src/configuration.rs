use crate::ContentHash;
use serde::{Deserialize, Serialize};

/// The content of one configuration file, `config.toml` or a node's `node/config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Configuration {
    /// Content address of the exact file, including comments.
    pub source: ContentHash,
    /// Complete configuration content; what it declares is derived by the tables' owners.
    pub document: serde_json::Value,
}
