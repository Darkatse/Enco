//! What a channel account goes by, wherever something of it is kept.
use serde::{Deserialize, Serialize};
use std::fmt;

/// An account of a messaging service, such as a bot: `<protocol>:<account>`.
///
/// Its state, who holds it and the identities of what it brings go by this, and not by the name
/// that configuration gives it: another name or token leaves them as they are, and another account
/// has its own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChannelAccount(String);

impl ChannelAccount {
    /// The account that is `account` to `protocol`, whose name has no colon.
    pub fn new(protocol: &str, account: &str) -> Self {
        Self(format!("{protocol}:{account}"))
    }

    /// The account as text, which names it wherever it is stored.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ChannelAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
