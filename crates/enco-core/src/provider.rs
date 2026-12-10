use serde::{Deserialize, Serialize};

/// Per-call provider settings recorded before invocation. Credential values belong only to the host transport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSettings {
    /// Service endpoint for this call.
    pub base_url: crate::BaseUrl,
    /// Service-specific model identifier.
    pub model: String,
    /// The secret the host transport fills the caller-selected credentials with, resolved at
    /// each call; absent when the service takes none.
    pub secret: Option<crate::SecretName>,
    /// Adapter options included in the recorded request parameters.
    pub options: serde_json::Value,
}
