use super::*;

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

pub(super) struct Declaration {
    pub kernel: KernelSettings,
    pub uses: Vec<Use>,
    pub invalid: Vec<SettingsError>,
    pub plugins: BTreeMap<PluginName, PluginSettings>,
}

/// Ownership is a property of the composition, independent of any document.
pub(super) fn check_owners(owners: &[TableOwner]) -> Result<(), RegistryError> {
    let mut names = std::collections::BTreeSet::new();
    for table in tables(owners) {
        if !names.insert(table.name()) {
            return Err(RegistryError::TableOwner(table.name().into()));
        }
    }
    Ok(())
}

/// Evaluate facts, with the `nodes` the document's entries write; each caller decides whether
/// invalid host tables prevent its operation.
///
/// It reads the document alone. Whether the nodes are members of the Space changes over time,
/// so that is checked when a document is offered, not whenever one is interpreted.
fn declare(
    document: &serde_json::Value,
    deps: &RegistryDeps,
) -> Result<(Declaration, Vec<Affinity>), SettingsError> {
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
        invalid,
        plugins: plugin_settings(document)?,
    };
    Ok((declaration, affinities))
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

/// Intentional registration accepts only content the current host fully interprets, whose
/// entries name members of the Space.
pub(super) async fn declare_offered(
    document: &serde_json::Value,
    deps: &RegistryDeps,
) -> Result<Declaration, RegistryError> {
    let (declaration, affinities) = declare_valid(document, deps)?;
    let members = deps.store.control_plane().await?.members;
    let causes: Vec<_> = unknown_nodes(affinities, &members)
        .into_iter()
        .map(|unknown| {
            let reason = format!(
                "nodes names {}, unknown to this Space; its nodes are {}",
                list(&unknown.nodes),
                list(members.iter().map(|member| &member.name)),
            );
            Cause::Table(SettingsError::new(unknown.table, reason))
        })
        .collect();
    if causes.is_empty() {
        Ok(declaration)
    } else {
        Err(RegistryError::Rejected(causes))
    }
}

/// Evaluate facts as [`declare`] does; fails with every table the current host cannot interpret.
fn declare_valid(
    document: &serde_json::Value,
    deps: &RegistryDeps,
) -> Result<(Declaration, Vec<Affinity>), RegistryError> {
    let (declaration, affinities) =
        declare(document, deps).map_err(|error| rejected(Cause::Table(error)))?;
    if !declaration.invalid.is_empty() {
        return Err(RegistryError::Rejected(
            declaration
                .invalid
                .iter()
                .cloned()
                .map(Cause::Table)
                .collect(),
        ));
    }
    Ok((declaration, affinities))
}

/// A registered configuration as this host would run it; fails with what this host does not
/// take of it.
///
/// The nodes its entries name are not checked: they were members when it was offered, and one
/// that was removed since keeps no node from following it.
pub(super) fn admitted(
    deps: &RegistryDeps,
    record: &ConfigGeneration,
) -> Result<ActiveConfig, RegistryError> {
    let (declaration, _) = declare_valid(&record.document, deps)?;
    Ok(declaration.into_active(record))
}

/// The entries of `registered`, the latest configuration registered, that name nodes which are
/// not among `members`.
///
/// None when this host cannot interpret it. Status is still to be given then: this node does not
/// run it, and what keeps it from doing so is reported for itself.
pub(super) fn naming_unknown_nodes(
    deps: &RegistryDeps,
    registered: &ConfigGeneration,
    members: &[Member],
) -> Vec<UnknownNodes> {
    match declare(&registered.document, deps) {
        Ok((_, affinities)) => unknown_nodes(affinities, members),
        Err(_) => Vec::new(),
    }
}

/// The configuration that runs on this node, with the declarations this host derives from it;
/// none before the first registration.
pub(super) fn active(
    deps: &RegistryDeps,
    state: &State,
) -> Result<Option<ActiveConfig>, RegistryError> {
    state
        .active_config()
        .map(|record| activate(deps, record))
        .transpose()
}

/// A registered configuration as this host runs it; fails when the host cannot interpret it.
pub(super) fn activate(
    deps: &RegistryDeps,
    record: &ConfigGeneration,
) -> Result<ActiveConfig, RegistryError> {
    declare(&record.document, deps)
        .map(|(declaration, _)| declaration.into_active(record))
        .map_err(RegistryError::Config)
}

impl Declaration {
    pub fn from_active(config: &ActiveConfig) -> Self {
        Self {
            kernel: config.kernel.clone(),
            uses: config.uses.clone(),
            invalid: config.invalid.clone(),
            plugins: config.plugins.clone(),
        }
    }

    /// The only way to activate content: with the declarations evaluated from it.
    pub fn into_active(self, record: &ConfigGeneration) -> ActiveConfig {
        ActiveConfig {
            registration: record.registration,
            document: record.document.clone(),
            kernel: self.kernel,
            uses: self.uses,
            invalid: self.invalid,
            plugins: self.plugins,
        }
    }
}

/// Sessions name profiles, so a registration is refused while it would remove one an unarchived
/// Session on this node may still read.
///
/// A Session's Rounds, and its descendants', read its committed view, which may become any view
/// ahead of it as the Session consumes its pending commands. This admits the registration; it
/// holds nothing afterwards: a Session that names the profile once the check has read it starts
/// a Round that fails with `profile.unknown`.
pub(super) async fn check_profiles(
    deps: &RegistryDeps,
    kernel: &KernelSettings,
) -> Result<(), RegistryError> {
    let mut stranded: BTreeMap<ProfileName, Vec<String>> = BTreeMap::new();
    for views in deps.store.unarchived_views().await? {
        let named: std::collections::BTreeSet<&ProfileName> = std::iter::once(&views.committed)
            .chain(&views.ahead)
            .map(|view| &view.profile)
            .collect();
        for profile in named {
            if !kernel.profiles.contains_key(profile) {
                stranded
                    .entry(profile.clone())
                    .or_default()
                    .push(views.committed.name.to_string());
            }
        }
    }
    if stranded.is_empty() {
        Ok(())
    } else {
        Err(RegistryError::Rejected(
            stranded
                .into_iter()
                .map(|(profile, sessions)| Cause::ProfileInUse { profile, sessions })
                .collect(),
        ))
    }
}

/// The entries of `affinities` that name nodes which are not among `members`, each with those.
///
/// Such a name is a typo, or of a node that was removed: the entry is in effect on none of them.
fn unknown_nodes(affinities: Vec<Affinity>, members: &[Member]) -> Vec<UnknownNodes> {
    let is_member = |node: &NodeName| members.iter().any(|member| member.name == *node);
    affinities
        .into_iter()
        .filter_map(|Affinity { table, nodes }| {
            let unknown = nodes.iter().filter(|node| !is_member(node));
            let nodes: Vec<_> = unknown.cloned().collect();
            (!nodes.is_empty()).then_some(UnknownNodes { table, nodes })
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
