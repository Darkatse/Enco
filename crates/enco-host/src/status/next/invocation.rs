//! A call step written as the tool call to make: the tool, its arguments, and which of them the
//! Agent writes itself.
use super::CallStep;
use crate::{
    development::{
        AgentReason, ApplyArguments, DevelopmentCall, HistoryPoint, HistoryQuery, RenameArguments,
        RewindArguments, STATUS, ScaffoldArguments,
    },
    status::StatusArguments,
};
use serde::Serialize;

/// A suggested call, serialized only where a document or JSON result is written.
#[derive(Clone, Debug, Serialize)]
pub struct Invocation {
    /// The name of the tool to call.
    pub tool: &'static str,
    /// The arguments to call it with.
    pub arguments: SuggestedArguments,
    /// Arguments the Agent writes itself, such as `reason`; the suggestion holds placeholders.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub agent_supplies: Vec<&'static str>,
}

/// The arguments of a suggested call.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum SuggestedArguments {
    /// The arguments of a development tool, with placeholders where the Agent writes.
    Development(DevelopmentCall<AgentReason>),
    /// The arguments of `self_status`.
    Status(StatusArguments),
}

impl Invocation {
    /// Suggest this call, naming the arguments the Agent writes itself.
    fn new(call: DevelopmentCall<AgentReason>) -> Self {
        let agent_supplies = match &call {
            DevelopmentCall::Apply(_) | DevelopmentCall::Rename(_) => vec!["reason"],
            DevelopmentCall::History(_)
            | DevelopmentCall::Rewind(_)
            | DevelopmentCall::Scaffold(_) => Vec::new(),
        };
        Self {
            tool: call.tool().name(),
            arguments: SuggestedArguments::Development(call),
            agent_supplies,
        }
    }

    /// Suggest reading `self_status`.
    fn status() -> Self {
        Self {
            tool: STATUS,
            arguments: SuggestedArguments::Status(StatusArguments {}),
            agent_supplies: Vec::new(),
        }
    }
}

impl CallStep {
    /// The tool call for this step; `agent_supplies` names the arguments the Agent writes itself.
    pub fn invocation(&self) -> Invocation {
        Invocation::new(match self {
            Self::Review => DevelopmentCall::History(HistoryQuery::Compare {
                from: None,
                to: HistoryPoint::Home,
            }),
            Self::Compare(query) => DevelopmentCall::History(query.clone()),
            Self::List(before) => DevelopmentCall::History(HistoryQuery::List {
                before: before.clone(),
            }),
            Self::Show(registration) => DevelopmentCall::History(HistoryQuery::Compare {
                from: None,
                to: HistoryPoint::Registration(registration.clone()),
            }),
            Self::Register | Self::RegisterRemoval | Self::CatchUp => {
                DevelopmentCall::Apply(ApplyArguments {
                    reason: AgentReason,
                })
            }
            Self::Discard {
                registration,
                paths,
            }
            | Self::Restore {
                registration,
                paths,
            }
            | Self::Overwrite {
                registration,
                paths,
            } => DevelopmentCall::Rewind(RewindArguments {
                registration: registration.clone(),
                paths: Some(paths.clone()),
                overwrite: true,
            }),
            Self::KeepRunning { registration, path } => DevelopmentCall::Rewind(RewindArguments {
                registration: (*registration).into(),
                paths: Some(vec![path.clone()]),
                overwrite: false,
            }),
            Self::Rewind(args) => DevelopmentCall::Rewind(args.clone()),
            Self::RecordName { name, to } | Self::Rename { name, to } => {
                DevelopmentCall::Rename(RenameArguments {
                    name: name.clone(),
                    to: to.clone(),
                    reason: AgentReason,
                })
            }
            Self::TakeOver { name } => {
                DevelopmentCall::Scaffold(ScaffoldArguments { name: name.clone() })
            }
            Self::Recheck => return Invocation::status(),
        })
    }
}
