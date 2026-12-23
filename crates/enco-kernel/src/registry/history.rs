//! The Space's registrations in order, and what they leave registered at each point.
use super::*;

/// The registrations of the Space's intent, in order.
///
/// The registry's own holds those the control plane accepted, as far as the registry has read
/// them. A registration this node offers is checked on that history with the registration added.
///
/// A point of the history is the last registration it counts; no registration is the point
/// before the first, where nothing is registered.
#[derive(Clone, Default)]
pub(super) struct History(BTreeMap<RegistrationId, Arc<Registration>>);

impl From<Vec<Registration>> for History {
    fn from(registrations: Vec<Registration>) -> Self {
        let mut history = Self::default();
        for registration in registrations {
            history.add(Arc::new(registration));
        }
        history
    }
}

impl History {
    /// Hold `registration` too. An accepted registration never changes, so one held already
    /// stays.
    pub fn add(&mut self, registration: Arc<Registration>) {
        self.0.entry(registration.id).or_insert(registration);
    }

    /// This history with `registration` as well.
    pub fn with(&self, registration: Arc<Registration>) -> Self {
        let mut history = self.clone();
        history.add(registration);
        history
    }

    /// The last point; none before the first registration.
    pub fn latest(&self) -> Option<RegistrationId> {
        self.0.keys().next_back().copied()
    }

    /// The point before `registration`.
    pub fn before(&self, registration: RegistrationId) -> Option<RegistrationId> {
        self.0.range(..registration).next_back().map(|(id, _)| *id)
    }

    /// The registration numbered `id`.
    pub fn get(&self, id: RegistrationId) -> Option<&Registration> {
        self.0.get(&id).map(Arc::as_ref)
    }

    /// What the registration `by` did to `plugin`.
    pub fn change(&self, by: RegistrationId, plugin: PluginId) -> Option<&PluginChange> {
        self.get(by)?.plugins.get(&plugin)
    }

    /// The registrations through `at`, in order.
    pub fn through(
        &self,
        at: Option<RegistrationId>,
    ) -> impl DoubleEndedIterator<Item = &Registration> {
        at.into_iter()
            .flat_map(|at| self.0.range(..=at))
            .map(|(_, registration)| registration.as_ref())
    }

    /// What the registrations through `at` did to `plugin`, the latest first.
    fn changes(
        &self,
        plugin: PluginId,
        at: Option<RegistrationId>,
    ) -> impl Iterator<Item = (RegistrationId, &PluginChange)> {
        self.through(at).rev().filter_map(move |registration| {
            Some((registration.id, registration.plugins.get(&plugin)?))
        })
    }

    /// The registration that last wrote the name of `plugin` at `at`, by naming or removing it.
    pub fn named_by(&self, plugin: PluginId, at: Option<RegistrationId>) -> Option<RegistrationId> {
        self.changes(plugin, at)
            .find_map(|(by, change)| change.name().map(|_| by))
    }

    /// The name the registration `by` gave `plugin`; none when it gave none or removed the
    /// plugin.
    fn name_from(&self, by: RegistrationId, plugin: PluginId) -> Option<&PluginName> {
        self.change(by, plugin)?.name()?
    }

    /// The name `plugin` has on the node that holds this reference to it; none without one.
    ///
    /// It is the registered name, unless the node's owner rolled back a change of it.
    pub fn name_here(&self, plugin: &PluginRecord) -> Option<&PluginName> {
        self.name_from(plugin.named_by?, plugin.id)
    }

    /// The registered name of `plugin` at `at`; none while it is not registered.
    pub fn name(&self, plugin: PluginId, at: Option<RegistrationId>) -> Option<&PluginName> {
        self.name_from(self.named_by(plugin, at)?, plugin)
    }

    /// The registered plugins at `at`, by name.
    pub fn names(&self, at: Option<RegistrationId>) -> BTreeMap<PluginName, PluginId> {
        let mut names = BTreeMap::new();
        for (plugin, change) in self
            .through(at)
            .flat_map(|registration| &registration.plugins)
        {
            let Some(name) = change.name() else {
                continue;
            };
            names.retain(|_, named| named != plugin);
            if let Some(name) = name {
                names.insert(name.clone(), *plugin);
            }
        }
        names
    }

    /// The latest registered plugins by name, with those `factories` reserve: the plugins a
    /// change of the intent may name.
    pub fn identities(&self, factories: &[FactoryPlugin]) -> BTreeMap<PluginName, PluginId> {
        let mut identities = self.names(self.latest());
        for factory in factories {
            identities.entry(factory.name.clone()).or_insert(factory.id);
        }
        identities
    }

    /// What `plugin` is registered to run at `at`; none while it is not registered.
    pub fn selected(&self, plugin: PluginId, at: Option<RegistrationId>) -> Option<Selection> {
        let named_by = self.named_by(plugin, at)?;
        // A removal writes the name too, and leaves none.
        self.name_from(named_by, plugin)?;
        let (registration, settings) = self
            .changes(plugin, at)
            .find_map(|(by, change)| Some((by, change.settings()?)))?;
        let source = self
            .changes(plugin, at)
            .find_map(|(by, change)| Some(CodeSource::chosen(by, change.code()?)))?;
        Some(Selection {
            named_by,
            registration,
            settings: settings.clone(),
            source,
        })
    }

    /// What the generation `id` runs: the settings its registration gave the plugin, and the
    /// code chosen as of that registration.
    pub fn generation(&self, id: GenerationId) -> Result<Selection, RegistryError> {
        self.selected(id.plugin, Some(id.registration))
            .filter(|selection| selection.registration == id.registration)
            .ok_or(RegistryError::UnknownGeneration(id))
    }

    /// Where the code `code` runs came from.
    pub fn source(&self, code: CodeRef) -> Result<CodeSource, RegistryError> {
        match code.generation() {
            Some(generation) => Ok(self.generation(generation.id)?.source),
            None => Ok(CodeSource::Factory),
        }
    }

    /// The component bytes `code` runs: the factory code it names, or those its source directory
    /// was built into.
    pub fn artifact(&self, code: CodeRef) -> Result<ContentHash, RegistryError> {
        if let Some(factory) = code.code.factory() {
            return Ok(factory);
        }
        match self.source(code)? {
            CodeSource::Directory { directory, .. } => Ok(directory.artifact),
            CodeSource::Factory => Err(RegistryError::Intent(format!("{code:?} names no bytes"))),
        }
    }

    /// The component bytes and settings `code` runs; factory code run as itself has empty
    /// settings.
    pub fn content(&self, code: CodeRef) -> Result<(ContentHash, PluginSettings), RegistryError> {
        let settings = match code.generation() {
            Some(generation) => self.generation(generation.id)?.settings,
            None => PluginSettings::default(),
        };
        Ok((self.artifact(code)?, settings))
    }

    /// The configuration registered at `at`.
    pub fn configuration(
        &self,
        at: Option<RegistrationId>,
    ) -> Option<RegisteredUnit<Configuration>> {
        self.through(at).rev().find_map(|registration| {
            Some(RegisteredUnit {
                registration: registration.id,
                content: registration.configuration.clone()?,
            })
        })
    }

    /// The standing instructions registered at `at`, by file.
    pub fn instructions(
        &self,
        at: Option<RegistrationId>,
    ) -> BTreeMap<InstructionsFile, RegisteredUnit<Instructions>> {
        let mut registered = BTreeMap::new();
        for registration in self.through(at) {
            for (file, text) in &registration.instructions {
                match text {
                    Some(text) => registered.insert(
                        file.clone(),
                        RegisteredUnit {
                            registration: registration.id,
                            content: text.clone(),
                        },
                    ),
                    None => registered.remove(file),
                };
            }
        }
        registered
    }
}
