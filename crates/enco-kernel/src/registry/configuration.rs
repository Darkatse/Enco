use super::*;
use crate::NodeSettings;

/// The registry owns the named settings sections of plugins.
pub const PLUGIN_SETTINGS_TABLE: ConfigTable = ConfigTable::Named("plugin");

/// Parse plugin settings using the same ownership boundary as registration.
pub fn plugin_settings(
    document: &serde_json::Value,
) -> Result<BTreeMap<PluginName, PluginSettings>, SettingsError> {
    document.get(PLUGIN_SETTINGS_TABLE.name()).map_or_else(
        || Ok(BTreeMap::new()),
        |value| {
            serde_json::from_value(value.clone()).map_err(|error| {
                SettingsError::new(PLUGIN_SETTINGS_TABLE.name(), error.to_string())
            })
        },
    )
}

/// What a configuration document declares, by this host's reading of its tables.
///
/// One given out by this module covers every table of the document. Only a configuration that
/// runs may lack some, and it says which: [`ActiveConfig`] holds them as `invalid`.
pub(super) struct Declaration {
    pub kernel: KernelSettings,
    pub uses: Vec<Use>,
    pub affinities: Vec<Affinity>,
    pub plugin_settings: BTreeMap<PluginName, PluginSettings>,
}

/// Ownership is a property of the composition, independent of any document.
pub(super) fn check_owners(owners: &[TableOwner]) -> Result<(), RegistryError> {
    let mut names = std::collections::BTreeSet::new();
    for table in tables(owners) {
        if !names.insert(table.name()) {
            return Err(RegistryFault::TableOwner(table.name().into()).into());
        }
    }
    Ok(())
}

/// What `document` declares in the tables this host interprets, and why it does not interpret
/// each of the others; fails when one of those is the kernel's own.
///
/// It reads the document alone. Whether the nodes are members of the Space changes over time,
/// so that is checked when a document is offered, not whenever one is interpreted.
fn declare_readable(
    document: &serde_json::Value,
    deps: &RegistryDeps,
) -> Result<(Declaration, Vec<SettingsError>), SettingsError> {
    let owners = &deps.owners;
    let kernel = KernelSettings::from_document(document, &deps.composer)?;
    for (name, profile) in &kernel.profiles {
        if profile.requires_lifeline
            && let Some(tools) = &profile.tools
        {
            let missing: Vec<_> = deps
                .lifeline
                .iter()
                .filter(|name| !tools.contains(*name))
                .collect();
            if !missing.is_empty() {
                return Err(SettingsError::new(
                    format!("profile.{name}"),
                    format!(
                        "tools must include the required lifeline: {}",
                        missing
                            .iter()
                            .map(|name| name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
        }
    }
    let tables = document
        .as_object()
        .ok_or_else(|| SettingsError::new("config", "expected a document of named tables"))?;
    let mut invalid = tables
        .keys()
        .filter(|table| !self::tables(owners).any(|known| known.name() == table.as_str()))
        .map(|table| SettingsError::new(table, "no table owner"))
        .collect::<Vec<_>>();
    let mut uses = kernel.uses();
    let mut affinities = kernel.affinities();
    for owner in owners {
        match (owner.declare)(document, &kernel) {
            Ok(declared) => {
                uses.extend(declared.uses);
                affinities.extend(declared.affinities);
            }
            Err(error) => invalid.push(error),
        }
    }
    let declaration = Declaration {
        kernel,
        uses,
        affinities,
        plugin_settings: plugin_settings(document)?,
    };
    Ok((declaration, invalid))
}

/// Every table of the Space's configuration, by its owner's declaration.
pub(super) fn tables(owners: &[TableOwner]) -> impl Iterator<Item = ConfigTable> + '_ {
    KernelSettings::TABLES
        .into_iter()
        .chain([PLUGIN_SETTINGS_TABLE])
        .chain(owners.iter().flat_map(|owner| owner.tables.iter().copied()))
}

/// The sections that differ between two documents, at the granularity `tables` declare: the
/// same ownership declaration and validation use.
pub(super) fn changed_sections(
    before: Option<&serde_json::Value>,
    after: &serde_json::Value,
    tables: &[ConfigTable],
) -> Vec<String> {
    let before_table = |name: &str| before.and_then(|document| document.get(name));
    let keys: std::collections::BTreeSet<_> = before
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flat_map(|document| document.keys())
        .chain(
            after
                .as_object()
                .into_iter()
                .flat_map(|document| document.keys()),
        )
        .collect();
    let mut changed = Vec::new();
    for name in keys {
        let old = before_table(name);
        let new = after.get(name);
        if old == new {
            continue;
        }
        let named = tables
            .iter()
            .find(|table| table.name() == name)
            .is_some_and(|table| matches!(table, ConfigTable::Named(_)));
        if named
            && old.is_none_or(serde_json::Value::is_object)
            && new.is_none_or(serde_json::Value::is_object)
        {
            let entries: std::collections::BTreeSet<_> = old
                .and_then(serde_json::Value::as_object)
                .into_iter()
                .flat_map(|object| object.keys())
                .chain(
                    new.and_then(serde_json::Value::as_object)
                        .into_iter()
                        .flat_map(|object| object.keys()),
                )
                .collect();
            changed.extend(
                entries
                    .into_iter()
                    .filter(|entry| {
                        old.and_then(|value| value.get(*entry))
                            != new.and_then(|value| value.get(*entry))
                    })
                    .map(|entry| format!("{name}.{entry}")),
            );
        } else {
            // Historical tables no longer understood by this host retain their recorded top-level name.
            changed.push(name.clone());
        }
    }
    changed
}

/// Why this host does not take a configuration of the Space, for one of its tables.
pub(super) fn refused_table(error: SettingsError) -> Cause {
    Cause::Table {
        scope: Scope::Space,
        error,
    }
}

/// The variables the processes of a node with the settings `node` get once `configuration` is the
/// Space's: those it registers, with the node's own laid over them.
///
/// Fails as registering it does, with every table this host does not interpret.
pub(super) fn environment(
    configuration: &Configuration,
    node: &NodeSettings,
    deps: &RegistryDeps,
) -> Result<Arc<Environment>, RegistryError> {
    let declaration = declare(&configuration.document, deps)?;
    Ok(Arc::new(node.environment(&declaration.kernel.environment)))
}

/// What `document` declares; fails with every table this host does not interpret.
pub(super) fn declare(
    document: &serde_json::Value,
    deps: &RegistryDeps,
) -> Result<Declaration, RegistryError> {
    let (declaration, invalid) =
        declare_readable(document, deps).map_err(|error| rejected(refused_table(error)))?;
    if invalid.is_empty() {
        Ok(declaration)
    } else {
        Err(RegistryError::Rejected(
            invalid.into_iter().map(refused_table).collect(),
        ))
    }
}

/// Intentional registration accepts only content the current host fully interprets, whose
/// entries name members of the Space.
pub(super) async fn declare_offered(
    document: &serde_json::Value,
    deps: &RegistryDeps,
) -> Result<Declaration, RegistryError> {
    let declaration = declare(document, deps)?;
    let members = deps.store.control_plane().await?.members;
    let causes: Vec<_> = unknown_nodes(&declaration.affinities, &members)
        .into_iter()
        .map(|unknown| {
            let reason = format!(
                "nodes names {}, unknown to this Space; its nodes are {}",
                list(&unknown.nodes),
                list(members.iter().map(|member| &member.name)),
            );
            refused_table(SettingsError::new(unknown.table, reason))
        })
        .collect();
    if causes.is_empty() {
        Ok(declaration)
    } else {
        Err(RegistryError::Rejected(causes))
    }
}

/// The entries of `registered`, the latest configuration registered, that name nodes which are
/// not among `members`.
///
/// Those in a table this host does not interpret are left out, and all are when that table is
/// the kernel's own. Status is still to be given then. While this node runs the configuration
/// it reports the table, and otherwise what keeps the node from running it.
pub(super) fn naming_unknown_nodes(
    deps: &RegistryDeps,
    registered: &Configuration,
    members: &[Member],
) -> Vec<UnknownNodes> {
    match declare_readable(&registered.document, deps) {
        Ok((declaration, _)) => unknown_nodes(&declaration.affinities, members),
        Err(_) => Vec::new(),
    }
}

impl ActiveConfig {
    /// A registered configuration as this host runs it; fails with every table this host does
    /// not interpret.
    ///
    /// The nodes its entries name are not checked: they were members when it was offered, and
    /// one that was removed since keeps no node from following it.
    pub(super) fn of(
        deps: &RegistryDeps,
        registered: RegisteredUnit<Configuration>,
    ) -> Result<Self, RegistryError> {
        let declaration = declare(&registered.content.document, deps)?;
        Ok(declaration.into_active(registered, Vec::new()))
    }

    /// A registered configuration as this host runs it without the tables it does not interpret,
    /// each kept with why.
    ///
    /// Fails when one of those is the kernel's own.
    pub(super) fn readable(
        deps: &RegistryDeps,
        registered: RegisteredUnit<Configuration>,
    ) -> Result<Self, RegistryError> {
        let declared = declare_readable(&registered.content.document, deps);
        let (declaration, invalid) = declared.map_err(|error| rejected(refused_table(error)))?;
        Ok(declaration.into_active(registered, invalid))
    }
}

impl State {
    /// The configuration that runs on this node, as far as this host interprets it; none before
    /// the node's first follow.
    pub fn running_config(
        &self,
        deps: &RegistryDeps,
    ) -> Result<Option<ActiveConfig>, RegistryError> {
        let registered = self.history.configuration(self.node.configuration);
        registered
            .map(|registered| ActiveConfig::readable(deps, registered))
            .transpose()
    }
}

impl Declaration {
    /// The plugins that endpoints, channels and composers name, used or not, each with the
    /// entry that names it.
    ///
    /// A plugin's own table names it as well; those are the keys of `plugin_settings`.
    pub fn named_plugins(&self) -> impl Iterator<Item = (ConfigEntry, &PluginName)> {
        let endpoints = self.kernel.endpoints().map(|endpoint| {
            let entry = ConfigEntry::Endpoint {
                endpoint: endpoint.name.clone(),
            };
            (entry, &endpoint.plugin)
        });
        // An endpoint is one entry, however many uses it has.
        let others = self.uses.iter().filter_map(|usage| match usage.target {
            UseTarget::Endpoint { .. } => None,
            UseTarget::Channel { .. } | UseTarget::Composer { .. } => {
                Some((usage.entry(), usage.plugin()))
            }
        });
        endpoints.chain(others)
    }

    /// The only way to activate content: with the declarations evaluated from it.
    fn into_active(
        self,
        registered: RegisteredUnit<Configuration>,
        invalid: Vec<SettingsError>,
    ) -> ActiveConfig {
        ActiveConfig {
            registration: registered.registration,
            document: registered.content.document,
            kernel: self.kernel,
            uses: self.uses,
            invalid,
        }
    }
}

/// Sessions name profiles, so a registration is refused while it would remove one an unarchived
/// Session on this node may still read.
///
/// This admits the registration; it holds nothing afterwards: a Session that names the profile
/// once the check has read it starts a Round that fails with `profile.unknown`.
pub(super) async fn check_profiles(
    deps: &RegistryDeps,
    kernel: &KernelSettings,
) -> Result<(), RegistryError> {
    let in_use = deps.store.profiles_in_use().await?.into_iter();
    let causes: Vec<_> = in_use
        .filter(|(profile, _)| !kernel.profiles.contains_key(profile))
        .map(|(profile, sessions)| Cause::ProfileInUse { profile, sessions })
        .collect();
    if causes.is_empty() {
        Ok(())
    } else {
        Err(RegistryError::Rejected(causes))
    }
}

/// The entries of `affinities` that name nodes which are not among `members`, each with those.
///
/// Such a name is a typo, or of a node that was removed: the entry is in effect on none of them.
fn unknown_nodes(affinities: &[Affinity], members: &[Member]) -> Vec<UnknownNodes> {
    let is_member = |node: &NodeName| members.iter().any(|member| member.name == *node);
    affinities
        .iter()
        .filter_map(|Affinity { table, nodes }| {
            let unknown = nodes.iter().filter(|node| !is_member(node));
            let nodes: Vec<_> = unknown.cloned().collect();
            (!nodes.is_empty()).then(|| UnknownNodes {
                table: table.clone(),
                nodes,
            })
        })
        .collect()
}

fn list<'a>(names: impl IntoIterator<Item = &'a NodeName>) -> String {
    let names: Vec<_> = names.into_iter().map(NodeName::as_str).collect();
    names.join(", ")
}

impl Registry {
    /// The host's repair set, also used when validating profile tool restrictions.
    pub fn lifeline(&self) -> &[String] {
        &self.deps.lifeline
    }
}
