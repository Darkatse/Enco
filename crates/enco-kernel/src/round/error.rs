//! Why a Round stops before it answers.
use crate::{RegistryError, StoreError, session::ActorStop};
use enco_core::Failure;
use tokio_util::sync::CancellationToken;

pub(crate) enum RoundError {
    /// An owner could not commit its state; stop without claiming that the Round settled.
    Stopped(ActorStop),
    Cancelled,
    Failed(Failure),
}

impl From<StoreError> for RoundError {
    fn from(error: StoreError) -> Self {
        Self::Stopped(error.into())
    }
}

impl From<RegistryError> for RoundError {
    fn from(error: RegistryError) -> Self {
        Self::Stopped(error.into())
    }
}

pub(crate) fn failed(code: &str, message: impl Into<String>) -> RoundError {
    RoundError::Failed(Failure {
        code: code.into(),
        message: message.into(),
        retryable: false,
    })
}

pub(crate) fn cancelled(token: &CancellationToken) -> Result<(), RoundError> {
    if token.is_cancelled() {
        Err(RoundError::Cancelled)
    } else {
        Ok(())
    }
}
