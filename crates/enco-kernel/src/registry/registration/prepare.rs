use super::super::configuration::Declaration;
use super::*;
use std::{borrow::Cow, collections::BTreeSet};

/// A registration checked against one state; `L` is what loading new code produced, nothing
/// until it is prepared.
pub(in crate::registry) struct Plan<L = ()> {
    pub expected: Expected,
    pub initiator: Initiator,
    pub configuration: Option<ConfigurationSource>,
    pub declaration: Declaration,
    pub previous_uses: Vec<Use>,
    pub plugins: BTreeMap<PluginId, Action<L>>,
    /// The standing instructions it changes.
    pub instructions: InstructionsChanges,
}

pub(in crate::registry) struct Content {
    pub bytes: Bytes,
    pub settings: PluginSettings,
    pub origin: Origin,
    /// What the content changes on this node, which decides the part its failure concerns.
    pub proposed: Proposed,
}

/// Where the bytes of new content are.
pub(in crate::registry) enum Bytes {
    /// In hand: borrowed when embedded in the host binary, owned when built or read from the
    /// store.
    Held(Cow<'static, [u8]>),
    /// Registered before under this address, and read once the content is prepared: a node
    /// that has not run them takes them from another member then.
    Registered(ContentHash),
}

/// What a registration does to one plugin.
pub(in crate::registry) enum Action<L> {
    /// Content the host does not have, under `name`, which brings a generation.
    Code {
        name: PluginName,
        content: Content,
        loaded: L,
    },
    /// This host's factory code run as itself under `name`, which brings none.
    Factory {
        name: PluginName,
        artifact: ContentHash,
        loaded: Box<Loaded>,
    },
    /// Removes the plugin and releases its name.
    Remove,
    /// Gives the plugin another name.
    Rename { to: PluginName },
}

impl<L> Action<L> {
    /// The plugin's name after the registration; absent once removed.
    pub fn name(&self) -> Option<&PluginName> {
        match self {
            Self::Code { name, .. } | Self::Factory { name, .. } | Self::Rename { to: name } => {
                Some(name)
            }
            Self::Remove => None,
        }
    }
}

/// A plan whose new code is loaded and checked.
pub(in crate::registry) struct Prepared {
    pub plan: Plan<Box<Loaded>>,
}

/// Check `request` against the registered intent and plan what it registers.
///
/// `current` is the configuration that runs on this node once it has followed through every
/// accepted registration, which a request that brings none leaves running; none before the
/// first registration. `running` are the uses of the configuration that runs now.
pub(in crate::registry) async fn plan(
    deps: &RegistryDeps,
    state: &State,
    current: Option<&ActiveConfig>,
    running: Vec<Use>,
    request: RegistrationRequest,
) -> Result<Plan, RegistryError> {
    if request.base != state.latest() {
        return Err(RegistryError::Conflict("registration baseline".into()));
    }
    if request.configuration.is_none()
        && request.plugins.is_empty()
        && request.instructions.is_empty()
    {
        return Err(RegistryError::EmptyRequest);
    }
    let declaration = match &request.configuration {
        Some(config) => configuration::declare_valid(&config.document, deps).await?,
        None => current
            .map(Declaration::from_active)
            .ok_or_else(|| RegistryError::Bootstrap("configuration document is missing".into()))?,
    };
    // Only a new configuration or new instructions can leave a profile's file without its
    // profile.
    if request.configuration.is_some() || !request.instructions.is_empty() {
        let profiles = registered_profiles(state, request.configuration.as_ref())?;
        instructions::admit(state, &request.instructions, &profiles)?;
    }
    let mut plan = Plan {
        expected: Expected::capture(state),
        initiator: request.initiator,
        configuration: request.configuration,
        declaration,
        previous_uses: running,
        plugins: BTreeMap::new(),
        instructions: request.instructions,
    };
    let identities = state.registered_identities(&deps.factory);
    for (name, change) in request.plugins {
        plan_plugin(deps, state, &identities, current, &mut plan, name, change).await?;
    }
    plan_settings(deps, state, &identities, &mut plan).await?;
    Ok(plan)
}

/// The profiles of the configuration a registration leaves registered: the one it brings, else
/// the latest registered one.
///
/// After an owner's rollback that is not the configuration that runs, and this host need not
/// interpret it, so only its profiles' names are read.
fn registered_profiles(
    state: &State,
    brought: Option<&ConfigurationSource>,
) -> Result<BTreeSet<ProfileName>, RegistryError> {
    let document = match brought {
        Some(configuration) => &configuration.document,
        None => {
            let registered = state.registered_config().ok_or_else(|| {
                RegistryError::Bootstrap("configuration document is missing".into())
            })?;
            &registered.document
        }
    };
    KernelSettings::profile_names(document).map_err(RegistryError::Config)
}

async fn plan_plugin(
    deps: &RegistryDeps,
    state: &State,
    identities: &BTreeMap<PluginName, PluginId>,
    current: Option<&ActiveConfig>,
    plan: &mut Plan,
    name: PluginName,
    change: PluginChange,
) -> Result<(), RegistryError> {
    let factory = deps.factory.iter().find(|factory| factory.name == name);
    let existing = identities.get(&name).copied();
    let id = existing.unwrap_or_else(PluginId::new);
    let settings = plan
        .declaration
        .plugins
        .get(&name)
        .cloned()
        .unwrap_or_default();
    let action = match change {
        PluginChange::Code {
            source,
            sdk,
            artifact,
        } => {
            let bytes = match artifact {
                ArtifactSource::Bytes(bytes) => bytes,
                ArtifactSource::Stored(hash) => deps.store.artifact(&hash).await?,
            };
            Action::Code {
                name,
                content: Content {
                    origin: Origin::Directory {
                        source,
                        sdk,
                        artifact: ContentHash::of(&bytes),
                    },
                    bytes: Bytes::Held(Cow::Owned(bytes)),
                    settings,
                    proposed: Proposed::Code,
                },
                loaded: (),
            }
        }
        PluginChange::Factory => {
            let factory = factory.ok_or_else(|| RegistryError::NotFactory(name.clone()))?;
            match factory_itself(state, factory, &settings) {
                Some(action) => action,
                None => Action::Code {
                    name,
                    content: Content {
                        bytes: Bytes::Held(Cow::Borrowed(factory.artifact)),
                        settings,
                        origin: Origin::Factory,
                        proposed: Proposed::Factory,
                    },
                    loaded: (),
                },
            }
        }
        PluginChange::Remove if factory.is_some() => {
            return Err(RegistryError::FactoryRemoval(name));
        }
        PluginChange::Remove => {
            if existing.is_none() {
                return Err(RegistryError::UnknownPlugin(name));
            }
            Action::Remove
        }
        PluginChange::Rename(to) => {
            check_rename(deps, state, identities, current, &name, &to)?;
            Action::Rename { to }
        }
    };
    plan.plugins.insert(id, action);
    Ok(())
}

pub(in crate::registry) fn check_rename(
    deps: &RegistryDeps,
    state: &State,
    identities: &BTreeMap<PluginName, PluginId>,
    current: Option<&ActiveConfig>,
    name: &PluginName,
    to: &PluginName,
) -> Result<(), RegistryError> {
    let id = *identities
        .get(name)
        .ok_or_else(|| RegistryError::UnknownPlugin(name.clone()))?;
    for reserved in [name, to] {
        if deps.factory.iter().any(|factory| factory.name == *reserved) {
            return Err(rejected(Cause::NameReserved {
                name: reserved.clone(),
            }));
        }
    }
    if let Some(current) = current {
        let mut by: Vec<_> = users(&current.uses, name)
            .into_iter()
            .map(|user| Referrer::User { user })
            .collect();
        if current.plugins.contains_key(name) {
            by.push(Referrer::Settings);
        }
        if !by.is_empty() {
            return Err(rejected(Cause::Referenced {
                name: name.clone(),
                by,
            }));
        }
    }
    if identities.get(to).is_some_and(|other| *other != id)
        || state
            .running_names()
            .get(to)
            .is_some_and(|other| *other != id)
    {
        return Err(rejected(Cause::NameTaken { name: to.clone() }));
    }
    Ok(())
}

async fn plan_settings(
    deps: &RegistryDeps,
    state: &State,
    identities: &BTreeMap<PluginName, PluginId>,
    plan: &mut Plan,
) -> Result<(), RegistryError> {
    if plan.configuration.is_none() {
        return Ok(());
    }
    let previous = state
        .registered_config()
        .map(|config| plugin_settings(&config.document))
        .transpose()
        .map_err(RegistryError::Config)?
        .unwrap_or_default();
    let names: std::collections::BTreeSet<_> = previous
        .keys()
        .chain(plan.declaration.plugins.keys())
        .collect();
    for name in names {
        if previous.get(name) == plan.declaration.plugins.get(name) {
            continue;
        }
        let id = identities
            .get(name)
            .copied()
            .or_else(|| {
                plan.plugins
                    .iter()
                    .find_map(|(id, action)| (action.name() == Some(name)).then_some(*id))
            })
            .ok_or_else(|| {
                rejected(Cause::SettingsWithoutPlugin {
                    plugin: name.clone(),
                })
            })?;
        if plan.plugins.contains_key(&id) {
            continue;
        }
        let selected = plan
            .declaration
            .plugins
            .get(name)
            .cloned()
            .unwrap_or_default();
        // New settings run with the plugin's registered code, whatever this node runs, so the
        // same change registers the same content from every node.
        let action = match state.registered_source(id, None)? {
            Some(RegisteredSource::Directory {
                registration,
                artifact: reused,
                ..
            }) => {
                let origin = Origin::Settings {
                    based_on: registration,
                    artifact: reused,
                };
                Action::Code {
                    name: name.clone(),
                    content: Content {
                        bytes: Bytes::Registered(reused),
                        settings: selected,
                        proposed: state.proposed(id, &origin),
                        origin,
                    },
                    loaded: (),
                }
            }
            // A plugin follows the host when a registration chose so, and when none has given
            // it code: a name without registered code is one a host reserves. It takes the new
            // settings with this host's factory code, and runs it as itself once they are empty.
            Some(RegisteredSource::Factory { .. }) | None => {
                let factory = deps
                    .factory
                    .iter()
                    .find(|factory| factory.id == id)
                    .ok_or_else(|| RegistryError::FactoryNotShipped(name.clone()))?;
                factory_itself(state, factory, &selected).unwrap_or_else(|| Action::Code {
                    name: name.clone(),
                    content: Content {
                        bytes: Bytes::Held(Cow::Borrowed(factory.artifact)),
                        settings: selected,
                        origin: Origin::FactorySettings,
                        proposed: Proposed::Settings,
                    },
                    loaded: (),
                })
            }
        };
        plan.plugins.insert(id, action);
    }
    Ok(())
}

/// This host's factory code run as itself: with empty settings it is host content, which brings
/// no generation; otherwise it is not.
fn factory_itself(
    state: &State,
    factory: &FactoryPlugin,
    settings: &PluginSettings,
) -> Option<Action<()>> {
    (*settings == PluginSettings::default()).then(|| {
        let artifact = state.factory[&factory.id];
        let code = CodeRef {
            plugin: factory.id,
            code: PluginCode::Factory { artifact },
        };
        Action::Factory {
            name: factory.name.clone(),
            artifact,
            loaded: Box::new(state.loaded[&code].clone()),
        }
    })
}

/// Embedded bytes when this host ships them, otherwise the stored file.
pub(in crate::registry) async fn artifact(
    deps: &RegistryDeps,
    hash: &ContentHash,
) -> Result<Cow<'static, [u8]>, RegistryError> {
    match deps
        .factory
        .iter()
        .find(|factory| ContentHash::of(factory.artifact) == *hash)
    {
        Some(factory) => Ok(Cow::Borrowed(factory.artifact)),
        None => Ok(Cow::Owned(deps.store.artifact(hash).await?)),
    }
}

/// The bytes of a registered artifact, taken from another member when this node lacks them.
pub(in crate::registry) async fn obtained(
    deps: &RegistryDeps,
    hash: &ContentHash,
) -> Result<Cow<'static, [u8]>, RegistryError> {
    match artifact(deps, hash).await {
        Err(RegistryError::Store(StoreError::Artifact(_))) => {
            deps.store.fetch_artifacts(&[*hash]).await?;
            artifact(deps, hash).await
        }
        held => held,
    }
}

/// Check every candidate that brings bytes or settings, outside the registry lock; any failure
/// rejects the whole registration with every cause found.
pub(in crate::registry) async fn prepare(
    deps: &RegistryDeps,
    plan: Plan,
) -> Result<Prepared, RegistryError> {
    let Plan {
        expected,
        initiator,
        configuration,
        declaration,
        previous_uses,
        plugins,
        instructions,
    } = plan;
    let mut prepared = BTreeMap::new();
    let mut causes = Vec::new();
    for (id, action) in plugins {
        let result = match action {
            Action::Code {
                name,
                content,
                loaded: (),
            } => {
                let bytes = match &content.bytes {
                    Bytes::Held(bytes) => Cow::Borrowed(&**bytes),
                    Bytes::Registered(hash) => obtained(deps, hash).await?,
                };
                fit(deps.runtime.as_ref(), &bytes, &content.settings)
                    .await
                    .map_err(|unfit| unfit.cause(&name, content.proposed))
                    .map(|loaded| Action::Code {
                        name,
                        content,
                        loaded: Box::new(loaded),
                    })
            }
            // This host's factory code run as itself passed the check when the host started.
            Action::Factory {
                name,
                artifact,
                loaded,
            } => Ok(Action::Factory {
                name,
                artifact,
                loaded,
            }),
            Action::Remove => Ok(Action::Remove),
            Action::Rename { to } => Ok(Action::Rename { to }),
        };
        match result {
            Ok(action) => {
                prepared.insert(id, action);
            }
            Err(cause) => causes.push(cause),
        }
    }
    if !causes.is_empty() {
        return Err(RegistryError::Rejected(causes));
    }
    Ok(Prepared {
        plan: Plan {
            expected,
            initiator,
            configuration,
            declaration,
            previous_uses,
            plugins: prepared,
            instructions,
        },
    })
}
