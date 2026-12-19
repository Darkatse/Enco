//! The secrets table that status and `enco secret list` show: one row per kept secret, then one
//! per secret this node reads and that has no row.
use super::{cell, code};
use crate::status::{SecretUser, Secrets};
use enco_core::SecretScope;
use enco_kernel::SecretStanding;

impl Secrets {
    /// The secrets as a Markdown table, or a sentence when there are none.
    pub fn document(&self) -> String {
        if self.kept.is_empty() && self.missing.is_empty() {
            return "No secret holds a value, and nothing on this node reads one.\n".into();
        }
        let mut out = String::from(
            "| Secret | Kept | Version | Opened by | Here | Read here by |\n|---|---|---|---|---|---|\n",
        );
        for kept in &self.kept {
            let secret = &kept.secret;
            let scope = match secret.scope {
                SecretScope::Space => "Space",
                SecretScope::Local => "this node only",
            };
            let members: Vec<_> = secret.members.iter().map(|name| code(name)).collect();
            let standing = match &secret.standing {
                SecretStanding::Open => "open".into(),
                SecretStanding::NotUsedHere => "not used here".into(),
                SecretStanding::Unopenable { reason } => {
                    format!("does not open with this node's key: {reason}")
                }
            };
            out.push_str(&format!(
                "| {} | {scope} | {} | {} | {} | {} |\n",
                code(&secret.name),
                secret.version,
                members.join(", "),
                cell(&standing),
                cell(&readers(&kept.readers)),
            ));
        }
        let unlisted = self.missing.iter().filter(|missing| {
            !self
                .kept
                .iter()
                .any(|kept| kept.secret.name == missing.name)
        });
        for missing in unlisted {
            out.push_str(&format!(
                "| {} | no value | | | not open | {} |\n",
                code(&missing.name),
                cell(&readers(&missing.readers)),
            ));
        }
        out
    }
}

/// What reads a secret, as a list of configuration entries.
pub(super) fn readers(readers: &[SecretUser]) -> String {
    if readers.is_empty() {
        return "nothing".into();
    }
    readers
        .iter()
        .map(|reader| match reader {
            SecretUser::Plugin(name) => format!("plugin {}", code(name)),
            SecretUser::Endpoint(name) => format!("endpoint {}", code(name)),
            SecretUser::Channel(name) => format!("channel {}", code(name)),
            SecretUser::Variable(name) => format!("variable {}", code(name.as_str())),
        })
        .collect::<Vec<_>>()
        .join(", ")
}
