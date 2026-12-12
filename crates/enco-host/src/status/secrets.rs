//! The secrets this node keeps and reads, as status and `enco secret list` show them; never a
//! value.
//!
//! Who reads a secret comes from the owners of the tables that name it: the registry's view for
//! plugins, endpoints and registered variables, the channel table for accounts. This is the one
//! place that joins them.
use enco_core::{PluginName, SecretName};
use enco_kernel::{ListedSecret, SecretStanding, VariableName, View};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

/// The secrets this node keeps, and those it reads and cannot open.
#[derive(Serialize)]
pub struct Secrets {
    /// Each secret that holds a value, with how it stands here and who on this node reads it,
    /// in name order.
    pub kept: Vec<KeptSecret>,
    /// Each secret this node reads and cannot open, with who reads it, in name order.
    pub missing: Vec<MissingSecret>,
}

/// A secret that holds a value, and who on this node reads it.
#[derive(Serialize)]
pub struct KeptSecret {
    /// Where it is kept, its version, who can open it and how it stands here; in JSON these sit
    /// beside `readers`.
    #[serde(flatten)]
    pub secret: ListedSecret,
    /// What on this node reads it, in order; empty when nothing does.
    pub readers: Vec<SecretUser>,
}

/// A secret this node reads and cannot open: no value of its name was open when the view was
/// built.
///
/// What reads it does not run, or fails its calls, until the owner sets it.
#[derive(Serialize)]
pub struct MissingSecret {
    /// The secret's name.
    pub name: SecretName,
    /// What on this node reads it, in order; never empty.
    pub readers: Vec<SecretUser>,
}

/// What on this node reads a secret, by the configuration entry that names it.
///
/// Readers order by kind in the order written here, then by name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
pub enum SecretUser {
    /// A plugin that runs or would run here, whose `[plugin.<name>]` settings map a fixed
    /// credential to the secret.
    Plugin(PluginName),
    /// An endpoint in effect on this node, whose `secret` names it.
    Endpoint(String),
    /// A channel account this node holds, whose `secrets` map a credential to it.
    Channel(String),
    /// A variable registered under `[env]` that names it; the processes Enco starts are given
    /// its value.
    Variable(VariableName),
}

impl Secrets {
    /// The secrets `view` was built with, and who on this node reads each by `view`'s
    /// configuration; a secret is missing when it was not open as `view` was built.
    pub fn read(view: &View) -> Self {
        let plugins = view
            .exports
            .plugin_secrets()
            .map(|(plugin, secret)| (secret.clone(), SecretUser::Plugin(plugin.clone())));
        let endpoints = view
            .endpoint_secrets()
            .map(|(endpoint, secret)| (secret.clone(), SecretUser::Endpoint(endpoint.into())));
        let channels =
            crate::channel::account_secrets(&view.config.document, view.exports.node_name())
                .map(|(account, secret)| (secret, SecretUser::Channel(account)));
        let variables = view
            .variable_secrets()
            .map(|(variable, secret)| (secret.clone(), SecretUser::Variable(variable.clone())));
        let reads = plugins
            .chain(endpoints)
            .chain(channels)
            .chain(variables)
            .collect();
        Self::of(view.exports.secrets(), reads)
    }

    /// The rows of `listed`, each with its readers among `reads`, and each secret `reads` names
    /// that no row of `listed` holds open.
    fn of(listed: &[ListedSecret], reads: BTreeSet<(SecretName, SecretUser)>) -> Self {
        let mut readers: BTreeMap<SecretName, Vec<SecretUser>> = BTreeMap::new();
        for (secret, reader) in reads {
            readers.entry(secret).or_default().push(reader);
        }
        let open = |name: &SecretName| {
            listed
                .iter()
                .any(|row| row.name == *name && row.standing == SecretStanding::Open)
        };
        Self {
            kept: listed
                .iter()
                .map(|secret| KeptSecret {
                    readers: readers.get(&secret.name).cloned().unwrap_or_default(),
                    secret: secret.clone(),
                })
                .collect(),
            missing: readers
                .into_iter()
                .filter(|(name, _)| !open(name))
                .map(|(name, readers)| MissingSecret { name, readers })
                .collect(),
        }
    }
}
