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
/// so that is checked when a document is registered, not whenever one is interpreted.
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
/// entries name nodes of the Space.
pub(super) async fn declare_valid(
    document: &serde_json::Value,
    deps: &RegistryDeps,
) -> Result<Declaration, RegistryError> {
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
    check_nodes(deps, &affinities).await?;
    Ok(declaration)
}

/// A registered configuration as this host would run it, checked as a registration that
/// brings it is.
///
/// Fails with what this host does not take of it.
pub(super) async fn admitted(
    deps: &RegistryDeps,
    record: &ConfigGeneration,
) -> Result<ActiveConfig, RegistryError> {
    Ok(declare_valid(&record.document, deps)
        .await?
        .into_active(record))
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

/// Each entry's `nodes` must name members of the Space: a name that is not one is a typo, and
/// its entry would be in effect on no node.
async fn check_nodes(deps: &RegistryDeps, affinities: &[Affinity]) -> Result<(), RegistryError> {
    if affinities.is_empty() {
        return Ok(());
    }
    let members = deps.store.control_plane().await?.members;
    let is_member = |node: &NodeName| members.iter().any(|member| member.name == *node);
    let causes: Vec<_> = affinities
        .iter()
        .filter_map(|affinity| {
            let unknown: Vec<_> = affinity
                .nodes
                .iter()
                .filter(|node| !is_member(node))
                .collect();
            (!unknown.is_empty()).then(|| {
                Cause::Table(SettingsError::new(
                    &affinity.table,
                    format!(
                        "nodes names {}, unknown to this Space; its nodes are {}",
                        list(unknown.iter().map(|node| node.as_str())),
                        list(members.iter().map(|member| member.name.as_str())),
                    ),
                ))
            })
        })
        .collect();
    if causes.is_empty() {
        Ok(())
    } else {
        Err(RegistryError::Rejected(causes))
    }
}

fn list<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names.collect::<Vec<_>>().join(", ")
}

impl Registry {
    /// The host's repair set, also used when validating profile tool restrictions.
    pub fn lifeline(&self) -> &[String] {
        &self.deps.lifeline
    }
}
