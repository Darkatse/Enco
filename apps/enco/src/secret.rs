//! `enco secret`: reading a value from standard input, and the daemon's side of setting,
//! removing and listing secrets.
use crate::{
    client::Client,
    compose_root::Application,
    daemon::{CommandError, render},
    paths::Paths,
    protocol::{Command, Output},
};
use anyhow::{Context, Result};
use enco_core::{SecretName, SecretScope};
use enco_host::{secrets::VaultError, status::Secrets};
use enco_kernel::SecretValue;
use rustix::termios::{self, LocalModes, OptionalActions, Termios};
use serde_json::{Value, json};
use std::io::BufRead;
use tokio::signal::unix::{SignalKind, signal};

/// Have the running daemon set `name` in `scope` to the value read from standard input; what
/// the daemon answered.
///
/// The daemon is reached first, so the owner is not asked for a value that nothing would take.
/// An interrupt ends the command at any point after that, with the terminal's echo back on.
pub(crate) async fn set_from_input(
    paths: &Paths,
    name: SecretName,
    scope: SecretScope,
) -> Result<Value> {
    let mut client = Client::connect(&paths.socket()).await?;
    // A listener takes the interrupt's default action away for good, so every wait from here
    // on races it.
    let mut interrupt = signal(SignalKind::interrupt())?;
    let set = async {
        let value = read_value(&name).await?;
        client
            .request(Command::SetSecret { name, value, scope })
            .await
    };
    tokio::select! {
        set = set => set,
        _ = interrupt.recv() => anyhow::bail!("interrupted"),
    }
}

/// The value for the secret `name`, read from standard input without one trailing line ending.
///
/// On a terminal it asks on standard error and reads one line that the terminal does not echo;
/// echo comes back when the read ends or the future is dropped. Otherwise it reads all of
/// standard input.
async fn read_value(name: &SecretName) -> Result<String> {
    let stdin = std::io::stdin();
    let terminal = termios::isatty(&stdin);
    let _echo = if terminal {
        prompt(&format!("Value for {name}: "));
        Some(EchoOff::on(&stdin)?)
    } else {
        None
    };
    let (sender, read) = tokio::sync::oneshot::channel();
    // A thread of its own: a read the owner abandons must not hold the runtime at exit.
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let read = if terminal {
            let mut line = String::new();
            stdin.lock().read_line(&mut line).map(|_| line)
        } else {
            std::io::read_to_string(stdin)
        };
        // The receiver is gone only after an interrupt, which nothing then answers.
        let _ = sender.send(read);
    });
    let read = read.await.context("the standard input reader ended")?;
    Ok(without_line_ending(
        read.context("read the value from standard input")?,
    ))
}

#[expect(
    clippy::print_stderr,
    reason = "the prompt is this command's interface, kept off standard output"
)]
fn prompt(text: &str) {
    eprint!("{text}");
}

/// `text` without its last line ending, if it has one.
fn without_line_ending(mut text: String) -> String {
    if text.ends_with('\n') {
        text.pop();
        if text.ends_with('\r') {
            text.pop();
        }
    }
    text
}

/// The terminal on standard input with echo off, until this is dropped; dropping it also moves
/// the cursor to the next line, which neither the unechoed line ending nor an interrupt did.
struct EchoOff {
    original: Termios,
}

impl EchoOff {
    fn on(stdin: &std::io::Stdin) -> Result<Self> {
        let original = termios::tcgetattr(stdin).context("read the terminal's settings")?;
        let mut silent = original.clone();
        silent.local_modes.remove(LocalModes::ECHO);
        termios::tcsetattr(stdin, OptionalActions::Now, &silent).context("turn echo off")?;
        Ok(Self { original })
    }
}

impl Drop for EchoOff {
    fn drop(&mut self) {
        // Nothing is left to tell when this fails: the command is ending either way.
        let _ = termios::tcsetattr(std::io::stdin(), OptionalActions::Now, &self.original);
        prompt("\n");
    }
}

/// Set `name` to `value` in `scope`, and publish this node's view with it; the version it then
/// has.
///
/// Once it returns, the next Round on this node pins a view in which the value is open. Fails
/// when the vault refuses or fails the write, and, saying both, when the write is recorded and
/// the view is not published.
pub(crate) async fn set(
    application: &Application,
    name: SecretName,
    value: String,
    scope: SecretScope,
) -> Result<Value, CommandError> {
    let value = SecretValue::new(value).map_err(|error| CommandError {
        code: "bad_request",
        message: error.to_string(),
    })?;
    let version = application.vault.set(name.clone(), value, scope).await?;
    in_effect(application, || {
        format!("secret {name} is recorded at version {}", version.number)
    })
    .await?;
    Ok(json!({ "name": name, "scope": scope, "version": version.number }))
}

/// Remove the value of `name` kept in `scope`, and publish this node's view without it.
///
/// Once it returns, the next Round on this node pins a view without the value. Fails as
/// [`set`] does.
pub(crate) async fn remove(
    application: &Application,
    name: SecretName,
    scope: SecretScope,
) -> Result<Value, CommandError> {
    application.vault.remove(name.clone(), scope).await?;
    in_effect(application, || format!("secret {name} is removed")).await?;
    Ok(json!({ "name": name, "scope": scope }))
}

/// Publish this node's view from the vault's latest publication; when that fails, an error that
/// says what the write already `recorded`, and why the view was not published.
async fn in_effect(
    application: &Application,
    recorded: impl FnOnce() -> String,
) -> Result<(), CommandError> {
    let refreshed = application.kernel.registry().refresh_secrets().await;
    refreshed.map_err(|error| CommandError {
        code: "secrets",
        message: format!(
            "{}, but this node's view was not published with it: {error}",
            recorded()
        ),
    })
}

/// Every secret that holds a value, and each this node reads and cannot open, with what reads
/// it, as `output` asks; all read from one view.
pub(crate) fn list(application: &Application, output: Output) -> Value {
    let secrets = Secrets::read(&application.kernel.registry().view());
    render(output, &secrets, || secrets.document())
}

impl From<VaultError> for CommandError {
    fn from(error: VaultError) -> Self {
        let code = match error {
            VaultError::HeldElsewhere { .. }
            | VaultError::NoSecret { .. }
            | VaultError::TooLarge { .. }
            | VaultError::Join(_) => "bad_request",
            VaultError::Key(_)
            | VaultError::Unopenable { .. }
            | VaultError::Seal(_)
            | VaultError::Store(_) => "secrets",
        };
        Self {
            code,
            message: error.to_string(),
        }
    }
}

/// Whether the set or removal `--local` asks for is kept on this node alone.
pub(crate) fn scope(local: bool) -> SecretScope {
    if local {
        SecretScope::Local
    } else {
        SecretScope::Space
    }
}
