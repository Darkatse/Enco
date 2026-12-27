//! The version of what the nodes of one Space share.

/// The version of everything the nodes of one Space share: commands, decisions and their effect.
///
/// A host speaks one version, so commands and the values decisions read carry none; a Space
/// records the version of the host that founded it. It advances whenever a shared format or a
/// decision changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct SpaceVersion(pub u32);

/// The version this code speaks, which founding a Space records.
pub const SPACE_VERSION: SpaceVersion = SpaceVersion(6);
