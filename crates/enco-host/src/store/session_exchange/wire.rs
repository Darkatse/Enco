//! How a question about Sessions is laid out: one byte for its kind, then its body.
//!
//! Each body is JSON that whoever answers the kind reads. The layout is part of what a Space
//! version covers.
use crate::store::exchange;

/// The most bytes the body of a question takes: what a request holds, less the byte of its kind.
pub(super) const BODY_MAX_BYTES: usize = exchange::BODY_MAX_BYTES - 1;

/// What a question about Sessions asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// What follows the sender's copies.
    Next,
    /// That the node takes inputs that the sender accepted for a tree.
    Inputs,
    /// Whether the node can hold a tree.
    Hold,
    /// That the node introduces itself; its body is empty.
    Introduction,
    /// That the node runs a call.
    Call,
    /// That the node lets go of a channel account.
    Release,
    /// That the node cancels the Run of a Session it holds.
    Cancel,
}

impl Kind {
    const ALL: [Self; 7] = [
        Self::Next,
        Self::Inputs,
        Self::Hold,
        Self::Introduction,
        Self::Call,
        Self::Release,
        Self::Cancel,
    ];

    fn byte(self) -> u8 {
        match self {
            Self::Next => 0,
            Self::Inputs => 1,
            Self::Hold => 2,
            Self::Introduction => 3,
            Self::Call => 4,
            Self::Release => 5,
            Self::Cancel => 6,
        }
    }
}

/// The question of `kind` that carries `body`.
pub(super) fn encode(kind: Kind, body: &[u8]) -> Vec<u8> {
    let mut question = Vec::with_capacity(1 + body.len());
    question.push(kind.byte());
    question.extend_from_slice(body);
    question
}

/// The kind of the question `question` holds, with its body; fails when it is not one.
pub(super) fn decode(question: &[u8]) -> Result<(Kind, &[u8]), String> {
    let (&byte, body) = question.split_first().ok_or("the question is empty")?;
    let kind = Kind::ALL.into_iter().find(|kind| kind.byte() == byte);
    let kind = kind.ok_or_else(|| format!("no question about Sessions is of kind {byte}"))?;
    Ok((kind, body))
}
