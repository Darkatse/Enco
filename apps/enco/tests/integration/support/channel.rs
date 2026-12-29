//! Real channel fixtures, on a node that has their token as a secret and may always send.
use enco_core::PluginSettings;
use enco_host::FullNodeStore;
use enco_kernel::{
    ChannelAdapter, ChannelCallError, ChannelFault, ChannelHold, ChannelSettings,
    IdentifiedChannel, NotSent, Runtime,
};
use serde_json::json;
use std::sync::Arc;
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

pub const TELEGRAM: &[u8] = include_bytes!(env!("ENCO_FACTORY_TELEGRAM"));

/// The secret that holds the fixture token, and its value.
pub const TOKEN: (&str, &str) = ("ENCO_CHANNEL_FIXTURE_TOKEN", "42:test-secret");

/// A hold that never ends, of a node that is always in contact.
struct Always;

#[async_trait::async_trait]
impl ChannelHold for Always {
    async fn may_send(&self) -> Result<(), NotSent> {
        Ok(())
    }
    async fn suspended(&self) {
        std::future::pending().await
    }
}

/// The connection of the `identified` account.
pub fn connect(identified: &dyn IdentifiedChannel) -> Arc<dyn ChannelAdapter> {
    identified.connect(Arc::new(Always))
}

/// The connection of the account that [`telegram_account`] has.
pub async fn telegram(
    server: &MockServer,
) -> (
    tempfile::TempDir,
    Arc<FullNodeStore>,
    Arc<dyn ChannelAdapter>,
) {
    let (root, store, identified) = telegram_account(server).await;
    (root, store, connect(&*identified))
}

/// The account of a Telegram bot that `server` answers for.
pub async fn telegram_account(
    server: &MockServer,
) -> (
    tempfile::TempDir,
    Arc<FullNodeStore>,
    Arc<dyn IdentifiedChannel>,
) {
    Mock::given(path("/bot42:test-secret/getMe"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"ok": true, "result": {"id": 42, "username": "FixtureBot"}})),
        )
        .mount(server)
        .await;
    identify(TELEGRAM, "token", &server.uri()).await
}

/// The connection of the account that `plugin` reaches, as [`identify`] has it.
pub async fn open(
    plugin: &[u8],
    secret: &str,
    base: &str,
) -> (
    tempfile::TempDir,
    Arc<FullNodeStore>,
    Arc<dyn ChannelAdapter>,
) {
    let (root, store, identified) = identify(plugin, secret, base).await;
    (root, store, connect(&*identified))
}

/// The account that `plugin` reaches at `base`, with the fixture token for its `secret`.
pub async fn identify(
    plugin: &[u8],
    secret: &str,
    base: &str,
) -> (
    tempfile::TempDir,
    Arc<FullNodeStore>,
    Arc<dyn IdentifiedChannel>,
) {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(super::open_store(root.path(), root.path().join("workspace")).await);
    let loaded = crate::support::runtime(&[TOKEN])
        .load(plugin, &PluginSettings::default())
        .await
        .unwrap();
    let identified = loaded
        .channel
        .unwrap()
        .identify(
            &ChannelSettings {
                base_url: base.parse().unwrap(),
                secrets: [(secret.into(), TOKEN.0.parse().unwrap())].into(),
            },
            super::registered_code(31),
            store.clone(),
        )
        .await
        .unwrap();
    (root, store, identified)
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
