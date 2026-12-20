//! The node's own intent in the home, `node/config.toml` and `node/AGENTS.md`: how each stands
//! against what the node registers, and what registering them changes.
//!
//! Status and registration judge the two files through here, so they agree on what differs.
//! Reading them lives in `home::read`.
use super::{
    Development, DevelopmentError, EntryError, HomeState, Meaning,
    home::{Configuration, HomeEntry, HomeFile, configuration_meaning},
    intent::ConfigurationInput,
};
use enco_core::{
    Initiator, Instructions, IntentPath, NodeChange, NodeConfiguration, NodeRegistrationRef,
    NodeUnit,
};
use enco_kernel::{NodeRegistrationRequest, RegisteredNodeIntent, Store};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// What the home holds of the node's own intent, read once.
pub(super) struct HomeNode {
    pub configuration: HomeEntry<Value>,
    pub instructions: HomeEntry<Instructions>,
}

/// The node's own units as an apply registers from them: each can be used as it is; none
/// where the home has no such file.
pub(super) struct NodeUnits {
    pub configuration: Option<ConfigurationInput>,
    pub instructions: Option<Instructions>,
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
    home: Option<Configuration<'_>>,
    baseline: &RegisteredNodeIntent,
) -> Option<HomeState> {
    let registered = baseline.configuration.as_ref();
    let registered = registered.map(|held| (held.content.source, &held.content.document));
    match home {
        Some((source, document)) => Some(HomeState::present(
            source,
            registered.map(|(source, _)| source),
            || configuration_meaning(document, registered),
        )),
        None => registered.map(|_| HomeState::Removed),
    }
}

/// The state of `node/AGENTS.md`, which the home holds usable as `home` or lacks, against the
/// text `baseline` holds; none when it is in neither.
fn instructions_state(
    home: Option<&Instructions>,
    baseline: &RegisteredNodeIntent,
) -> Option<HomeState> {
    let registered = baseline.instructions.as_ref().map(|held| &held.content);
    match home {
        Some(text) => Some(HomeState::present(text, registered, || Meaning::Different)),
        None => registered.map(|_| HomeState::Removed),
    }
}

/// What an apply registers of a unit the home holds as `home` or lacks, where `state` is the
/// state judged from that.
///
/// It is the unit's content while it is a draft the home holds, and its removal while it is a
/// draft the home lacks.
fn change<T>(state: Option<&HomeState>, home: Option<T>) -> NodeChange<T> {
    match (state.is_some_and(HomeState::is_registrable), home) {
        (false, _) => NodeChange::Unchanged,
        (true, Some(content)) => NodeChange::Content(content),
        (true, None) => NodeChange::Removed,
    }
}

impl HomeNode {
    /// The state of each unit that the home holds or `baseline` does; a unit in neither has
    /// none.
    pub fn judge(&self, baseline: &RegisteredNodeIntent) -> BTreeMap<NodeUnit, HomeState> {
        let configuration = match HomeFile::usable(self.configuration.as_ref()) {
            Ok(home) => {
                let home = home.map(|(file, document)| (file.hash(), document));
                configuration_state(home, baseline)
            }
            Err(error) => Some(HomeState::Unusable(error.clone())),
        };
        let instructions = match HomeFile::usable(self.instructions.as_ref()) {
            Ok(home) => instructions_state(home.map(|(_, text)| text), baseline),
            Err(error) => Some(HomeState::Unusable(error.clone())),
        };
        [
            (NodeUnit::Configuration, configuration),
            (NodeUnit::Instructions, instructions),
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
        let instructions = self
            .instructions
            .map(|read| read.and_then(|file| file.parsed))
            .transpose();
        match (configuration, instructions) {
            (Ok(configuration), Ok(instructions)) => Ok(NodeUnits {
                configuration,
                instructions,
            }),
            (configuration, instructions) => Err(configuration
                .err()
                .into_iter()
                .chain(instructions.err())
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
    ) -> Result<(Option<NodeRegistrationRequest>, Vec<IntentPath>), DevelopmentError> {
        let instructions = instructions_state(units.instructions.as_ref(), baseline);
        let instructions = change(instructions.as_ref(), units.instructions);
        let home = units.configuration.as_ref();
        let state = configuration_state(home.map(ConfigurationInput::judged), baseline);
        let configuration = match change(state.as_ref(), units.configuration) {
            NodeChange::Content(home) => NodeChange::Content(NodeConfiguration {
                source: self.store.put_blob(&home.bytes).await?,
                document: home.document,
            }),
            NodeChange::Removed => NodeChange::Removed,
            NodeChange::Unchanged => NodeChange::Unchanged,
        };
        // A change of bytes alone, as when a comment changed, stays unregistered.
        let text_only = state
            .is_some_and(|state| state.is_text_only())
            .then_some(IntentPath::Node(NodeUnit::Configuration))
            .into_iter()
            .collect();
        if configuration.is_unchanged() && instructions.is_unchanged() {
            return Ok((None, text_only));
        }
        let request = NodeRegistrationRequest {
            initiator,
            base: baseline.registration.clone(),
            configuration,
            instructions,
        };
        Ok((Some(request), text_only))
    }
}
