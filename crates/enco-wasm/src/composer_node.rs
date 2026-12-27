//! Converts what a composer is told of a node: the one a Round runs on, or one that introduced
//! itself.
//!
//! Records are destructured in full, so a field added on the host's side fails to compile until
//! someone decides how it crosses.
use crate::bindings::composers as wire;
use enco_core::*;
use enco_kernel::OtherNode;

/// Another node a Session can work on, by name alone: its identity is Enco's own.
pub(super) fn other_node(other: &OtherNode) -> wire::OtherNode {
    let OtherNode {
        node: NodeRef { id: _, name },
        uptime,
    } = other;
    wire::OtherNode {
        name: name.to_string(),
        uptime: match uptime {
            Uptime::AlwaysOn => wire::Uptime::AlwaysOn,
            Uptime::OftenOffline => wire::Uptime::OftenOffline,
        },
    }
}

/// The node of `description`, by name alone: its identity is Enco's own.
pub(super) fn node(description: &NodeDescription) -> wire::Node {
    let NodeDescription {
        node: NodeRef { id: _, name },
        machine:
            Machine {
                system,
                architecture,
                cores,
                memory,
            },
        environment,
        readme,
    } = description;
    wire::Node {
        name: name.to_string(),
        machine: wire::Machine {
            system: system.clone(),
            architecture: architecture.clone(),
            cores: *cores,
            memory: *memory,
        },
        readme: readme.as_ref().map(|readme| readme.as_str().into()),
        environment: environment
            .iter()
            // Which file registers a variable is for whoever edits it, and status says it.
            .map(
                |Variable {
                     name,
                     value,
                     origin: _,
                 }| wire::Variable {
                    name: name.to_string(),
                    value: match value {
                        VariableValue::Text(text) => wire::VariableValue::Text(text.clone()),
                        VariableValue::Secret(secret) => {
                            wire::VariableValue::Secret(secret.to_string())
                        }
                        VariableValue::Unset(secret) => {
                            wire::VariableValue::Unset(secret.to_string())
                        }
                    },
                },
            )
            .collect(),
    }
}

pub(super) fn introduction(introduction: &Introduction) -> wire::Introduction {
    let Introduction {
        description,
        home,
        working_dir,
    } = introduction;
    wire::Introduction {
        node: node(description),
        home: home.as_str().into(),
        working_dir: working_dir.path_str().into(),
    }
}
