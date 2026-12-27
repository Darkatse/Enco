//! What a call settles with: the outcome its tool gave, stored where it ran, or what is known of a
//! call whose result never came.
use crate::{Store, StoreError, image, limits, outgoing, session::SessionDeps};
use enco_core::*;
use serde_json::Value;

/// `outcome` as the settlement of its call records it, with all its content in this node's store.
///
/// One with an image that a model may not be shown is a failure instead.
pub(crate) async fn store(
    deps: &SessionDeps,
    outcome: Outcome,
) -> Result<StoredOutcome, StoreError> {
    let store = deps.store.as_ref();
    let failed = |failure: Failure| {
        let text = format!("error [{}]: {}", failure.code, failure.message);
        (Settlement::Failed { failure }, text, Vec::new(), None)
    };
    let (outcome, text, images, outgoing) = match outcome {
        Outcome::Ok {
            value,
            images,
            outgoing,
        } => match store_images(store, images).await? {
            Ok(images) => {
                let text = match value {
                    Value::String(text) => text,
                    value => format!("{value:#}"),
                };
                let outgoing = match outgoing {
                    Some(outgoing) => Some(outgoing::store(store, outgoing).await?),
                    None => None,
                };
                (Settlement::Ok, text, images, outgoing)
            }
            Err(failure) => failed(failure),
        },
        Outcome::Failed { failure } => failed(failure),
        Outcome::Unknown { failure } => {
            let text = format!(
                "outcome unknown [{}]: {}\nThe action may already have taken effect; check the current state before retrying.",
                failure.code, failure.message
            );
            (Settlement::Unknown { failure }, text, Vec::new(), None)
        }
    };
    let (mut content, full) = store_text(deps, text).await?;
    for image in &images {
        content.push_str(&format!(
            "\n[image: {}, {} bytes, at {}]",
            image.format.mime(),
            image.size,
            deps.portable_blob_path(&image.content)
        ));
    }
    Ok(StoredOutcome {
        outcome,
        content,
        full,
        images,
        outgoing,
    })
}

/// The images `bytes` holds, stored; the inner error says why one is not an image a model may be
/// shown.
async fn store_images(
    store: &dyn Store,
    bytes: Vec<Vec<u8>>,
) -> Result<Result<Vec<Image>, Failure>, StoreError> {
    let mut images = Vec::with_capacity(bytes.len());
    for bytes in bytes {
        match image::store(store, &bytes).await? {
            Ok(image) => images.push(image),
            Err(error) => {
                return Ok(Err(Failure {
                    code: code::TOOL_FAILED.into(),
                    message: error.to_string(),
                    retryable: false,
                }));
            }
        }
    }
    Ok(Ok(images))
}

/// `text` as the model reads it: whole, or its beginning, once the store holds the whole at the
/// address given with it.
async fn store_text(
    deps: &SessionDeps,
    mut text: String,
) -> Result<(String, Option<ContentHash>), StoreError> {
    let size = text.len();
    if size <= limits::TOOL_RESULT_INLINE_BYTES {
        return Ok((text, None));
    }
    let full = deps.store.put_blob(text.as_bytes()).await?;
    text.truncate(text.floor_char_boundary(limits::TOOL_RESULT_PREVIEW_BYTES));
    text.push_str(&format!(
        "\n[truncated: {size} bytes; full result: {}; it may be cleaned up later]",
        deps.portable_blob_path(&full),
    ));
    Ok((text, Some(full)))
}

/// Why nothing says what came of a call that started, or that may have.
pub(crate) enum NoResult<'a> {
    /// The work was cut off before the result was recorded.
    CutOff,
    /// The tree was taken over, and nothing arrived here that says that the call started.
    StartUnseen,
    /// The other node that was to run it gave no answer.
    NoAnswer(&'a NodeName),
    /// It was cancelled while another node ran it.
    Cancelled(&'a NodeName),
}

impl NoResult<'_> {
    /// What such a call of `effect` settles with: one that changes nothing failed, and any other
    /// may have taken effect.
    pub fn outcome(self, effect: Effect) -> Outcome {
        let failure = self.failure(effect);
        match effect {
            Effect::ReadOnly => Outcome::Failed { failure },
            Effect::Idempotent | Effect::SideEffect => Outcome::Unknown { failure },
        }
    }

    /// What is said of such a call of `effect`; one that changes nothing can be made again.
    pub fn failure(self, effect: Effect) -> Failure {
        let changes_nothing = effect == Effect::ReadOnly;
        let message = match self {
            Self::CutOff => "interrupted before its outcome was recorded".into(),
            Self::StartUnseen => "it is not known whether this call started: nothing more had arrived from the machine you were on".into(),
            Self::NoAnswer(node) if changes_nothing => format!(
                "no answer came from `{node}`; nothing was changed or sent, so you can make this call again"
            ),
            Self::NoAnswer(node) => format!("no answer came from `{node}`, which may have run it"),
            Self::Cancelled(_) if changes_nothing => "cancelled".into(),
            Self::Cancelled(node) => format!(
                "cancelled: `{node}` may have run part of it, and stops once it hears of this"
            ),
        };
        let cancelled = matches!(self, Self::Cancelled(_));
        let code = if cancelled {
            code::CANCELLED
        } else {
            code::INTERRUPTED
        };
        Failure {
            code: code.into(),
            message,
            retryable: changes_nothing && !cancelled,
        }
    }
}
