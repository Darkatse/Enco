//! The kernel-owned configuration tables and their declared uses.
use crate::{
    Affinity, Budget, CompletionEndpoint, ComposerSettings, ENV_TABLE, Endpoints, Environment,
    Need, Profile, Use, UseTarget,
};
use enco_core::{
    BaseUrl, CONFIGURATION_FILE, DEFAULT_PROFILE, Modality, NodeName, NodeUnit, Nodes, PluginName,
    ProfileName, ProviderSettings, Scope, SecretName, Tz,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    num::{NonZeroU32, NonZeroUsize},
};

/// Parsed kernel tables, sampled by each consumer at its own boundary.
#[derive(Clone)]
pub struct KernelSettings {
    /// Owner's civil timezone.
    pub timezone: Tz,
    /// Maximum number of Rounds in one Run, read at each Round boundary, so a change also applies to
    /// the Runs going on.
    pub max_rounds_per_run: NonZeroU32,
    /// Maximum delegation depth; roots are depth zero.
    pub max_depth: u32,
    /// Node-wide limit for concurrently running child Sessions.
    pub max_concurrent_children: NonZeroUsize,
    /// Named model services and their facts.
    endpoints: BTreeMap<String, EndpointSpec>,
    /// Named Session policies, including `default`.
    pub profiles: BTreeMap<ProfileName, Profile>,
    /// The Space's `[env]`: the variables every node's processes get, unless the node's own
    /// configuration sets them otherwise.
    pub environment: Environment,
}

/// The tables of a node's own configuration, `node/config.toml`: those that concern the node
/// alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeSettings {
    /// The node's own `[env]`, laid over the Space's.
    pub environment: Environment,
}

impl NodeSettings {
    /// The tables a node's own configuration may hold.
    pub const TABLES: [crate::ConfigTable; 1] = [ENV_TABLE];

    /// Parse a node's own configuration.
    ///
    /// Any other table is refused, and the error says where a table every node runs with
    /// belongs.
    pub fn from_document(document: &Value) -> Result<Self, SettingsError> {
        let tables = document
            .as_object()
            .ok_or_else(|| SettingsError::new("config", "expected a document of named tables"))?;
        let own = |table: &str| Self::TABLES.iter().any(|known| known.name() == table);
        if let Some(table) = tables.keys().find(|table| !own(table)) {
            let held: Vec<_> = Self::TABLES
                .iter()
                .map(|table| format!("[{}]", table.name()))
                .collect();
            return Err(SettingsError::new(
                table,
                format!(
                    "{} holds only {}; a table every node runs with belongs in {CONFIGURATION_FILE}",
                    NodeUnit::Configuration,
                    held.join(", ")
                ),
            ));
        }
        Ok(Self {
            environment: Environment::from_document(document, Scope::Node)?,
        })
    }

    /// The variables in effect on the node while the Space's configuration registers `shared`:
    /// a variable both register is set as the node's own sets it.
    pub fn environment(&self, shared: &Environment) -> Environment {
        shared.under(&self.environment)
    }
}

/// A resolved model service, independent of its caller and code generation.
#[derive(Clone)]
pub struct Endpoint {
    /// Name of the configured model service.
    pub name: String,
    /// Registered plugin name whose exports serve this endpoint.
    pub plugin: PluginName,
    /// Durable parameters copied into AttemptStarted.
    pub settings: ProviderSettings,
    /// The nodes the owner limits this service to; absent, it is in effect on every node.
    pub nodes: Option<Nodes>,
}

impl Endpoint {
    /// Whether this service is in effect on `node`: on every node unless its `nodes` name some.
    pub(crate) fn in_effect_on(&self, node: &NodeName) -> bool {
        self.nodes.as_ref().is_none_or(|nodes| nodes.contains(node))
    }
}

/// A named model service; each user checks the facts it needs.
#[derive(Clone)]
pub struct EndpointSpec {
    /// Resolved name, plugin and invocation parameters.
    pub endpoint: Endpoint,
    /// Model's context window, if known.
    pub window_tokens: Option<NonZeroU32>,
    /// Model's output limit, if known.
    pub max_output_tokens: Option<NonZeroU32>,
    /// Embedding width, if applicable.
    pub dimensions: Option<NonZeroUsize>,
    /// Non-text input capabilities declared by the owner.
    pub accepts: BTreeSet<Modality>,
}

/// A configuration error attributed to the table that owns it.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[error("[{table}]: {message}")]
pub struct SettingsError {
    /// Owning table, including a name for endpoint and profile entries.
    pub table: String,
    /// Invalid field or relationship.
    pub message: String,
}

impl SettingsError {
    /// Attribute a parsing or validation failure to its table.
    pub fn new(table: impl Into<String>, message: impl ToString) -> Self {
        Self {
            table: table.into(),
            message: message.to_string(),
        }
    }
}

/// Parse one owner's table without interpreting other tables.
pub fn parse_table<T: DeserializeOwned>(document: &Value, table: &str) -> Result<T, SettingsError> {
    serde_json::from_value(document.get(table).cloned().unwrap_or(Value::Null))
        .map_err(|error| SettingsError::new(table, error))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Owner {
    timezone: Tz,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Run {
    max_rounds: NonZeroU32,
    max_depth: u32,
    max_concurrent_children: NonZeroUsize,
}
impl Default for Run {
    fn default() -> Self {
        Self {
            max_rounds: const { NonZeroU32::new(24).unwrap() },
            max_depth: 1,
            max_concurrent_children: const { NonZeroUsize::new(4).unwrap() },
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEndpoint {
    plugin: PluginName,
    base_url: BaseUrl,
    model: String,
    secret: Option<SecretName>,
    #[serde(default = "empty_options")]
    options: Value,
    window_tokens: Option<NonZeroU32>,
    max_output_tokens: Option<NonZeroU32>,
    dimensions: Option<NonZeroUsize>,
    #[serde(default)]
    accepts: BTreeSet<Modality>,
    nodes: Option<Nodes>,
}

fn empty_options() -> Value {
    serde_json::json!({})
}
fn enabled_by_default() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    #[serde(default)]
    description: String,
    composer: Option<ComposerSettings>,
    reply: Vec<String>,
    compaction: Vec<String>,
    #[serde(default = "enabled_by_default")]
    requires_lifeline: bool,
    tools: Option<BTreeSet<String>>,
    #[serde(default = "enabled_by_default")]
    owner_context: bool,
}

/// Named endpoint entries: `[endpoint.<name>]`.
pub const ENDPOINT_TABLE: crate::ConfigTable = crate::ConfigTable::Named("endpoint");
/// Named profile entries: `[profile.<name>]`.
pub const PROFILE_TABLE: crate::ConfigTable = crate::ConfigTable::Named("profile");

impl KernelSettings {
    /// Table ownership used by the registry's declaration evaluation.
    pub const TABLES: [crate::ConfigTable; 5] = [
        crate::ConfigTable::Single("owner"),
        crate::ConfigTable::Single("run"),
        ENDPOINT_TABLE,
        PROFILE_TABLE,
        ENV_TABLE,
    ];

    /// Parse and validate only the kernel-owned tables.
    ///
    /// A profile that names no composer uses `factory_composer` with empty options.
    pub fn from_document(
        document: &Value,
        factory_composer: &PluginName,
    ) -> Result<Self, SettingsError> {
        let owner: Owner = parse_table(document, "owner")?;
        let run: Run = parse_table::<Option<Run>>(document, "run")?.unwrap_or_default();
        let raw: BTreeMap<String, Value> = parse_table(document, ENDPOINT_TABLE.name())?;
        let mut endpoints = BTreeMap::new();
        for (name, value) in raw {
            let table = format!("{}.{name}", ENDPOINT_TABLE.name());
            let raw: RawEndpoint =
                serde_json::from_value(value).map_err(|error| SettingsError::new(&table, error))?;
            if raw.model.trim().is_empty() {
                return Err(SettingsError::new(table, "model must not be empty"));
            }
            endpoints.insert(
                name.clone(),
                EndpointSpec {
                    endpoint: Endpoint {
                        name,
                        plugin: raw.plugin,
                        settings: ProviderSettings {
                            base_url: raw.base_url,
                            model: raw.model,
                            secret: raw.secret,
                            options: raw.options,
                        },
                        nodes: raw.nodes,
                    },
                    window_tokens: raw.window_tokens,
                    max_output_tokens: raw.max_output_tokens,
                    dimensions: raw.dimensions,
                    accepts: raw.accepts,
                },
            );
        }
        let raw: BTreeMap<String, Value> = parse_table(document, PROFILE_TABLE.name())?;
        if !raw.contains_key(DEFAULT_PROFILE) {
            return Err(SettingsError::new(
                format!("{}.{DEFAULT_PROFILE}", PROFILE_TABLE.name()),
                "required for new Sessions",
            ));
        }
        let mut settings = Self {
            timezone: owner.timezone,
            max_rounds_per_run: run.max_rounds,
            max_depth: run.max_depth,
            max_concurrent_children: run.max_concurrent_children,
            endpoints,
            profiles: BTreeMap::new(),
            environment: Environment::from_document(document, Scope::Space)?,
        };
        for (name, value) in raw {
            let table = format!("{}.{name}", PROFILE_TABLE.name());
            let name: ProfileName = name
                .parse()
                .map_err(|error| SettingsError::new(&table, error))?;
            let raw: RawProfile =
                serde_json::from_value(value).map_err(|error| SettingsError::new(&table, error))?;
            let endpoints = |purpose: &str, names: &[String]| {
                let (first, rest) = names.split_first().ok_or_else(|| {
                    SettingsError::new(
                        &table,
                        format!("{purpose} must contain at least one endpoint"),
                    )
                })?;
                Ok::<_, SettingsError>(Endpoints::new(
                    settings.completion(first, &table)?,
                    rest.iter()
                        .map(|name| settings.completion(name, &table))
                        .collect::<Result<_, _>>()?,
                ))
            };
            settings.profiles.insert(
                name,
                Profile {
                    description: raw.description,
                    composer: raw.composer.unwrap_or_else(|| ComposerSettings {
                        plugin: factory_composer.clone(),
                        options: serde_json::Map::new(),
                    }),
                    reply: endpoints("reply", &raw.reply)?,
                    compaction: endpoints("compaction", &raw.compaction)?,
                    requires_lifeline: raw.requires_lifeline,
                    tools: raw.tools,
                    owner_context: raw.owner_context,
                },
            );
        }
        Ok(settings)
    }

    /// The names of the profiles `document` configures, read without interpreting them.
    ///
    /// It serves where only the names matter, as for a registered configuration this host
    /// does not run.
    pub(crate) fn profile_names(
        document: &Value,
    ) -> Result<std::collections::BTreeSet<ProfileName>, SettingsError> {
        let profiles: BTreeMap<ProfileName, Value> = parse_table(document, PROFILE_TABLE.name())?;
        Ok(profiles.into_keys().collect())
    }

    /// Every named model service, in name order.
    pub(crate) fn endpoints(&self) -> impl Iterator<Item = &Endpoint> {
        self.endpoints.values().map(|spec| &spec.endpoint)
    }

    /// Resolve a model service and attribute lookup failures to its user's table.
    pub fn endpoint(&self, name: &str, table: &str) -> Result<&EndpointSpec, SettingsError> {
        self.endpoints
            .get(name)
            .ok_or_else(|| SettingsError::new(table, format!("unknown endpoint {name}")))
    }

    /// Apply the profile's completion requirements to the endpoint's declared facts.
    fn completion(&self, name: &str, table: &str) -> Result<CompletionEndpoint, SettingsError> {
        let spec = self.endpoint(name, table)?;
        let (Some(context_tokens), Some(max_output_tokens)) =
            (spec.window_tokens, spec.max_output_tokens)
        else {
            return Err(SettingsError::new(
                table,
                format!("endpoint {name} needs window_tokens and max_output_tokens"),
            ));
        };
        if max_output_tokens >= context_tokens {
            return Err(SettingsError::new(
                table,
                format!("endpoint {name}: output must be smaller than the window"),
            ));
        }
        Ok(CompletionEndpoint {
            endpoint: spec.endpoint.clone(),
            accepts: spec.accepts.clone(),
            budget: Budget {
                context_tokens,
                max_output_tokens,
            },
        })
    }

    /// The `nodes` of each endpoint that writes them, attributed to the endpoint's table.
    pub fn affinities(&self) -> Vec<Affinity> {
        self.endpoints
            .iter()
            .filter_map(|(name, spec)| {
                Some(Affinity {
                    table: format!("{}.{name}", ENDPOINT_TABLE.name()),
                    nodes: spec.endpoint.nodes.clone()?,
                })
            })
            .collect()
    }

    /// Project each profile's requirements from its parsed endpoints.
    pub fn uses(&self) -> Vec<Use> {
        self.profiles
            .iter()
            .flat_map(|(name, profile)| {
                let composer = Use {
                    user: format!("profile {name}.composer"),
                    target: UseTarget::Composer {
                        profile: name.clone(),
                        settings: profile.composer.clone(),
                    },
                };
                std::iter::once(composer).chain(
                    [
                        ("reply", &profile.reply, true, true),
                        ("compaction", &profile.compaction, false, false),
                    ]
                    .into_iter()
                    .flat_map(move |(purpose, endpoints, tools, media)| {
                        endpoints.iter().map(move |endpoint| Use {
                            user: format!("profile {name}.{purpose}"),
                            target: UseTarget::Endpoint {
                                endpoint: endpoint.endpoint.clone(),
                                need: Need::Completion {
                                    tools,
                                    max_output_tokens: endpoint.budget.max_output_tokens,
                                    accepts: if media {
                                        endpoint.accepts.clone()
                                    } else {
                                        BTreeSet::new()
                                    },
                                },
                            },
                        })
                    }),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::candidate;

    #[test]
    fn an_endpoint_is_in_effect_on_every_node_unless_its_nodes_name_some() {
        let [mac, vps] = ["mac", "vps"].map(|name| name.parse::<NodeName>().unwrap());
        let everywhere = candidate("cloud", None).endpoint;
        assert!(everywhere.in_effect_on(&mac) && everywhere.in_effect_on(&vps));
        let limited = candidate("local", Some(&["mac"])).endpoint;
        assert!(limited.in_effect_on(&mac));
        assert!(!limited.in_effect_on(&vps));
    }
}
