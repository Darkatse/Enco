//! What a node is like to work on.
use crate::{Home, Machine, NodeRef, RegisteredText, Variable, WorkingDir};
use serde::{Deserialize, Serialize};

/// A node: its machine, and what it registers for the work done there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeDescription {
    /// Which node it is.
    pub node: NodeRef,
    /// The machine it runs on.
    pub machine: Machine,
    /// The variables registered for the processes Enco starts there, in name order, each as such a
    /// process got it when this description was made.
    pub environment: Vec<Variable>,
    /// The README it registers; none when it registers none.
    pub readme: Option<RegisteredText>,
}

/// What a node tells a Session on another node before it runs the Session's calls.
///
/// It says what the Agent would be told on arriving there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Introduction {
    /// Which node it is, with its machine and what it registers.
    pub description: NodeDescription,
    /// Its home, which `$ENCO_HOME` names in a call that runs there.
    pub home: Home,
    /// The directory a call that names it works in.
    pub working_dir: WorkingDir,
}
