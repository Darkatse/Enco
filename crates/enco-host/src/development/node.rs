//! The node's own intent in the home, `node/config.toml` and `node/README.md`: how each stands
//! against what the node registers, and what registering them changes.
//!
//! Status and registration judge the two files through here, so they agree on what differs.
//! Reading them lives in `home::read`.
use super::{
    Development, EntryError, HomeState, Meaning,
    home::{HomeEntry, HomeFile, configuration_meaning},
    intent::ConfigurationInput,
};
use enco_core::{
    Configuration, FileChange, Initiator, IntentPath, NodeRegistrationRef, NodeUnit, RegisteredText,
};
use enco_kernel::{NodeRegistrationRequest, RegisteredNodeIntent, Store, StoreError};
use serde::Serialize;
use std::collections::BTreeMap;

/// What the home holds of the node's own intent, read once.
pub(super) struct HomeNode {
    pub configuration: HomeEntry<Configuration>,
    pub readme: HomeEntry<RegisteredText>,
}

/// The node's own units as an apply registers from them: each can be used as it is; none
/// where the home has no such file.
pub(super) struct NodeUnits {
    pub configuration: Option<ConfigurationInput>,
    pub readme: Option<RegisteredText>,
}

/// The two layers of one unit of the node's own intent: what is registered is what the node
/// runs with.
#[derive(Serialize)]
pub struct NodeUnitStatus {
    /// The node's own registration that last changed the unit; absent when none is registered.
    pub registered: Option<NodeRegistrationRef>,
    /// The state of the file in the home against what is registered.
    pub home: HomeState,
}

/// The state of `node/config.toml`, which the home holds usable as `home` or lacks, against the
/// one `baseline` holds; none when it is in neither.
fn configuration_state(
    home: Option<&Configuration>,
    baseline: &RegisteredNodeIntent,
) -> Option<HomeState> {
    let registered = baseline.configuration.as_ref().map(|held| &held.content);
    match home {
        Some(home) => Some(HomeState::present(
            home.source,
            registered.map(|registered| registered.source),
            || configuration_meaning(home, registered),
        )),
        None => registered.map(|_| HomeState::Removed),
    }
}

/// The state of `node/README.md`, which the home holds usable as `home` or lacks, against the
/// text `baseline` holds; none when it is in neither.
fn readme_state(
    home: Option<&RegisteredText>,
    baseline: &RegisteredNodeIntent,
) -> Option<HomeState> {
    let registered = baseline.readme.as_ref().map(|held| &held.content);
    match home {
        Some(text) => Some(HomeState::present(text, registered, || Meaning::Different)),
        None => registered.map(|_| HomeState::Removed),
    }
}

/// What an apply registers of a unit the home holds as `home` or lacks, where `state` is the
/// state judged from that.
///
/// It is the unit's content while it is a draft the home holds, and its removal while it is a
/// draft the home lacks; none leaves the unit as registered.
fn change<T>(state: Option<&HomeState>, home: Option<T>) -> Option<FileChange<T>> {
    state?.is_registrable().then(|| FileChange::leaving(home))
}

impl HomeNode {
    /// The state of each unit that the home holds or `baseline` does; a unit in neither has
    /// none.
    pub fn judge(&self, baseline: &RegisteredNodeIntent) -> BTreeMap<NodeUnit, HomeState> {
        let configuration = match HomeFile::usable(self.configuration.as_ref()) {
            Ok(home) => configuration_state(home, baseline),
            Err(error) => Some(HomeState::Unusable(error.clone())),
        };
        let readme = match HomeFile::usable(self.readme.as_ref()) {
            Ok(home) => readme_state(home, baseline),
            Err(error) => Some(HomeState::Unusable(error.clone())),
        };
        [
            (NodeUnit::Configuration, configuration),
            (NodeUnit::Readme, readme),
        ]
        .into_iter()
        .filter_map(|(unit, state)| Some((unit, state?)))
        .collect()
    }

    /// Both units, when each can be used as it is; else every file that cannot.
    pub fn units(self) -> Result<NodeUnits, Vec<EntryError>> {
        let configuration = self
            .configuration
            .map(|read| read.and_then(HomeFile::into_configuration))
            .transpose();
        let readme = self
            .readme
            .map(|read| read.and_then(|file| file.parsed))
            .transpose();
        match (configuration, readme) {
            (Ok(configuration), Ok(readme)) => Ok(NodeUnits {
                configuration,
                readme,
            }),
            (configuration, readme) => Err(configuration
                .err()
                .into_iter()
                .chain(readme.err())
                .collect()),
        }
    }
}

impl Development {
    /// The change to the node's own intent that registering `units` on `baseline` makes; none
    /// when they are as registered.
    ///
    /// It holds the content of each unit that differs, and the removal of each registered unit
    /// the home lacks. Beside it are the units whose bytes alone changed, which stay
    /// unregistered. The exact configuration file is kept in the store, for history and rewind.
    pub(super) async fn node_request(
        &self,
        units: NodeUnits,
        baseline: &RegisteredNodeIntent,
        initiator: Initiator,
    ) -> Result<(Option<NodeRegistrationRequest>, Vec<IntentPath>), StoreError> {
        let readme = readme_state(units.readme.as_ref(), baseline);
        let readme = change(readme.as_ref(), units.readme);
        let home = units.configuration.as_ref();
        let state = configuration_state(home.map(|home| &home.content), baseline);
        let configuration = match change(state.as_ref(), units.configuration) {
            Some(FileChange::Content(home)) => {
                self.store.put_blob(&home.bytes).await?;
                Some(FileChange::Content(home.content))
            }
            Some(FileChange::Removed) => Some(FileChange::Removed),
            None => None,
        };
        // A change of bytes alone, as when a comment changed, stays unregistered.
        let text_only = state
            .is_some_and(|state| state.is_text_only())
            .then_some(IntentPath::Node(NodeUnit::Configuration))
            .into_iter()
            .collect();
        if configuration.is_none() && readme.is_none() {
            return Ok((None, text_only));
        }
        let request = NodeRegistrationRequest {
            initiator,
            base: baseline.registration.clone(),
            configuration,
            readme,
        };
        Ok((Some(request), text_only))
    }
}
