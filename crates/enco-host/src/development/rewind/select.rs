//! Which units a rewind writes: those of the Space's intent the kernel selects, and a unit
//! that only the home or its baseline still holds.
use super::{Development, DevelopmentError, FileUnit};
use crate::development::home::Against;
use enco_core::{ContentHash, IntentPath, PluginName, RegistrationId, RegistrationRef};
use enco_kernel::{RegisteredIntent, RewindSelection, ScopeError};

/// One unit a rewind writes.
pub(super) enum RewindUnit {
    /// A unit that is one file; each registration's files say what it holds of it.
    File(FileUnit),
    /// A plugin directory of the Space.
    Plugin(PluginTarget),
}

impl RewindUnit {
    /// The unit as a rewind's arguments name it.
    pub(super) fn path(&self) -> IntentPath {
        match self {
            Self::File(unit) => unit.clone().into(),
            Self::Plugin(plugin) => IntentPath::Plugin(plugin.name.clone()),
        }
    }
}

pub(super) struct PluginTarget {
    pub(super) name: PluginName,
    /// The source registered by the target registration; absent removes the directory.
    pub(super) source: Option<ContentHash>,
    /// The source registered by the latest registration, which protects unregistered edits.
    pub(super) registered: Option<ContentHash>,
    /// This node's baseline of the directory: a file that is still the baseline's is no edit.
    pub(super) baseline: Option<ContentHash>,
    /// The registration being rewound to.
    pub(super) target: RegistrationId,
    /// The latest registration accepted.
    pub(super) latest: RegistrationId,
}

/// The units `selection` names among the Space's intent, in the order a rewind writes them.
///
/// That is `config.toml`, the plugin directories, then the files of standing instructions.
fn space_units(
    selection: RewindSelection,
    target: &RegisteredIntent,
    against: &Against<'_>,
) -> Result<Vec<RewindUnit>, DevelopmentError> {
    let latest = against.intent();
    let source = |intent: &RegisteredIntent, id| {
        let plugin = intent.plugin_by_id(id);
        plugin.and_then(|(_, plugin)| plugin.source())
    };
    let (target_id, latest_id) = (target.accepted()?.id, latest.accepted()?.id);
    let configuration = selection
        .configuration
        .then_some(RewindUnit::File(FileUnit::Configuration));
    let plugins = selection.plugins.into_iter().map(|(id, name)| {
        let baseline = against.baseline(&IntentPath::Plugin(name.clone()));
        RewindUnit::Plugin(PluginTarget {
            name,
            source: source(target, id),
            registered: source(latest, id),
            baseline,
            target: target_id,
            latest: latest_id,
        })
    });
    let instructions = selection.instructions.into_iter();
    let instructions = instructions.map(|file| RewindUnit::File(FileUnit::Instructions(file)));
    Ok(configuration
        .into_iter()
        .chain(plugins)
        .chain(instructions)
        .collect())
}

/// Why a rewind to `registration` cannot address what it was asked to.
pub(super) fn scope_error(error: ScopeError, registration: RegistrationRef) -> DevelopmentError {
    match error {
        ScopeError::Unknown(path) => DevelopmentError::RewindPath { path },
        ScopeError::Collision(name) => DevelopmentError::RewindCollision {
            path: IntentPath::Plugin(name),
        },
        ScopeError::OtherScope(path) => DevelopmentError::RewindScope { path, registration },
    }
}

impl Development {
    /// The units of the Space's intent a rewind from the latest registration to `target`
    /// writes.
    ///
    /// Those are the units `paths` name, or without paths every unit whose registered content
    /// differs.
    ///
    /// A path names a unit while either registration holds one there, as the kernel says, or
    /// the home or its baseline still does: a rewind then removes what neither registered,
    /// such as a draft of a unit that was removed on another node.
    pub(super) async fn select_space_units(
        &self,
        against: &Against<'_>,
        target: &RegisteredIntent,
        paths: Option<&[IntentPath]>,
        registration: &RegistrationRef,
    ) -> Result<Vec<RewindUnit>, DevelopmentError> {
        let latest = against.intent();
        let scope = latest.rewind_scope(target);
        let unaddressed = |error| scope_error(error, registration.clone());
        let Some(paths) = paths else {
            let selection = scope.changed().map_err(unaddressed)?;
            return space_units(selection, target, against);
        };
        let ids = (target.accepted()?.id, latest.accepted()?.id);
        let mut registered = Vec::new();
        let mut unregistered = Vec::new();
        for path in paths {
            let held = if scope.registers(path) {
                None
            } else {
                self.unregistered_unit(against, ids, path).await?
            };
            match held {
                Some(unit) => unregistered.push(unit),
                // The selection refuses a path that names nothing, or a unit of the other
                // scope.
                None => registered.push(path.clone()),
            }
        }
        let selection = scope.select(&registered).map_err(unaddressed)?;
        let mut units = space_units(selection, target, against)?;
        units.extend(unregistered);
        Ok(units)
    }

    /// The unit `path` names where neither registration holds one, while the home or its
    /// baseline does; `ids` are the target registration and the latest.
    async fn unregistered_unit(
        &self,
        against: &Against<'_>,
        (target, latest): (RegistrationId, RegistrationId),
        path: &IntentPath,
    ) -> Result<Option<RewindUnit>, DevelopmentError> {
        let baseline = against.baseline(path);
        let unit = match path {
            IntentPath::Plugin(name) => {
                if baseline.is_none() && !self.read_plugin_directory(name).await?.exists() {
                    return Ok(None);
                }
                RewindUnit::Plugin(PluginTarget {
                    name: name.clone(),
                    source: None,
                    registered: None,
                    baseline,
                    target,
                    latest,
                })
            }
            IntentPath::Instructions(file) => {
                if baseline.is_none() && self.read_home_file(path).await?.is_none() {
                    return Ok(None);
                }
                RewindUnit::File(FileUnit::Instructions(file.clone()))
            }
            // `config.toml` is always registered, and a node's own unit is of another scope.
            IntentPath::Configuration | IntentPath::Node(_) => return Ok(None),
        };
        Ok(Some(unit))
    }
}
