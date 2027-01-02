//! The `enco` program: it serves a node, and carries out the commands its owner gives on the
//! command line.
mod application;
mod chat;
mod client;
mod commands;
mod daemon;
mod full_node;
mod home;
mod init;
mod join;
mod node;
mod output;
mod paths;
mod protocol;
mod roam;
mod secret;
mod send;
mod stand_in;
mod witness;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use enco_core::{AttemptId, EventId, MemoryId, Reason, RegistrationRef, ScheduleId};
use output::show_note;
use paths::Paths;
use protocol::{Command, FullNodeCommand, Output};
use std::{path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(
    name = "enco",
    version = env!("ENCO_VERSION"),
    about = "A personal agent with a durable execution log"
)]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Build and register changed source, configuration and instructions in Enco's store.
    Apply {
        #[arg(long)]
        json: bool,
        #[arg(long)]
        reason: Option<Reason>,
    },
    /// Read registration history or compare a registration with the files in the home.
    ///
    /// A registration is a number, or <node>:<number> for one of that node's own paths.
    History {
        #[arg(long)]
        json: bool,
        #[arg(long)]
        from: Option<enco_host::development::HistoryPoint>,
        #[arg(long)]
        to: Option<enco_host::development::HistoryPoint>,
        #[arg(long)]
        before: Option<RegistrationRef>,
    },
    /// Restore the files in the home; review them, then apply to register the change.
    ///
    /// A number rewinds the paths every node shares; <node>:<number> those under node/.
    Rewind {
        #[arg(long)]
        json: bool,
        /// Overwrite unregistered changes in the paths rewound; ignored files and .git stay.
        #[arg(long)]
        overwrite: bool,
        registration: RegistrationRef,
        paths: Vec<enco_core::IntentPath>,
    },
    /// Restore the still-effective parts of a registration without builds or model calls.
    Rollback,
    Plugin {
        #[command(subcommand)]
        command: PluginAction,
    },
    /// Initialize the home directories and bundled SDK without replacing existing intent, and
    /// found the home's Space with this node as its first member.
    Init {
        /// This node's name; by default, the host name before its first dot, lowercased.
        #[arg(long)]
        name: Option<enco_core::NodeName>,
    },
    /// This node in its Space.
    Node {
        #[command(subcommand)]
        command: node::NodeAction,
    },
    /// Join the Space of the member that issued the ticket, with this home as a new node.
    Join {
        /// The ticket, as `enco node invite` printed it on a member.
        ticket: enco_host::membership::Ticket,
        /// This node's name; by default, the host name before its first dot, lowercased.
        #[arg(long)]
        name: Option<enco_core::NodeName>,
        /// Join as a witness: a node that only votes on what the Space decides. It gets no secrets
        /// and no conversations, and it stays a witness for as long as it is a member.
        #[arg(long)]
        witness: bool,
    },
    Serve,
    Chat {
        #[arg(long, default_value = enco_core::MAIN_SESSION)]
        session: String,
    },
    Send {
        #[arg(long, default_value = enco_core::MAIN_SESSION)]
        session: String,
        /// Wait until the Run that consumes the input has ended, or a halt or backtrack superseded
        /// it.
        ///
        /// It does not wait when the node that holds the Session was removed from the Space: no
        /// node takes the input then.
        #[arg(long)]
        wait: bool,
        /// Attach a file; repeat for multiple files. PNG, JPEG and WebP files within the image
        /// limit are kept as images.
        #[arg(long = "file")]
        files: Vec<PathBuf>,
        #[arg(required_unless_present = "files")]
        text: Option<String>,
    },
    Schedules {
        #[arg(long)]
        cancel: Option<ScheduleId>,
    },
    Memory {
        #[arg(long)]
        forget: Option<MemoryId>,
    },
    Status {
        #[arg(long)]
        json: bool,
    },
    Sessions {
        /// List archived Sessions instead of active ones.
        #[arg(long)]
        archived: bool,
    },
    Log {
        #[arg(long, default_value = enco_core::MAIN_SESSION, help = "Session name or ID")]
        session: String,
    },
    Inspect {
        #[arg(long, default_value = enco_core::MAIN_SESSION, help = "Session name or ID")]
        session: String,
        #[arg(long)]
        attempt: Option<AttemptId>,
    },
    /// Set a Session's working directory, effective from its next Round. A relative path starts in
    /// the current directory; for a Session on another node, give an absolute path there.
    WorkingDir {
        session: String,
        path: PathBuf,
    },
    Profile {
        session: String,
        profile: enco_core::ProfileName,
    },
    SafeMode {
        state: Switch,
    },
    Cancel {
        #[arg(long, default_value = enco_core::MAIN_SESSION)]
        session: String,
    },
    /// Halt a Session and its descendants, waiting until their work has stopped. The node a Session
    /// is on stops it, so for one on another node this does not wait.
    Halt {
        #[arg(long, default_value = enco_core::MAIN_SESSION)]
        session: String,
    },
    /// Ask a root Session to go to another node with its descendants, and wait until it has or it
    /// is known why it did not. It leaves once each of them has finished the step it is in.
    Roam {
        session: String,
        /// The node to go to, by its name in the Space.
        node: enco_core::NodeName,
    },
    /// Take a root Session over with its descendants, from a node that is out of reach. It carries
    /// on on this node, from the last thing that has arrived here or at a node this one is
    /// connected with. Without a name, list those there are to take over and change nothing.
    Takeover {
        session: Option<String>,
    },
    /// Archive a Session and its descendants so they accept no more input.
    Archive {
        session: String,
    },
    /// Take a conversation back to a Log position; changes made after it outside the conversation
    /// stay.
    Backtrack {
        #[arg(long, default_value = enco_core::MAIN_SESSION)]
        session: String,
        /// The position as `<epoch>:<seq>`, from an entry's `pos` in `enco log`.
        #[arg(value_parser = position)]
        to: enco_core::LogPos,
    },
    /// Set, remove or list the secrets configuration names; values stay in the secrets store.
    Secret {
        #[command(subcommand)]
        command: SecretAction,
    },
}

#[derive(Subcommand)]
enum SecretAction {
    /// Set a secret to the value read from standard input; a terminal does not echo it.
    Set {
        name: enco_core::SecretName,
        /// Keep the value on this node alone, outside the Space's control plane.
        #[arg(long)]
        local: bool,
    },
    /// Remove a secret's value; the name's next value gets the next version.
    Remove {
        name: enco_core::SecretName,
        /// Remove the value kept on this node alone.
        #[arg(long)]
        local: bool,
    },
    /// List the secrets that hold a value: where each is kept, its version, who can open it.
    List {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum PluginAction {
    /// Create a plugin directory for the next apply: a tool template, or a factory plugin's source.
    Scaffold { name: enco_core::PluginName },
    /// Rename a plugin with its directory and wherever config.toml names it; its history stays.
    Rename {
        #[arg(long)]
        json: bool,
        name: enco_core::PluginName,
        to: enco_core::PluginName,
        #[arg(long)]
        reason: Option<Reason>,
    },
}

#[derive(Clone, ValueEnum)]
enum Switch {
    On,
    Off,
}

// glibc keeps freed memory in per-thread arenas, so a long-running daemon's footprint only grows.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// How often the daemon lets mimalloc return freed memory.
const RETURN_FREED_MEMORY: std::time::Duration = std::time::Duration::from_secs(2);

/// Start a thread that returns freed memory to the system for the life of the process.
///
/// mimalloc returns memory only when the program next calls into it, so a daemon that goes quiet
/// would keep it. Returning it at every free instead flushes the TLB for pages about to be reused.
fn return_freed_memory() -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("enco-allocator".into())
        .spawn(|| {
            loop {
                std::thread::sleep(RETURN_FREED_MEMORY);
                mimalloc::collect(false);
            }
        })
        .map(drop)
}

fn main() -> Result<ExitCode> {
    if let Some(arguments) = stand_in::arguments() {
        return Ok(stand_in::run(&arguments));
    }
    run_command_line().map(|()| ExitCode::SUCCESS)
}

/// Do what the command line asks for.
#[tokio::main]
#[expect(clippy::too_many_lines, reason = "one dispatch arm per CLI command")]
#[expect(
    clippy::print_stdout,
    reason = "printing the result is this command's interface"
)]
async fn run_command_line() -> Result<()> {
    // The process's one default TLS implementation, before anything builds a TLS configuration.
    enco_link::install_crypto_provider();
    let paths = Paths::from_env()?;
    let cli = Cli::parse();
    let command = match cli.command {
        Action::Apply { reason, json } => FullNodeCommand::Apply {
            reason,
            output: Output::for_json(json),
        }
        .into(),
        Action::History {
            from,
            to,
            before,
            json,
        } => FullNodeCommand::History {
            output: Output::for_json(json),
            query: enco_host::development::HistoryQuery::new(from, to, before)
                .map_err(|error| anyhow::anyhow!(error))?,
        }
        .into(),
        Action::Rewind {
            registration,
            paths,
            overwrite,
            json,
        } => FullNodeCommand::Rewind {
            output: Output::for_json(json),
            arguments: enco_host::development::RewindArguments {
                registration,
                paths: (!paths.is_empty()).then_some(paths),
                overwrite,
            },
        }
        .into(),
        Action::Rollback => FullNodeCommand::Rollback {}.into(),
        Action::Plugin { command } => match command {
            PluginAction::Scaffold { name } => FullNodeCommand::PluginScaffold { name }.into(),
            PluginAction::Rename {
                name,
                to,
                reason,
                json,
            } => FullNodeCommand::PluginRename {
                name,
                to,
                reason,
                output: Output::for_json(json),
            }
            .into(),
        },
        Action::Init { name } => return init::init(&paths, name).await,
        Action::Node { command } => node::command(command)?,
        Action::Join {
            ticket,
            name,
            witness,
        } => return join::join(&paths, &ticket, name, witness).await,
        Action::Serve => {
            tracing_subscriber::fmt()
                .with_env_filter(
                    // openraft narrates every election and write at info. While a member is
                    // away, replication to it warns every second and the heartbeat to it once.
                    tracing_subscriber::EnvFilter::try_from_env("ENCO_LOG").unwrap_or_else(|_| {
                        "info,openraft=warn,openraft::replication=error,\
                         openraft::engine::handler::replication_handler=error"
                            .into()
                    }),
                )
                .with_writer(std::io::stderr)
                .init();
            return_freed_memory().context("start the allocator thread")?;
            return daemon::serve(paths).await;
        }
        Action::Chat { session } => return chat::chat(&paths, session).await,
        Action::Send {
            session,
            text,
            files,
            wait: true,
        } => {
            println!(
                "{:#}",
                send::wait(&paths, session, text.unwrap_or_default(), absolute(files)?).await?
            );
            return Ok(());
        }
        Action::Send {
            session,
            text,
            files,
            wait: false,
        } => FullNodeCommand::Send {
            session,
            text: text.unwrap_or_default(),
            files: absolute(files)?,
            event_id: EventId::new(),
            subscribe: false,
        }
        .into(),
        Action::Schedules { cancel } => match cancel {
            Some(schedule_id) => FullNodeCommand::CancelSchedule { schedule_id }.into(),
            None => FullNodeCommand::Schedules {}.into(),
        },
        Action::Memory { forget } => match forget {
            Some(memory_id) => FullNodeCommand::ForgetMemory { memory_id }.into(),
            None => FullNodeCommand::Memories {}.into(),
        },
        Action::WorkingDir { session, path } => FullNodeCommand::SetWorkingDir {
            session,
            path,
            cwd: std::env::current_dir()?,
        }
        .into(),
        Action::Profile { session, profile } => {
            FullNodeCommand::SetProfile { session, profile }.into()
        }
        Action::Status { json } => Command::Status {
            output: Output::for_json(json),
        },
        Action::Sessions { archived } => FullNodeCommand::Sessions { archived }.into(),
        Action::Log { session } => FullNodeCommand::Log {
            session,
            after: None,
        }
        .into(),
        Action::Inspect { session, attempt } => FullNodeCommand::Inspect {
            session,
            attempt_id: attempt,
        }
        .into(),
        Action::SafeMode { state } => FullNodeCommand::SafeMode {
            enabled: matches!(state, Switch::On),
        }
        .into(),
        Action::Cancel { session } => FullNodeCommand::Cancel { session }.into(),
        Action::Halt { session } => FullNodeCommand::Halt { session }.into(),
        Action::Roam { session, node } => {
            println!("{}", roam::roam(&paths, session, node).await?);
            return Ok(());
        }
        Action::Takeover { session } => FullNodeCommand::Takeover { session }.into(),
        Action::Archive { session } => FullNodeCommand::Archive { session }.into(),
        Action::Backtrack { session, to } => FullNodeCommand::Backtrack {
            session,
            to,
            event_id: EventId::new(),
        }
        .into(),
        Action::Secret { command } => match command {
            SecretAction::Set { name, local } => {
                let set = secret::set_from_input(&paths, name, secret::scope(local)).await?;
                println!("{set:#}");
                return Ok(());
            }
            SecretAction::Remove { name, local } => FullNodeCommand::RemoveSecret {
                name,
                scope: secret::scope(local),
            }
            .into(),
            SecretAction::List { json } => FullNodeCommand::Secrets {
                output: Output::for_json(json),
            }
            .into(),
        },
    };
    let output = command.output();
    let data = client::Client::connect(&paths.socket())
        .await?
        .request(command)
        .await?;
    match output {
        Output::Json => {
            show_note(&data);
            println!("{data:#}");
        }
        Output::Document => {
            let document: String = serde_json::from_value(data)?;
            println!("{document}");
        }
    }
    Ok(())
}

/// The daemon reads these paths from its own working directory.
fn absolute(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    Ok(paths
        .iter()
        .map(std::path::absolute)
        .collect::<Result<_, _>>()?)
}

/// A Log position written `<epoch>:<seq>`.
fn position(text: &str) -> Result<enco_core::LogPos, String> {
    let (epoch, seq) = text
        .split_once(':')
        .ok_or_else(|| format!("{text}: expected <epoch>:<seq>"))?;
    let number = |part: &str| {
        part.parse::<u64>()
            .map_err(|error| format!("{text}: {part}: {error}"))
    };
    Ok(enco_core::LogPos {
        epoch: enco_core::Epoch(number(epoch)?),
        seq: enco_core::Seq(number(seq)?),
    })
}
