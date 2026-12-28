//! The store's content-addressed files, as whoever reads or fetches them speaks of them.

/// Which of the store's two kinds of content-addressed files an address is of.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    /// Component bytes, removed once nothing retains them.
    Artifact,
    /// Bytes that are kept, such as a source file or a configuration original.
    Blob,
}

impl std::fmt::Display for ContentKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Artifact => f.write_str("artifact"),
            Self::Blob => f.write_str("blob"),
        }
    }
}

/// Whether a content fetch waits for members this node does not reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchWait {
    /// The other members are asked once, and the fetch fails when none of them gave the bytes.
    Never,
    /// While some member is not reached, the members are asked again after each pause, for a
    /// while from the start of the fetch.
    ForUnreached,
}
