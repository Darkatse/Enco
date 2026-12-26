//! What is remembered of the owner, the same on every node of the Space.
use crate::{DateTime, MemoryId, Utc};
use serde::{Deserialize, Serialize};

/// What a memory says: a nonempty text of bounded length, with no whitespace around it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Statement(String);

impl Statement {
    /// Maximum number of Unicode characters in a statement.
    pub const MAX_CHARS: usize = 2_000;

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A text that no memory can say.
#[derive(Debug, thiserror::Error)]
#[error(
    "a memory's text must be nonempty and at most {} characters",
    Statement::MAX_CHARS
)]
pub struct InvalidStatement;

impl std::str::FromStr for Statement {
    type Err = InvalidStatement;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > Self::MAX_CHARS {
            return Err(InvalidStatement);
        }
        Ok(Self(text.to_owned()))
    }
}

impl std::fmt::Display for Statement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl schemars::JsonSchema for Statement {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Statement".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "minLength": 1, "maxLength": Self::MAX_CHARS })
    }
}

impl<'de> Deserialize<'de> for Statement {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// A durable fact about the owner, as the Space's control plane records it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Memory {
    /// Its identity, kept through corrections and never given to another memory.
    pub id: MemoryId,
    /// What it says now.
    pub text: Statement,
    /// Whether every Round is offered it; the others are offered only when they are recalled.
    pub pinned: bool,
    /// When it was saved, by the clock of the node it was saved on.
    pub created_at: DateTime<Utc>,
    /// When it was saved or last corrected, by the clock of the node that did so.
    pub updated_at: DateTime<Utc>,
    /// One when it is saved and one more with each correction, so it tells what an index covers.
    pub rev: u64,
}

#[cfg(test)]
mod tests {
    use super::Statement;

    #[test]
    fn a_statement_is_trimmed_nonempty_and_bounded_at_the_json_boundary() {
        let read = |text: &str| serde_json::from_value::<Statement>(serde_json::json!(text));
        assert_eq!(read(" likes tea\n").unwrap().as_str(), "likes tea");
        let longest = "字".repeat(Statement::MAX_CHARS);
        assert_eq!(read(&longest).unwrap().as_str(), longest);
        for refused in ["", " \n", &format!("{longest}字")] {
            assert!(read(refused).is_err());
        }
    }
}
