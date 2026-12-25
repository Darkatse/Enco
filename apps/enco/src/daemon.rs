//! `enco serve`: the one process that holds a home, and the socket its clients talk to.
use crate::{
    commands::{CommandError, process},
    compose_root,
    paths::Paths,
    protocol::{Request, ServerMessage},
};
use anyhow::{Context, Result, bail};
use enco_kernel::LogReader;
use std::{os::unix::fs::PermissionsExt, sync::Arc};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream, unix::OwnedWriteHalf},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

pub(crate) async fn serve(paths: Paths) -> Result<()> {
    // Hold the same file through startup, shutdown and socket removal. Never unlink it.
    let lock = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(paths.lock())
        .await
        .context("open node lock; run `enco init` first")?
        .into_std()
        .await;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => bail!("enco serve is already running"),
        Err(error) => return Err(error).context("lock node"),
    }
    if let Err(error) = tokio::fs::remove_file(paths.socket()).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err(error).context("remove stale local socket");
    }
    let listener =
        UnixListener::bind(paths.socket()).context("bind local socket; run `enco init` first")?;
    tokio::fs::set_permissions(paths.socket(), std::fs::Permissions::from_mode(0o600)).await?;
    let result = run(listener, &paths).await;
    let _ = tokio::fs::remove_file(paths.socket()).await;
    result
}

async fn run(listener: UnixListener, paths: &Paths) -> Result<()> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let application = compose_root::compose(paths).await?;
    let stop = CancellationToken::new();
    let mut connections = JoinSet::new();
    tracing::info!(socket = %paths.socket().display(), "Enco ready");
    let accept_result: Result<()> = loop {
        tokio::select! {
            result = listener.accept() => {
                let (stream, _) = match result {
                    Ok(accepted) => accepted,
                    Err(error) => break Err(error.into()),
                };
                let application = application.clone();
                let stop = stop.clone();
                connections.spawn(async move {
                    if let Err(error) = connection(stream, application, stop).await {
                        tracing::debug!(%error, "local connection ended");
                    }
                });
            }
            _ = tokio::signal::ctrl_c() => break Ok(()),
            _ = terminate.recv() => break Ok(()),
            // Starting again is refused for the same reason, in the same words.
            () = application.store.removed() => {
                break Err(crate::home::guided(enco_host::OpenStoreError::Removed.into()));
            }
            Some(result) = connections.join_next() => {
                if let Err(error) = result {
                    tracing::warn!(%error, "connection task failed");
                }
            }
        }
    };

    // All exits after startup stop accepting work and await the existing owners.
    drop(listener);
    stop.cancel();
    let drained = async { while connections.join_next().await.is_some() {} };
    let shutdown = application.shutdown(drained).await;
    accept_result?;
    shutdown
}

async fn connection(
    stream: UnixStream,
    application: Arc<compose_root::Application>,
    stop: CancellationToken,
) -> Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let mut subscription: Option<LogReader> = None;
    loop {
        let followed = async {
            match &mut subscription {
                Some(log) => log.next().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            _ = stop.cancelled() => return Ok(()),
            line = lines.next_line() => {
                let Some(line) = line? else { return Ok(()); };
                let response = respond(&application, &line, &mut subscription, &stop).await;
                send(&mut writer, &response, &stop).await?;
            }
            entry = followed => {
                let message = match entry {
                    Ok(Some(entry)) => ServerMessage::Entry { entry: Box::new(entry) },
                    // The connection ends with the Log it follows, or once that cannot be read.
                    Ok(None) => return Ok(()),
                    Err(error) => {
                        let failed = CommandError::from(error).reply(0);
                        return send(&mut writer, &failed, &stop).await;
                    }
                };
                send(&mut writer, &message, &stop).await?;
            }
        }
    }
}

async fn respond(
    application: &compose_root::Application,
    line: &str,
    subscription: &mut Option<LogReader>,
    stop: &CancellationToken,
) -> ServerMessage {
    let request = match serde_json::from_str::<Request>(line) {
        Ok(request) => request,
        Err(error) => {
            let unread = CommandError {
                code: "bad_request",
                message: error.to_string(),
            };
            return unread.reply(0);
        }
    };
    match process(application, request.command, subscription, stop).await {
        Ok(data) => ServerMessage::Ok {
            id: request.id,
            data,
        },
        Err(error) => error.reply(request.id),
    }
}

async fn send(
    writer: &mut OwnedWriteHalf,
    message: &ServerMessage,
    stop: &CancellationToken,
) -> Result<()> {
    let mut bytes = serde_json::to_vec(message)?;
    bytes.push(b'\n');
    tokio::select! {
        result = writer.write_all(&bytes) => { result?; Ok(()) },
        _ = stop.cancelled() => Ok(()),
    }
}
