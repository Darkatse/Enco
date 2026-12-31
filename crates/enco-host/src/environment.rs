//! Giving the registered environment and the home to the processes the host starts, and keeping
//! the secrets it gave them out of the output it returns.
//!
//! The kernel owns which variables are registered. This module is the one place that sets them
//! on a process, so every process the host starts for the owner's work is created here.
use crate::output::{Masked, TextStream};
use enco_core::Home;
use enco_kernel::{Environment, Given, OpenSecrets};
use std::sync::Arc;
use tokio::process::Command;

/// The variables a process is given: `ENCO_HOME`, and the registered ones with the secrets open
/// when this was taken.
pub(crate) struct ChildEnvironment {
    home: Home,
    environment: Arc<Environment>,
    open: Arc<OpenSecrets>,
}

impl ChildEnvironment {
    /// `home`, and `environment` with the secrets `open` holds.
    pub fn new(home: Home, environment: Arc<Environment>, open: Arc<OpenSecrets>) -> Self {
        Self {
            home,
            environment,
            open,
        }
    }

    /// A command running `program` with `ENCO_HOME` and the registered variables set on top of
    /// the environment the host inherited.
    ///
    /// What the caller sets afterwards outranks them.
    /// A variable that names a secret this node cannot open is removed, so the process runs
    /// without it whatever the host inherited. A program given without a directory is looked up
    /// in the `PATH` the process gets.
    pub fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command.env(Home::VARIABLE, self.home.as_str());
        for (name, given) in self.environment.given(&self.open) {
            match given {
                Given::Text(text) => command.env(name.as_str(), text),
                Given::Secret { value, .. } => command.env(name.as_str(), value.expose()),
                Given::Unset { .. } => command.env_remove(name.as_str()),
            };
        }
        command
    }

    /// Reads the output of a process that was given these variables as text, in which each secret
    /// among them shows as `[redacted:<name>]`.
    pub fn text_stream(&self) -> TextStream {
        let secrets = self.environment.given(&self.open);
        TextStream::new(
            secrets
                .filter_map(|(_, given)| match given {
                    Given::Secret { name, value } => Some(Masked {
                        value: value.expose().into(),
                        shown: format!("[redacted:{name}]"),
                    }),
                    Given::Text(_) | Given::Unset { .. } => None,
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enco_core::Scope;
    use enco_kernel::{OpenSecret, SecretValue, SecretVersion};
    use serde_json::json;

    fn environment(variables: serde_json::Value, secrets: &[(&str, &str)]) -> ChildEnvironment {
        let environment =
            Environment::from_document(&json!({ "env": variables }), Scope::Space).unwrap();
        let open = secrets
            .iter()
            .map(|(name, value)| {
                let secret = OpenSecret {
                    value: SecretValue::new((*value).into()).unwrap(),
                    version: SecretVersion {
                        scope: Scope::Space,
                        number: 1,
                    },
                };
                (name.parse().unwrap(), secret)
            })
            .collect();
        let home = Home::new("/home/enco".into()).unwrap();
        ChildEnvironment::new(home, Arc::new(environment), Arc::new(open))
    }

    #[test]
    fn output_shows_the_secrets_among_the_given_variables_by_name_and_nothing_else_is_hidden() {
        let environment = environment(
            json!({
                "PLAIN": "text",
                "TOKEN": { "secret": "token" },
                "ABSENT": { "secret": "absent" },
            }),
            &[("token", "abc"), ("unused", "xyz")],
        );
        let mut stream = environment.text_stream();
        let shown = [stream.push(b"text abc xyz"), stream.finish()].concat();
        assert_eq!(shown, "text [redacted:token] xyz");
    }
}
