//! Real factory channel fixtures, opened on a node that holds their token as a secret.
use enco_core::PluginSettings;
use enco_host::FullNodeStore;
use enco_kernel::{ChannelAdapter, ChannelCallError, ChannelFault, ChannelSettings, Runtime};
use serde_json::json;
use std::sync::Arc;
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

pub const TELEGRAM: &[u8] = include_bytes!(env!("ENCO_FACTORY_TELEGRAM"));

/// The secret that holds the fixture token, and its value.
pub const TOKEN: (&str, &str) = ("ENCO_CHANNEL_FIXTURE_TOKEN", "42:test-secret");

pub async fn telegram(
    server: &MockServer,
) -> (
    tempfile::TempDir,
    Arc<FullNodeStore>,
    Arc<dyn ChannelAdapter>,
) {
    Mock::given(path("/bot42:test-secret/getMe"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"ok": true, "result": {"id": 42, "username": "FixtureBot"}})),
        )
        .mount(server)
        .await;
    open(TELEGRAM, "token", &server.uri()).await
}

/// Open the factory `plugin` at `base`, filling its `secret` with the fixture token.
pub async fn open(
    plugin: &[u8],
    secret: &str,
    base: &str,
) -> (
    tempfile::TempDir,
    Arc<FullNodeStore>,
    Arc<dyn ChannelAdapter>,
) {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(super::open_store(root.path(), root.path().join("workspace")).await);
    let loaded = crate::support::runtime(&[TOKEN])
        .load(plugin, &PluginSettings::default())
        .await
        .unwrap();
    let adapter = loaded
        .channel
        .unwrap()
        .open(
            &ChannelSettings {
                base_url: base.parse().unwrap(),
                secrets: [(secret.into(), TOKEN.0.parse().unwrap())].into(),
            },
            super::registered_code(31),
            store.clone(),
        )
        .await
        .unwrap();
    (root, store, adapter)
}

pub fn fault<T>(result: Result<T, ChannelCallError>) -> ChannelFault {
    match result {
        Err(ChannelCallError::Protocol(fault)) => *fault,
        Err(error) => panic!("expected protocol failure: {error}"),
        Ok(_) => panic!("expected protocol failure"),
    }
}

/// Read one batch, then stop before the next request can confirm its protocol state.
pub async fn reading(
    adapter: Arc<dyn ChannelAdapter>,
    protocol: Option<serde_json::Value>,
) -> Result<enco_kernel::ChannelReading, ChannelCallError> {
    let (send, mut readings) = tokio::sync::mpsc::unbounded_channel();
    let stop = tokio_util::sync::CancellationToken::new();
    let cancelled = stop.clone();
    let mut task = tokio::spawn(async move { adapter.receive(protocol, send, cancelled).await });
    let reading = tokio::select! {
        result = readings.recv() => result,
        result = &mut task => { result.unwrap()?; panic!("receiver stopped without a reading") }
    };
    stop.cancel();
    task.await.unwrap()?;
    Ok(reading.unwrap())
}

pub async fn messages(adapter: Arc<dyn ChannelAdapter>) -> Vec<enco_kernel::ChannelMessage> {
    let enco_kernel::ChannelReading::Batch { messages, .. } = reading(adapter, None).await.unwrap()
    else {
        panic!("expected messages")
    };
    messages
}
