//! A registration planned from a request: the value the control plane would record, checked as
//! intent.
//!
//! It reads the history and the request alone. What runs on this node may keep a registration
//! from being offered, and never changes what one says.
use super::*;
use crate::registry::{configuration::Declaration, target::Brought};
use std::collections::BTreeSet;

/// A registration planned on one history, to be offered while that is all the control plane
/// accepted.
pub(in crate::registry) struct Plan {
    /// What the control plane records when it accepts.
    pub registration: Arc<Registration>,
    /// The history once it is accepted, which the registration ends.
    pub history: History,
    /// What the source directories it chooses were built into.
    pub brought: Brought,
    /// The profiles it takes out of the registered configuration.
    pub removed_profiles: BTreeSet<ProfileName>,
}

/// Plan the registration `request` makes on `history`, and check the intent it leaves.
pub(in crate::registry) async fn plan(
    deps: &RegistryDeps,
    history: &History,
    request: RegistrationRequest,
) -> Result<Plan, RegistryError> {
    let latest = history.latest();
    if request.base != latest {
        return Err(RegistryError::NotNext);
    }
    let declaration = match &request.configuration {
        Some(configuration) => {
            Some(configuration::declare_offered(&configuration.document, deps).await?)
        }
        None => None,
    };
    let tables = declaration
        .as_ref()
        .map(|declaration| &declaration.plugin_settings);
    let (mut plugins, brought) = plan_plugins(deps, history, tables, request.plugins).await?;
    if let Some(tables) = tables {
        plan_settings(deps, history, tables, &mut plugins);
    }
    let registration = Arc::new(Registration {
        id: RegistrationId::after(latest),
        node: deps.store.node().id,
        initiator: request.initiator,
        plugins,
        configuration: request.configuration,
        instructions: request.instructions,
        created_at: deps.clock.now(),
    });
    if registration.is_empty() {
        return Err(RegistryFault::EmptyRequest.into());
    }
    let removed_profiles = removed_profiles(history, declaration.as_ref())?;
    let history = history.with(registration.clone());
    check_names(deps, &history, &registration, declaration.as_ref())?;
    Ok(Plan {
        registration,
        history,
        brought,
        removed_profiles,
    })
}

/// What `requests` do to the plugins they name, with the component bytes they bring.
///
/// A plugin given code is given its settings with it: its table among `tables`, those of a
/// configuration the registration brings, else the settings it is registered with. A renamed one
/// keeps those, which its table then holds under the new name.
async fn plan_plugins(
    deps: &RegistryDeps,
    history: &History,
    tables: Option<&BTreeMap<PluginName, PluginSettings>>,
    requests: BTreeMap<PluginName, PluginRequest>,
) -> Result<(BTreeMap<PluginId, PluginChange>, Brought), RegistryError> {
    let identities = history.identities(&deps.factory);
    let selected = |name: &PluginName| {
        let id = identities.get(name)?;
        history.selected(*id, history.latest())
    };
    let given = |name: &PluginName, code| {
        let selected = selected(name);
        let settings = match tables {
            Some(tables) => tables.get(name).cloned(),
            None => selected.as_ref().map(|held| held.settings.clone()),
        };
        let settings = settings.unwrap_or_default();
        match selected {
            Some(_) => PluginChange::Code { code, settings },
            None => PluginChange::Created {
                name: name.clone(),
                code,
                settings,
            },
        }
    };
    let mut plugins = BTreeMap::new();
    let mut brought = Brought::new();
    for (name, request) in requests {
        let change = match request {
            PluginRequest::Code {
                tree,
                sdk,
                artifact,
            } => {
                let bytes = match artifact {
                    ArtifactSource::Bytes(bytes) => bytes,
                    ArtifactSource::Stored(hash) => deps.store.artifact(&hash).await?,
                };
                let artifact = ContentHash::of(&bytes);
                brought.insert(artifact, bytes);
                let directory = SourceDirectory {
                    tree,
                    sdk,
                    artifact,
                };
                given(&name, CodeChoice::Directory(directory))
            }
            PluginRequest::Factory if reserved(deps, &name) => given(&name, CodeChoice::Factory),
            PluginRequest::Factory => return Err(RegistryFault::NotFactory(name).into()),
            PluginRequest::Remove if reserved(deps, &name) => {
                return Err(RegistryFault::FactoryRemoval(name).into());
            }
            PluginRequest::Remove if identities.contains_key(&name) => PluginChange::Removed,
            PluginRequest::Remove => return Err(RegistryError::UnknownPlugin(name)),
            PluginRequest::Rename(to) => {
                check_new_name(deps, &identities, &name, &to)?;
                // A plugin renamed to the name it has changes nothing.
                if to == name {
                    continue;
                }
                if let Some(tables) = tables {
                    let kept = selected(&name).map(|held| held.settings);
                    if tables.get(&to).cloned().unwrap_or_default() != kept.unwrap_or_default() {
                        return Err(RegistryFault::RenameWithSettings(to).into());
                    }
                }
                PluginChange::Renamed { name: to }
            }
        };
        let id = identities.get(&name).copied();
        plugins.insert(id.unwrap_or_else(PluginId::new), change);
    }
    Ok((plugins, brought))
}

/// Add to `plugins` the plugins not in it whose table, one of `tables`, differs from the
/// settings they are registered with.
fn plan_settings(
    deps: &RegistryDeps,
    history: &History,
    tables: &BTreeMap<PluginName, PluginSettings>,
    plugins: &mut BTreeMap<PluginId, PluginChange>,
) {
    for (name, id) in history.identities(&deps.factory) {
        if plugins.contains_key(&id) {
            continue;
        }
        let settings = tables.get(&name).cloned().unwrap_or_default();
        let change = match history.selected(id, history.latest()) {
            Some(selection) if selection.settings != settings => {
                PluginChange::Settings { settings }
            }
            // A name this host reserves is registered by choosing to follow the host.
            None if settings != PluginSettings::default() => PluginChange::Created {
                name,
                code: CodeChoice::Factory,
                settings,
            },
            Some(_) | None => continue,
        };
        plugins.insert(id, change);
    }
}

/// Whether this host reserves `name` for its factory code.
fn reserved(deps: &RegistryDeps, name: &PluginName) -> bool {
    deps.factory.iter().any(|factory| factory.name == *name)
}

/// Check that the plugin `name` may be called `to`: neither name is reserved by this host, and
/// no other plugin has `to`.
fn check_new_name(
    deps: &RegistryDeps,
    identities: &BTreeMap<PluginName, PluginId>,
    name: &PluginName,
    to: &PluginName,
) -> Result<(), RegistryError> {
    let id = identities
        .get(name)
        .ok_or_else(|| RegistryError::UnknownPlugin(name.clone()))?;
    if let Some(name) = [name, to].into_iter().find(|name| reserved(deps, name)) {
        return Err(rejected(Cause::NameReserved { name: name.clone() }));
    }
    if identities.get(to).is_some_and(|other| other != id) {
        return Err(rejected(Cause::NameTaken { name: to.clone() }));
    }
    Ok(())
}

/// Check that the intent `history` ends with names only plugins and profiles it holds.
///
/// A plugin is named by its own table and by each endpoint, channel and composer set to it, a
/// profile by its instructions file. So what names one goes in the registration that takes it
/// away.
///
/// `registration` ends the history, and `declaration` is what the configuration it brings
/// declares. Without one, the configuration registered before stays. That one need not run
/// here, and this host may not interpret it, so it is read only for the names the registration
/// may have broken.
fn check_names(
    deps: &RegistryDeps,
    history: &History,
    registration: &Registration,
    declaration: Option<&Declaration>,
) -> Result<(), RegistryError> {
    let plugins = history.identities(&deps.factory);
    let mut causes = Vec::new();
    if let Some(declaration) = declaration {
        let profiles = &declaration.kernel.profiles;
        let configured = |profile: &ProfileName| profiles.contains_key(profile);
        causes.extend(instructions_without_profile(history, configured));
        causes.extend(entries_without_plugin(declaration, &plugins));
    } else {
        if !registration.instructions.is_empty() {
            let profiles = registered_profiles(history)?;
            let configured = |profile: &ProfileName| profiles.contains(profile);
            causes.extend(instructions_without_profile(history, configured));
        }
        if registration.plugins.values().any(gives_up_its_name) {
            // Any table may name the plugin, so this host has to interpret every one.
            let declaration = configuration::declare(&registered_document(history)?, deps)?;
            causes.extend(entries_without_plugin(&declaration, &plugins));
        }
    }
    if causes.is_empty() {
        Ok(())
    } else {
        Err(RegistryError::Rejected(causes))
    }
}

/// The profiles that a registration on `history` takes out of the configuration there, by name.
///
/// `declaration` is what the configuration it brings declares; without one it takes out none.
fn removed_profiles(
    history: &History,
    declaration: Option<&Declaration>,
) -> Result<BTreeSet<ProfileName>, RegistryError> {
    let Some(declaration) = declaration else {
        return Ok(BTreeSet::new());
    };
    let mut profiles = registered_profiles(history)?;
    profiles.retain(|profile| !declaration.kernel.profiles.contains_key(profile));
    Ok(profiles)
}

/// The profiles of the configuration `history` ends with, by name; none before one is registered.
fn registered_profiles(history: &History) -> Result<BTreeSet<ProfileName>, RegistryError> {
    let Some(configuration) = history.configuration(history.latest()) else {
        return Ok(BTreeSet::new());
    };
    KernelSettings::profile_names(&configuration.content.document)
        .map_err(|error| rejected(configuration::refused_table(error)))
}

/// The document of the configuration `history` ends with.
fn registered_document(history: &History) -> Result<serde_json::Value, RegistryError> {
    let configuration = history.configuration(history.latest());
    let missing = || RegistryFault::Inconsistent("configuration document is missing".into());
    Ok(configuration.ok_or_else(missing)?.content.document)
}

/// Whether `change` leaves the name its plugin had to no plugin.
fn gives_up_its_name(change: &PluginChange) -> bool {
    matches!(change, PluginChange::Renamed { .. } | PluginChange::Removed)
}

/// The profile instructions `history` ends with whose profile is not `configured`.
fn instructions_without_profile(
    history: &History,
    configured: impl Fn(&ProfileName) -> bool,
) -> impl Iterator<Item = Cause> {
    let files = history.instructions(history.latest()).into_keys();
    files.filter_map(move |file| match file {
        InstructionsFile::Profile(profile) if !configured(&profile) => {
            Some(Cause::InstructionsWithoutProfile { profile })
        }
        InstructionsFile::Owner | InstructionsFile::Profile(_) => None,
    })
}

/// What `declaration` holds for a plugin that is not among `plugins`: its table of settings, and
/// each entry that names it.
fn entries_without_plugin(
    declaration: &Declaration,
    plugins: &BTreeMap<PluginName, PluginId>,
) -> impl Iterator<Item = Cause> {
    let missing = |plugin: &PluginName| !plugins.contains_key(plugin);
    let tables = declaration
        .plugin_settings
        .keys()
        .filter(move |plugin| missing(plugin))
        .map(|plugin| Cause::SettingsWithoutPlugin {
            plugin: plugin.clone(),
        });
    let entries = declaration
        .named_plugins()
        .filter(move |(_, plugin)| missing(plugin))
        .map(|(entry, plugin)| Cause::UnknownPlugin {
            entry,
            plugin: plugin.clone(),
        });
    tables.chain(entries)
}
