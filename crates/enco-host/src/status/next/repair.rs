//! How a failure is repaired: the steps that remove its cause, and what follows them.
use super::{CallStep, FixTarget, OwnerAction, Step};
use enco_core::Scope;
use enco_kernel::IntentPart;

#[cfg(test)]
mod tests;

/// Steps that repair one failure, and whether repeating the failed action is then worthwhile.
pub(crate) struct Repair {
    /// Steps that remove the cause, in order.
    pub(crate) steps: Vec<Step>,
    /// Whether to repeat the failed action after `steps`.
    pub(crate) retry: bool,
}

impl Repair {
    /// No steps; repeating the failed action is all it takes.
    pub(crate) fn retry() -> Self {
        Self {
            steps: Vec::new(),
            retry: true,
        }
    }

    /// These steps, then the failed action again.
    pub(crate) fn then_retry(steps: Vec<Step>) -> Self {
        Self { steps, retry: true }
    }

    /// These steps, without repeating the failed action.
    pub(crate) fn only(steps: Vec<Step>) -> Self {
        Self {
            steps,
            retry: false,
        }
    }

    /// The repair of several failures, deduplicated, retried only when each allows it.
    pub(crate) fn all(repairs: impl IntoIterator<Item = Self>) -> Self {
        let mut combined = Self::retry();
        for repair in repairs {
            for step in repair.steps {
                if !combined.steps.contains(&step) {
                    combined.steps.push(step);
                }
            }
            combined.retry &= repair.retry;
        }
        combined
    }

    /// This repair, with what it changes in the home registered before the failed action is
    /// repeated.
    ///
    /// This is for an action that does not register the home itself.
    pub(crate) fn then_registered(mut self) -> Self {
        if self.retry && self.steps.iter().any(|step| matches!(step, Step::Fix(_))) {
            self.steps.push(CallStep::Register.into());
        }
        self
    }

    /// This repair, made to what is registered instead of the home.
    ///
    /// This is for a node that does not start on what is registered: no change of its home
    /// repairs that, and no Agent runs on it.
    pub(crate) fn of_registered(mut self) -> Self {
        let before = self.steps.len();
        self.steps.retain(|step| matches!(step, Step::AskOwner(_)));
        if self.steps.len() < before {
            self.steps
                .push(Step::AskOwner(OwnerAction::RepairRegistered));
        }
        self
    }

    /// The steps, then `retry` when this repair allows repeating the failed action.
    ///
    /// This is for an operation, which whoever called it repeats.
    pub(crate) fn followed_by(mut self, retry: Step) -> Vec<Step> {
        if self.retry {
            self.steps.push(retry);
        }
        self.steps
    }

    /// The steps, then what has this node try again where they do not bring that about by
    /// themselves.
    ///
    /// This is for a situation of what the node runs, which no caller repeats. The step that
    /// asks most decides: a change in the home is registered whatever else was repaired, and a
    /// repair without steps leaves only the asking. A repair that a try cannot follow ends with
    /// its own steps.
    pub(crate) fn then_tried(self) -> Vec<Step> {
        if !self.retry {
            return self.steps;
        }
        let after = self.steps.iter().map(Try::after).max();
        let mut steps = self.steps;
        match after.unwrap_or(Try::Asked) {
            Try::ByItself => {}
            Try::Asked => steps.push(CallStep::CatchUp.into()),
            Try::Registered => steps.push(CallStep::Register.into()),
        }
        steps
    }
}

/// What it takes, once a step of a repair is done, for the node to try again.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Try {
    /// Nothing more: the node tries by itself when the step is done.
    ByItself,
    /// The node is asked to, with an apply that finds nothing to register.
    Asked,
    /// The step changed the home, and registering the change takes the node through.
    Registered,
}

impl Try {
    fn after(step: &Step) -> Self {
        match step {
            Step::Fix(_) => Self::Registered,
            // The node tries when its secrets change and when Enco restarts.
            Step::AskOwner(OwnerAction::Secret { .. } | OwnerAction::Restart) => Self::ByItself,
            Step::AskOwner(_) | Step::Call(_) => Self::Asked,
        }
    }
}

/// The repair for a failure attributed to one part of the intent.
pub(crate) fn repair(part: &IntentPart) -> Repair {
    match part {
        IntentPart::Code { plugin } => Repair::then_retry(vec![Step::Fix(FixTarget::Source {
            name: plugin.clone(),
        })]),
        IntentPart::Settings { plugin } => {
            Repair::then_retry(vec![Step::Fix(FixTarget::PluginSettings {
                name: plugin.clone(),
            })])
        }
        IntentPart::CodeOrSettings { plugin } => {
            Repair::then_retry(vec![Step::Fix(FixTarget::SourceOrSettings {
                name: plugin.clone(),
            })])
        }
        IntentPart::Tool { name, plugins } => {
            Repair::then_retry(vec![Step::Fix(FixTarget::Tool {
                name: name.clone(),
                plugins: plugins.clone(),
            })])
        }
        IntentPart::Name { name } => {
            Repair::only(vec![Step::Fix(FixTarget::Name { name: name.clone() })])
        }
        IntentPart::Entry { entry } => Repair::then_retry(vec![Step::Fix(match entry {
            enco_kernel::ConfigEntry::Channel { name } => FixTarget::Table {
                scope: Scope::Space,
                name: format!("channel.{name}"),
            },
            enco_kernel::ConfigEntry::Endpoint { endpoint } => FixTarget::Endpoint {
                name: endpoint.clone(),
            },
            enco_kernel::ConfigEntry::Composer { profile } => FixTarget::Table {
                scope: Scope::Space,
                name: format!("{}.{profile}", enco_kernel::PROFILE_TABLE.name()),
            },
        })]),
        IntentPart::Table { scope, table } => {
            Repair::then_retry(vec![Step::Fix(FixTarget::Table {
                scope: *scope,
                name: table.clone(),
            })])
        }
        IntentPart::Factory { plugin } => {
            Repair::only(vec![Step::AskOwner(OwnerAction::FactoryCode {
                name: plugin.clone(),
            })])
        }
        IntentPart::Plugin { .. } => Repair::then_retry(vec![CallStep::Recheck.into()]),
        IntentPart::ProfileInstructions { profile } => {
            Repair::then_retry(vec![Step::Fix(FixTarget::ProfileInstructions {
                profile: profile.clone(),
            })])
        }
        IntentPart::Secret { name } => {
            Repair::then_retry(vec![Step::AskOwner(OwnerAction::Secret {
                name: name.clone(),
            })])
        }
    }
}
