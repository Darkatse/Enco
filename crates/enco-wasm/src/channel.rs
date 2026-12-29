//! Executes pure channel mappers, recording the calls that something comes of and owning HTTP
//! secrets.
//!
//! Asking the service who an account is takes no hold of it. Every other request does: it goes out
//! through a [`Connection`], which has one, and waits there while this node may not send.
use crate::{
    bindings::{ChannelPluginPre, channels as wire, enco::plugin::host},
    call_world::CallWorld,
    channel_convert as convert,
    credentials::{self, CallCredential},
    host_imports::{self, HostState},
    mapping,
    origins::Destinations,
    plugin::WasmPlugin,
};
use async_trait::async_trait;
use enco_core::{CodeRef, Failure, FileData, MappingOrigin, Outgoing, code};
use enco_kernel::{
    Channel, ChannelActivityUpdate, ChannelAdapter, ChannelCallError, ChannelCommand, ChannelFault,
    ChannelHold, ChannelIdentity, ChannelPacingGap, ChannelQuotedMessage, ChannelReading,
    ChannelSent, ChannelSettings, Fetched, IdentifiedChannel, NotSent, Store, StoreError,
};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use wasmtime::Store as WasmStore;

mod fetch;
mod receiver;
mod socket;

#[derive(Clone)]
pub(super) struct WasmChannel {
    pre: ChannelPluginPre<HostState>,
    plugin: Arc<WasmPlugin>,
    pacing: Option<ChannelPacingGap>,
}

impl WasmChannel {
    pub(super) fn new(
        plugin: Arc<WasmPlugin>,
        pre: ChannelPluginPre<HostState>,
        pacing: Option<ChannelPacingGap>,
    ) -> Self {
        Self {
            pre,
            plugin,
            pacing,
        }
    }

    /// Call one export on a fresh instance, without network, clocks or randomness that vary.
    async fn call<T>(
        &self,
        call: impl AsyncFnOnce(&wire::Guest, &mut WasmStore<HostState>) -> wasmtime::Result<T>,
    ) -> Result<T, Failure> {
        self.plugin
            .invoke(CallWorld::Mapper, Default::default(), async |mut store| {
                let instance = self.pre.instantiate_async(&mut store).await?;
                Ok(Ok(call(instance.enco_plugin_channel(), &mut store).await?))
            })
            .await
    }
}

struct Transport {
    mapper: WasmChannel,
    destinations: Destinations,
    credentials: Vec<CallCredential>,
    code: CodeRef,
    store: Arc<dyn Store>,
}

/// An account that the service answered for.
struct Identified {
    transport: Arc<Transport>,
    identity: ChannelIdentity,
}

impl IdentifiedChannel for Identified {
    fn identity(&self) -> ChannelIdentity {
        self.identity.clone()
    }

    fn connect(&self, hold: Arc<dyn ChannelHold>) -> Arc<dyn ChannelAdapter> {
        Arc::new(Connection {
            transport: Arc::clone(&self.transport),
            identity: self.identity.clone(),
            hold,
        })
    }
}

/// What speaks for an account while this node holds it.
#[derive(Clone)]
struct Connection {
    transport: Arc<Transport>,
    identity: ChannelIdentity,
    hold: Arc<dyn ChannelHold>,
}

/// Why a request of a connection got no response.
enum ExchangeError {
    /// It was not sent.
    NotSent(NotSent),
    /// The exchange failed.
    Http(host::HttpFailure),
}

impl From<ExchangeError> for ChannelCallError {
    fn from(error: ExchangeError) -> Self {
        match error {
            ExchangeError::NotSent(not_sent) => not_sent.into(),
            ExchangeError::Http(failure) => fault(failure).into(),
        }
    }
}

impl Connection {
    /// Send a request whose destination is already allowed, with these credentials, once this node
    /// may.
    async fn exchange(
        &self,
        request: wire::HttpRequest,
        credentials: &[CallCredential],
    ) -> Result<wire::HttpResponse, ExchangeError> {
        self.hold.may_send().await.map_err(ExchangeError::NotSent)?;
        let exchanged = self.transport.exchange(request, credentials).await;
        exchanged.map_err(ExchangeError::Http)
    }

    /// Send a request of the mapper's own, with the account's credentials.
    async fn http(
        &self,
        request: wire::HttpRequest,
    ) -> Result<wire::HttpResponse, ChannelCallError> {
        let request = self.transport.allowed(request)?;
        let credentials = &self.transport.credentials;
        Ok(self.exchange(request, credentials).await?)
    }

    /// Send a request whose response says no more than whether it was accepted.
    async fn notice(&self, request: wire::HttpRequest) -> Result<(), ChannelCallError> {
        let wire::HttpResponse { status, .. } = self.http(request).await?;
        if (200..300).contains(&status) {
            return Ok(());
        }
        Err(ChannelFault {
            failure: Failure {
                code: format!("channel.http.{status}"),
                message: format!("channel notice returned HTTP {status}"),
                retryable: false,
            },
            unknown: false,
            fatal: false,
            retry_after: None,
            origin: None,
        }
        .into())
    }
}

#[async_trait]
impl Channel for WasmChannel {
    async fn identify(
        &self,
        settings: &ChannelSettings,
        code: CodeRef,
        store: Arc<dyn Store>,
    ) -> Result<Arc<dyn IdentifiedChannel>, ChannelCallError> {
        let credentials = credentials::resolve_channel(
            &self.plugin.credentials,
            &settings.base_url,
            &settings.secrets,
            &self.plugin.secrets.current(),
        )
        .map_err(|failure| convert::failure(failure, false, None))?;
        let request = self
            .call(async |guest, store| guest.call_identify(store).await)
            .await
            .map_err(|failure| convert::failure(failure, false, None))?;
        let transport = Transport {
            mapper: self.clone(),
            destinations: Destinations::new(&settings.base_url, &self.plugin.channel_origins),
            credentials,
            code,
            store,
        };
        let request = transport.allowed(request)?;
        let response = transport.exchange(request, &transport.credentials);
        let response = response.await.map_err(fault)?;
        let origin = transport
            .record(
                "identified",
                json!({"response": transport.response_record(&response).await?}),
            )
            .await?;
        let identity = self
            .call(async |guest, store| guest.call_identified(store, &response).await)
            .await
            .map_err(|failure| convert::failure(failure, false, Some(origin)))?
            .map_err(|fault| convert::fault(fault, Some(origin)))?;
        let identity = convert::identified(identity)
            .map_err(|failure| convert::failure(failure, false, Some(origin)))?;
        Ok(Arc::new(Identified {
            transport: Arc::new(transport),
            identity,
        }))
    }
}

impl Transport {
    async fn record(&self, export: &str, arguments: Value) -> Result<MappingOrigin, StoreError> {
        mapping::record(
            self.store.as_ref(),
            self.code,
            format!("channel.{export}"),
            arguments,
        )
        .await
    }

    async fn response_record(&self, response: &wire::HttpResponse) -> Result<Value, StoreError> {
        mapping::response(self.store.as_ref(), response).await
    }

    /// A request of the mapper's own, to a destination it may name.
    fn allowed(&self, request: wire::HttpRequest) -> Result<wire::HttpRequest, ChannelFault> {
        request_for(&self.destinations, request)
            .map_err(|failure| convert::failure(failure, false, None))
    }

    /// Send a request whose destination is already allowed, with these credentials.
    async fn exchange(
        &self,
        request: wire::HttpRequest,
        credentials: &[CallCredential],
    ) -> Result<wire::HttpResponse, host::HttpFailure> {
        host_imports::http(&self.mapper.plugin.http, credentials, request).await
    }

    /// The ID in `response`, the service's answer to a request, if it gives one.
    ///
    /// Only a failure is recorded here. Of a success, only a message the owner was sent refers to
    /// its answer, so [`send`](ChannelAdapter::send) records that itself.
    async fn answered(
        &self,
        response: &wire::HttpResponse,
    ) -> Result<Option<String>, ChannelCallError> {
        let answered = self
            .mapper
            .call(async |guest, store| guest.call_answered(store, response).await)
            .await
            .map_err(|failure| convert::failure(failure, true, None))
            .and_then(|answered| answered.map_err(|fault| convert::fault(fault, None)));
        match answered {
            Ok(id) => Ok(id),
            Err(fault) => {
                let origin = Some(self.record_answer(response).await?);
                Err(ChannelFault { origin, ..fault }.into())
            }
        }
    }

    /// Record the call that reads `response`, the service's answer to a request.
    async fn record_answer(
        &self,
        response: &wire::HttpResponse,
    ) -> Result<MappingOrigin, StoreError> {
        let arguments = json!({"response": self.response_record(response).await?});
        self.record("answered", arguments).await
    }
}

#[async_trait]
impl ChannelAdapter for Connection {
    fn pacing(&self) -> Option<ChannelPacingGap> {
        self.transport.mapper.pacing
    }

    async fn receive(
        &self,
        protocol: Option<Value>,
        readings: mpsc::UnboundedSender<ChannelReading>,
        stop: CancellationToken,
    ) -> Result<(), ChannelCallError> {
        receiver::receive(self, protocol, readings, stop).await
    }

    async fn fetch_file(&self, locator: &str) -> Result<Fetched<Vec<u8>>, ChannelCallError> {
        self.file(locator).await
    }

    async fn fetch_quote(
        &self,
        locator: &str,
    ) -> Result<Fetched<Vec<ChannelQuotedMessage>>, ChannelCallError> {
        self.quote(locator).await
    }

    async fn fetch_conversation_name(
        &self,
        locator: &str,
    ) -> Result<Fetched<String>, ChannelCallError> {
        self.conversation_name(locator).await
    }

    async fn split(
        &self,
        message: Outgoing<FileData>,
    ) -> Result<Vec<Outgoing<FileData>>, ChannelCallError> {
        let input = convert::outgoing(&message);
        let parts = self
            .transport
            .mapper
            .call(async |guest, store| guest.call_split(store, &input).await)
            .await
            .map_err(|failure| convert::failure(failure, false, None))?;
        convert::parts(parts).map_err(|failure| convert::failure(failure, false, None).into())
    }

    async fn send(
        &self,
        target: &str,
        message: &Outgoing<FileData>,
    ) -> Result<ChannelSent, ChannelCallError> {
        let message = convert::outgoing(message);
        let request = self
            .transport
            .mapper
            .call(async |guest, store| guest.call_send(store, target, &message).await)
            .await
            .map_err(|failure| convert::failure(failure, false, None))?
            .map_err(|fault| convert::fault(fault, None))?;
        let response = self.http(request).await?;
        let message = self.transport.answered(&response).await?;
        let origin = self.transport.record_answer(&response).await?;
        Ok(ChannelSent { message, origin })
    }

    async fn commands(&self, commands: &[ChannelCommand]) -> Result<(), ChannelCallError> {
        let commands = commands.iter().map(convert::command).collect::<Vec<_>>();
        let identity = convert::identity(&self.identity);
        let requests = self
            .transport
            .mapper
            .call(async |guest, store| guest.call_commands(store, &identity, &commands).await)
            .await
            .map_err(|failure| convert::failure(failure, false, None))?;
        for request in requests {
            self.transport.answered(&self.http(request).await?).await?;
        }
        Ok(())
    }

    async fn respond(&self, handle: &str, text: Option<&str>) -> Result<(), ChannelCallError> {
        let request = self
            .transport
            .mapper
            .call(async |guest, store| guest.call_respond(store, handle, text).await)
            .await
            .map_err(|failure| convert::failure(failure, false, None))?
            .map_err(|fault| convert::fault(fault, None))?;
        if let Some(request) = request {
            self.notice(request).await?;
        }
        Ok(())
    }

    async fn activity(
        &self,
        target: &str,
        shown: Option<&str>,
        update: &ChannelActivityUpdate,
    ) -> Result<Option<String>, ChannelCallError> {
        let update = convert::activity_update(update);
        let request = self
            .transport
            .mapper
            .call(async |guest, store| guest.call_activity(store, target, shown, &update).await)
            .await
            .map_err(|failure| convert::failure(failure, false, None))?;
        let Some(request) = request else {
            return Ok(None);
        };
        let response = self.http(request).await?;
        self.transport.answered(&response).await
    }

    async fn presence(&self, target: &str) -> Result<(), ChannelCallError> {
        let request = self
            .transport
            .mapper
            .call(async |guest, store| guest.call_presence(store, target).await)
            .await
            .map_err(|failure| convert::failure(failure, false, None))?;
        if let Some(request) = request {
            self.transport.answered(&self.http(request).await?).await?;
        }
        Ok(())
    }

    async fn open_conversation(
        &self,
        beside: &str,
        session: &[String],
    ) -> Result<Option<String>, ChannelCallError> {
        let request = self
            .transport
            .mapper
            .call(async |guest, store| guest.call_open_conversation(store, beside, session).await)
            .await
            .map_err(|failure| convert::failure(failure, false, None))?;
        let Some(request) = request else {
            return Ok(None);
        };
        let response = self.http(request).await?;
        let origin = self
            .transport
            .record(
                "opened",
                json!({
                    "beside": beside,
                    "response": self.transport.response_record(&response).await?,
                }),
            )
            .await?;
        let conversation = self
            .transport
            .mapper
            .call(async |guest, store| guest.call_opened(store, beside, &response).await)
            .await
            .map_err(|failure| convert::failure(failure, true, Some(origin)))?
            .map_err(|fault| convert::fault(fault, Some(origin)))?;
        if conversation.is_empty() {
            return Err(convert::failure(
                crate::convert::bad("opened conversation ID is empty"),
                true,
                Some(origin),
            )
            .into());
        }
        Ok(Some(conversation))
    }

    async fn close_conversation(&self, target: &str) -> Result<(), ChannelCallError> {
        let request = self
            .transport
            .mapper
            .call(async |guest, store| guest.call_close_conversation(store, target).await)
            .await
            .map_err(|failure| convert::failure(failure, false, None))?;
        if let Some(request) = request {
            self.transport.answered(&self.http(request).await?).await?;
        }
        Ok(())
    }
}

/// A failed exchange as the connection's fault; a request the host refuses breaks the contract.
fn fault(failure: host::HttpFailure) -> ChannelFault {
    let invalid = matches!(failure.kind, host::HttpErrorKind::InvalidRequest);
    ChannelFault {
        failure: Failure {
            code: if invalid {
                code::PLUGIN_CONTRACT
            } else {
                code::CHANNEL_NETWORK
            }
            .into(),
            message: failure.message,
            retryable: !invalid,
        },
        unknown: failure.request_sent,
        fatal: invalid,
        retry_after: None,
        origin: None,
    }
}

fn request_for(
    destinations: &Destinations,
    request: wire::HttpRequest,
) -> Result<wire::HttpRequest, Failure> {
    Ok(wire::HttpRequest {
        url: destinations.request(&request.url)?.to_string(),
        ..request
    })
}
