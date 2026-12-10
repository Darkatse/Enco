//! Connection declarations, validated once when registered and consumed at connection boundaries.
use enco_core::{BaseUrl, NodeName, Nodes, PluginName, SecretName};
use enco_kernel::{
    Affinity, ChannelSettings, ConfigTable, KernelSettings, SettingsError, TableDeclaration,
    TableOwner, Use, UseTarget, parse_table,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// One configured account and its host routing policy.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ConnectionSettings {
    /// Registered mapper plugin.
    pub plugin: PluginName,
    /// Service origin, with an optional base path.
    pub base_url: BaseUrl,
    /// Protocol ID of the owner.
    pub owner: String,
    /// The nodes this account may run on, in the owner's order of preference.
    pub nodes: Nodes,
    /// The mapper's declared credential names mapped to the secrets that fill them; these are
    /// the secrets the account reads.
    #[serde(default)]
    pub secrets: BTreeMap<String, SecretName>,
    /// Maximum number of earlier group messages quoted with the next input.
    #[serde(default)]
    pub context: usize,
    /// Profile for the Sessions this connection creates for groups; absent, it serves private
    /// conversations only.
    pub group_profile: Option<enco_core::ProfileName>,
    /// IDs of the realms private to the owner, such as Discord server IDs; each conversation in
    /// them is private and gets its own root Session.
    ///
    /// IDs are nonblank and matched exactly; an empty set leaves privacy to the protocol.
    #[serde(default)]
    pub private_realms: BTreeSet<String>,
    /// Whether to open a conversation for a child Session that works for its parent while the
    /// parent shows here; defaults to true.
    ///
    /// Disabling this leaves conversations already opened in use until their child is archived.
    #[serde(default = "default_show_children")]
    pub show_children: bool,
    /// The connection's name in the `channel` table; a Session it creates without a name of the
    /// conversation's own is named after it and the conversation.
    #[serde(skip)]
    pub name: String,
}

fn default_show_children() -> bool {
    true
}

impl ConnectionSettings {
    /// Whether `node` holds this account, and so runs its connection.
    ///
    /// The first of `nodes` holds it. An account has at most one holder, and nothing can yet
    /// prove that an earlier holder stopped, so the holder never moves to another node.
    pub fn held_by(&self, node: &NodeName) -> bool {
        self.nodes.first() == node
    }

    pub(super) fn transport(&self) -> ChannelSettings {
        ChannelSettings {
            base_url: self.base_url.clone(),
            secrets: self.secrets.clone(),
        }
    }
}

/// Each account of `document`'s `channel` table that `node` holds, with each secret its
/// `secrets` name, in account order.
///
/// A table that cannot be read runs no account, and reads nothing; the registry reports it.
pub(crate) fn account_secrets(
    document: &Value,
    node: &NodeName,
) -> impl Iterator<Item = (String, SecretName)> {
    read(document)
        .unwrap_or_default()
        .into_values()
        .filter(|account| account.held_by(node))
        .flat_map(|account| {
            let name = account.name;
            account
                .secrets
                .into_values()
                .map(move |secret| (name.clone(), secret))
        })
}

pub(super) fn read(
    document: &Value,
) -> Result<BTreeMap<String, ConnectionSettings>, SettingsError> {
    let mut settings: BTreeMap<String, ConnectionSettings> =
        parse_table::<Option<_>>(document, "channel")?.unwrap_or_default();
    for (name, setting) in &mut settings {
        setting.name.clone_from(name);
    }
    Ok(settings)
}

fn declare(document: &Value, kernel: &KernelSettings) -> Result<TableDeclaration, SettingsError> {
    let mut declared = TableDeclaration::default();
    let memory_tools =
        crate::memory_tool_specs().map_err(|error| SettingsError::new("channel", error))?;
    for (name, settings) in read(document)? {
        let table = format!("channel.{name}");
        if settings.owner.trim().is_empty() {
            return Err(SettingsError::new(&table, "owner must not be empty"));
        }
        if settings
            .private_realms
            .iter()
            .any(|realm| realm.trim().is_empty())
        {
            return Err(SettingsError::new(
                &table,
                "private_realms IDs must not be empty",
            ));
        }
        if let Some(name) = &settings.group_profile {
            let profile = kernel.profiles.get(name).ok_or_else(|| {
                SettingsError::new(&table, format!("unknown group_profile {name}"))
            })?;
            if profile.owner_context
                || profile
                    .tools
                    .as_ref()
                    .is_none_or(|tools| memory_tools.iter().any(|tool| tools.contains(&tool.name)))
            {
                return Err(SettingsError::new(
                    &table,
                    "group_profile must disable owner_context and use a tools whitelist without memory tools",
                ));
            }
        }
        declared.affinities.push(Affinity {
            table,
            nodes: settings.nodes.clone(),
        });
        declared.uses.push(Use {
            user: format!("channel {name}"),
            target: UseTarget::Channel {
                name,
                plugin: settings.plugin.clone(),
                settings: settings.transport(),
            },
        });
    }
    Ok(declared)
}

/// Named connection tables, interpreted by the host and admitted by the registry.
pub const TABLE_OWNER: TableOwner = TableOwner {
    tables: &[ConfigTable::Named("channel")],
    declare,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn account(nodes: Option<&[&str]>) -> Value {
        let mut account = serde_json::json!({
            "plugin": "telegram",
            "base_url": "https://api.telegram.org",
            "owner": "1",
        });
        if let Some(nodes) = nodes {
            account["nodes"] = serde_json::json!(nodes);
        }
        serde_json::json!({ "channel": { "telegram": account } })
    }

    #[test]
    fn the_first_of_an_accounts_nodes_holds_it() {
        let document = account(Some(&["vps", "mac"]));
        let settings = read(&document).unwrap().remove("telegram").unwrap();
        let [vps, mac] = ["vps", "mac"].map(|name| name.parse::<NodeName>().unwrap());
        assert!(settings.held_by(&vps));
        assert!(!settings.held_by(&mac));
    }

    #[test]
    fn an_account_must_name_its_nodes() {
        assert!(read(&account(None)).is_err());
        assert!(read(&account(Some(&[]))).is_err());
    }
}
