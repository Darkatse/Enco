//! The subset of Enco's public CLI output used by the evaluator.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(crate) struct Status {
    pub(crate) node: Node,
    pub(crate) plugins: std::collections::BTreeMap<String, PluginUnit>,
}

#[derive(Deserialize)]
pub(crate) struct Node {
    pub(crate) sessions: Vec<Listed>,
}

#[derive(Deserialize)]
pub(crate) struct PluginUnit {
    pub(crate) running: Option<Plugin>,
    pub(crate) registered: Option<Registered>,
}

impl PluginUnit {
    /// This host's factory code for the plugin, absent when it ships none.
    pub(crate) fn factory(&self) -> Option<&str> {
        let factory = self.registered.as_ref()?.factory.as_ref()?;
        Some(&factory.artifact)
    }
}

/// What the latest registration holds for one plugin; only its identity and this host's factory
/// code are read.
#[derive(Deserialize)]
pub(crate) struct Registered {
    pub(crate) id: String,
    pub(crate) factory: Option<Factory>,
}

/// The code this host ships for a name it reserves.
#[derive(Deserialize)]
pub(crate) struct Factory {
    pub(crate) artifact: String,
}

#[derive(Deserialize)]
pub(crate) struct Plugin {
    pub(crate) running: Running,
}

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Running {
    Serving {
        name: String,
        activation: Activation,
    },
    Unavailable {
        name: String,
        activation: Activation,
    },
    Stopped,
}

#[derive(Deserialize)]
pub(crate) struct Activation {
    pub(crate) reference: PluginActivation,
}

/// A plugin's reference to the code it runs; only the code it names is read.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum PluginActivation {
    Generation {
        registration: u64,
        factory: Option<String>,
    },
    Factory {
        artifact: String,
    },
}

impl PluginActivation {
    /// The code it names.
    pub(crate) fn code(&self) -> PluginCode {
        match self {
            Self::Generation {
                registration,
                factory,
            } => PluginCode::Generation {
                registration: *registration,
                factory: factory.clone(),
            },
            Self::Factory { artifact } => PluginCode::Factory {
                artifact: artifact.clone(),
            },
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Entry {
    pub(crate) body: EntryBody,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum EntryBody {
    EventConsumed {
        event: Event,
    },
    RoundStarted,
    AttemptStarted {
        attempt: String,
        purpose: Purpose,
        round: String,
    },
    AttemptSettled {
        attempt: String,
        result: AttemptResult,
    },
    ToolCallStarted {
        call: String,
        executor: Executor,
    },
    ToolCallSettled {
        call: String,
        outcome: Settlement,
        content: String,
        outgoing: Option<Outgoing>,
    },
    RunEnded {
        end: RunEnd,
    },
    #[serde(other)]
    Other,
}

/// Who runs a tool call: the node its Session is on, or another.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Executor {
    Local { code: ToolCode },
    Remote,
}

impl Executor {
    /// The plugin code that runs the call, as [`ToolCode::name`] gives it; none for the host's own
    /// tools and for a call that another node runs, whose code is not recorded.
    pub(crate) fn plugin_code(&self, factory: &BTreeMap<String, String>) -> Option<String> {
        match self {
            Self::Local { code } => code.name(factory),
            Self::Remote => None,
        }
    }
}

/// The code behind a tool call: a plugin's, or the host's own.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum ToolCode {
    Plugin {
        plugin: String,
        code: PluginCode,
    },
    #[serde(other)]
    Native,
}

impl ToolCode {
    /// Plugin code as Enco's text names it, given this host's factory code by plugin ID;
    /// native code has no such name.
    pub(crate) fn name(&self, factory: &BTreeMap<String, String>) -> Option<String> {
        match self {
            Self::Plugin { plugin, code } => {
                Some(code.name(factory.get(plugin).map(String::as_str)))
            }
            Self::Native => None,
        }
    }
}

/// A plugin's code, named within the plugin.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum PluginCode {
    Generation {
        registration: u64,
        factory: Option<String>,
    },
    Factory {
        artifact: String,
    },
}

impl PluginCode {
    /// Plugin code as Enco's text names it, given this host's factory code for the plugin:
    /// `registration 15`, `this host's factory code`, or `another host's factory code with the
    /// settings of registration 15`.
    pub(crate) fn name(&self, factory: Option<&str>) -> String {
        let host = |artifact: &str| {
            if Some(artifact) == factory {
                "this host's factory code"
            } else {
                "another host's factory code"
            }
        };
        match self {
            Self::Generation {
                registration,
                factory: None,
            } => format!("registration {registration}"),
            Self::Generation {
                registration,
                factory: Some(artifact),
            } => format!(
                "{} with the settings of registration {registration}",
                host(artifact)
            ),
            Self::Factory { artifact } => host(artifact).into(),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Outgoing {
    pub(crate) text: String,
    pub(crate) file: Option<OutgoingFile>,
}

#[derive(Deserialize)]
pub(crate) struct OutgoingFile {
    pub(crate) name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Purpose {
    Reply,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub(crate) struct Event {
    pub(crate) body: EventBody,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum EventBody {
    UserMessage {
        text: String,
    },
    Reminder {
        text: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum AttemptResult {
    Completed { message: Message, usage: Usage },
    Failed,
    Overflow,
}

#[derive(Deserialize)]
pub(crate) struct Message {
    pub(crate) parts: Vec<Part>,
}

#[derive(Deserialize)]
pub(crate) struct Usage {
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    pub(crate) cached_input_tokens: Option<u64>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Part {
    Text {
        text: String,
    },
    ToolCall {
        id: String,
        name: String,
        arguments: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Settlement {
    Ok,
    Failed { failure: Failure },
    Unknown { failure: Failure },
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Failure {
    pub(crate) code: String,
    pub(crate) message: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum RunEnd {
    Completed,
    BudgetExhausted,
    Interrupted,
    Continued,
    Cancelled,
    Backtracked,
    Halted,
    Failed { failure: Failure },
}

/// A Session as `enco sessions` and `enco status --json` list it.
#[derive(Deserialize)]
pub(crate) struct Listed {
    pub(crate) id: String,
    pub(crate) name: String,
    /// Present when another node holds it; which one, the evaluator does not read.
    pub(crate) holder: Option<serde::de::IgnoredAny>,
    /// What it is doing now; absent when another node holds it.
    pub(crate) state: Option<State>,
}

/// What a Session is doing.
#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    /// It executes a Run.
    Running,
    #[serde(other)]
    Other,
}
