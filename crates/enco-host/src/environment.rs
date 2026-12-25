//! Giving the registered environment and the home to the processes the host starts, and keeping
//! the secrets it gave them out of the output it returns.
//!
//! The kernel owns which variables are registered. This module is the one place that sets them
//! on a process, so every process the host starts for the owner's work is created here.
use enco_core::Home;
use enco_kernel::{Environment, Given, OpenSecrets};
use std::{borrow::Cow, sync::Arc};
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

    /// The secret values the processes were given, each with the text that stands for it in
    /// output, longest first.
    fn secrets(&self) -> Vec<(&[u8], String)> {
        let mut secrets: Vec<_> = self
            .environment
            .given(&self.open)
            .filter_map(|(_, given)| match given {
                Given::Secret { name, value } => {
                    Some((value.expose().as_bytes(), format!("[redacted:{name}]")))
                }
                Given::Text(_) | Given::Unset { .. } => None,
            })
            .collect();
        secrets.sort_by_key(|(value, _)| std::cmp::Reverse(value.len()));
        secrets
    }

    /// How many bytes beyond the part of an output that is shown must be kept, so that a secret
    /// value that starts in that part is recognized whole.
    pub fn overlap(&self) -> usize {
        self.secrets()
            .first()
            .map_or(0, |(value, _)| value.len() - 1)
    }

    /// `output` with every secret value the processes were given replaced by `[redacted:<name>]`.
    ///
    /// It finds a value as the process was given it; output that encodes or splits the value is
    /// beyond it. Where values overlap, the longest is replaced.
    pub fn mask<'o>(&self, output: &'o [u8]) -> Cow<'o, [u8]> {
        self.mask_start(output, output.len())
    }

    /// The first `shown` bytes of `output`, masked as [`Self::mask`] masks.
    ///
    /// The bytes after them only complete a value that starts among them: a value that starts
    /// later is no part of the result, however much shorter masking made what comes before.
    pub fn mask_start<'o>(&self, output: &'o [u8], shown: usize) -> Cow<'o, [u8]> {
        let shown = shown.min(output.len());
        let secrets = self.secrets();
        let found = |start: usize| {
            secrets
                .iter()
                .find(|(value, _)| output[start..].starts_with(value))
        };
        let Some(first) = (0..shown).find(|start| found(*start).is_some()) else {
            return Cow::Borrowed(&output[..shown]);
        };
        let mut masked = output[..first].to_vec();
        let mut at = first;
        while at < shown {
            match found(at) {
                Some((value, replacement)) => {
                    masked.extend_from_slice(replacement.as_bytes());
                    at += value.len();
                }
                None => {
                    masked.push(output[at]);
                    at += 1;
                }
            }
        }
        Cow::Owned(masked)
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
    fn output_shows_each_given_secret_by_its_name_and_the_longest_where_they_overlap() {
        let environment = environment(
            json!({
                "PLAIN": "abc",
                "SHORT": { "secret": "short" },
                "LONG": { "secret": "long" },
                "ABSENT": { "secret": "absent" },
            }),
            &[("short", "abc"), ("long", "abcdef"), ("unused", "xyz")],
        );
        assert_eq!(environment.overlap(), 5);
        let masked = environment.mask(b"abcdef abc abcde xyz ab");
        assert_eq!(
            String::from_utf8_lossy(&masked),
            "[redacted:long] [redacted:short] [redacted:short]de xyz ab"
        );
        assert!(matches!(
            environment.mask(b"nothing here"),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn a_value_that_starts_after_the_shown_part_stays_out_however_short_masking_made_it() {
        // The marker is shorter than the value, so masking shrinks what comes before the cut.
        let value = "0123456789abcdefghijklmnopqrst";
        let environment = environment(json!({ "K": { "secret": "k" } }), &[("k", value)]);
        // What a limit of 94 bytes keeps: the limit, then the 29 bytes that complete a value.
        let cut = &value[..10];
        let output = format!("{value}{value}{value}tail{cut}");
        let masked = environment.mask_start(output.as_bytes(), 94);
        assert_eq!(
            String::from_utf8_lossy(&masked),
            "[redacted:k][redacted:k][redacted:k]tail"
        );
        // A value the shown part cuts is replaced whole.
        let masked = environment.mask_start(output.as_bytes(), 65);
        assert_eq!(
            String::from_utf8_lossy(&masked),
            "[redacted:k][redacted:k][redacted:k]"
        );
    }

    #[test]
    fn an_environment_without_secrets_reads_no_overlap_and_changes_no_output() {
        let environment = environment(json!({ "PLAIN": "abc" }), &[("unused", "abc")]);
        assert_eq!(environment.overlap(), 0);
        assert!(matches!(environment.mask(b"abc"), Cow::Borrowed(_)));
    }
}
