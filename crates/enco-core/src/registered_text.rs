//! The text of a one-file unit of intent, as a registration carries it.
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The text of a file that is registered as it stands: a file of standing instructions, or the
/// README of a node.
///
/// A registration carries the text itself, so the text is bounded.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RegisteredText(Arc<str>);

impl RegisteredText {
    /// The longest text one file may hold, in bytes.
    pub const MAX_BYTES: usize = 64 * 1024;

    /// The text, as the file held it.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A text longer than a registration carries.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "the text is {bytes} bytes long; a registration carries at most {max}",
    max = RegisteredText::MAX_BYTES
)]
pub struct TextTooLong {
    /// The length of the refused text, in bytes.
    pub bytes: usize,
}

impl TryFrom<String> for RegisteredText {
    type Error = TextTooLong;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.len() > Self::MAX_BYTES {
            return Err(TextTooLong { bytes: text.len() });
        }
        Ok(Self(text.into()))
    }
}

impl Serialize for RegisteredText {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RegisteredText {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .try_into()
            .map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::RegisteredText;

    #[test]
    fn a_text_is_bounded_at_the_json_boundary() {
        let longest = "字".repeat(RegisteredText::MAX_BYTES / "字".len());
        let read = |text: &str| serde_json::from_value::<RegisteredText>(serde_json::json!(text));
        assert!(matches!(read(&longest), Ok(text) if text.as_str() == longest));
        assert!(read(&format!("{longest}字")).is_err());
    }
}
