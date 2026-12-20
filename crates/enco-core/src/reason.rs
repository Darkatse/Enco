//! The line that explains an intentional change to registered behavior.
use serde::{Deserialize, Serialize};

/// A nonempty, bounded line explaining an intentional change.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Reason(String);

impl Reason {
    /// Maximum number of Unicode characters in a registration reason.
    pub const MAX_CHARS: usize = 512;

    /// The original explanation, without normalization.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Reserved marker in suggested calls; it is never an acceptable registration reason.
pub const REASON_PLACEHOLDER: &str = "<why>";

/// A reason that cannot be stored as a single bounded line.
#[derive(Debug, thiserror::Error)]
pub enum InvalidReason {
    /// The caller has not replaced the suggested-call marker.
    #[error("Replace {REASON_PLACEHOLDER} with your reason.")]
    Placeholder,
    /// A reason must fit on one bounded, nonempty line.
    #[error(
        "reason must be a nonempty line of at most {} characters",
        Reason::MAX_CHARS
    )]
    Line,
}

impl std::str::FromStr for Reason {
    type Err = InvalidReason;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.trim() == REASON_PLACEHOLDER {
            return Err(InvalidReason::Placeholder);
        }
        if text.trim().is_empty()
            || text.contains(['\r', '\n'])
            || text.chars().count() > Self::MAX_CHARS
        {
            return Err(InvalidReason::Line);
        }
        Ok(Self(text.to_owned()))
    }
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl schemars::JsonSchema for Reason {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Reason".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "minLength": 1, "maxLength": Self::MAX_CHARS })
    }
}

impl<'de> Deserialize<'de> for Reason {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::Reason;

    #[test]
    fn reasons_are_bounded_nonempty_lines_at_the_json_boundary() {
        for text in [
            "",
            "  ",
            super::REASON_PLACEHOLDER,
            "one\ntwo",
            "one\rtwo",
            &"字".repeat(Reason::MAX_CHARS + 1),
        ] {
            assert!(serde_json::from_value::<Reason>(serde_json::json!(text)).is_err());
        }
        let text = "字".repeat(Reason::MAX_CHARS);
        assert!(
            matches!(serde_json::from_value::<Reason>(serde_json::json!(text)), Ok(reason) if reason.as_str() == text)
        );
    }
}
