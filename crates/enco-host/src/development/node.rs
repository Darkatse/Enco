//! The node's own intent in the home: `node/config.toml` and `node/AGENTS.md`, and how each
//! stands against what the node registers for itself.
//!
//! Status and registration read the two files through here, so they agree on what differs.
use super::{
    Development, DevelopmentError, EntryError, HomeComparison,
    instructions::{self, Standing},
    intent::ConfigurationInput,
    read_entry,
};
use enco_core::{
    Initiator, Instructions, IntentPath, NodeChange, NodeConfiguration, NodeRegistrationRef,
    NodeUnit,
};
use enco_kernel::{NodeRegistrationRequest, RegisteredNodeIntent, Store};
use serde::Serialize;
use std::collections::BTreeMap;

/// What the home holds of the node's own intent, read once: each unit's content, or why the
/// file cannot be used as it is; none where the home has no such file.
pub(super) struct HomeNode {
    pub configuration: Option<Result<ConfigurationInput, EntryError>>,
    pub instructions: Option<Result<Instructions, EntryError>>,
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
    /// How the file in the home compares with what is registered.
    pub home: HomeComparison,
}

/// How `node/config.toml`, as the home holds it, compares with the registered one.
fn configuration_comparison(
    home: Option<&ConfigurationInput>,
    registered: &RegisteredNodeIntent,
) -> HomeComparison {
    let registered = registered.configuration.as_ref();
    let registered = registered.map(|held| (held.content.source, &held.content.document));
    match home {
        Some(home) => home.comparison(registered),
        None => HomeComparison::between(None, registered.map(|(source, _)| source), None),
    }
}

/// How `node/AGENTS.md`, as the home holds it, stands against the registered text; none when
/// it is in neither.
fn instructions_standing<'a>(
    home: Option<&'a Instructions>,
    registered: &RegisteredNodeIntent,
) -> Option<Standing<'a>> {
    let registered = registered.instructions.as_ref();
    Standing::of(home, registered.map(|held| &held.content))
}

impl HomeNode {
    /// Each unit the home holds or the node registers, with its two layers.
    pub fn compare(&self, registered: &RegisteredNodeIntent) -> BTreeMap<NodeUnit, NodeUnitStatus> {
        let configuration = match &self.configuration {
            Some(Err(error)) => HomeComparison::Unreadable(error.clone()),
            usable => {
                let home = usable.as_ref().and_then(|home| home.as_ref().ok());
                configuration_comparison(home, registered)
            }
        };
        let instructions = match &self.instructions {
            Some(Err(error)) => Some(HomeComparison::Unreadable(error.clone())),
            usable => {
                let home = usable.as_ref().and_then(|home| home.as_ref().ok());
                instructions_standing(home, registered).map(|standing| standing.comparison())
            }
        };
        let last_changed = (
            registered
                .configuration
                .as_ref()
                .map(|held| &held.registration),
            registered
                .instructions
                .as_ref()
                .map(|held| &held.registration),
        );
        [
            (
                NodeUnit::Configuration,
                last_changed.0,
                Some(configuration).filter(|home| *home != HomeComparison::Absent),
            ),
            (NodeUnit::Instructions, last_changed.1, instructions),
        ]
        .into_iter()
        .filter_map(|(unit, registered, home)| {
            let layers = NodeUnitStatus {
                registered: registered.cloned(),
                home: home?,
            };
            Some((unit, layers))
        })
        .collect()
    }

    /// Both units, when each can be used as it is; else every file that cannot.
    pub fn units(self) -> Result<NodeUnits, Vec<EntryError>> {
        match (
            self.configuration.transpose(),
            self.instructions.transpose(),
        ) {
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
    /// Read the node's own intent from the home.
    pub(super) async fn node_home(&self) -> HomeNode {
        let configuration = IntentPath::Node(NodeUnit::Configuration).locate(&self.home);
        let instructions = IntentPath::Node(NodeUnit::Instructions).locate(&self.home);
        HomeNode {
            configuration: read_entry(&configuration, tokio::fs::read)
                .await
                .transpose()
                .map(|bytes| {
                    bytes.and_then(|bytes| ConfigurationInput::parse(&configuration, bytes))
                }),
            instructions: instructions::read(&instructions).await,
        }
    }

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
        let instructions = match instructions_standing(units.instructions.as_ref(), baseline) {
            Some(Standing::Differs(Some(text))) => NodeChange::Content(text.clone()),
            Some(Standing::Differs(None)) => NodeChange::Removed,
            Some(Standing::Registered) | None => NodeChange::Unchanged,
        };
        let comparison = configuration_comparison(units.configuration.as_ref(), baseline);
        let configuration = match (&comparison, units.configuration) {
            (HomeComparison::Changed, Some(home)) => NodeChange::Content(NodeConfiguration {
                source: self.store.put_blob(&home.bytes).await?,
                document: home.document,
            }),
            (HomeComparison::Removed, _) => NodeChange::Removed,
            // A file compares as changed only while the home holds it, and one that was read
            // does not compare as unreadable.
            (
                HomeComparison::Changed
                | HomeComparison::Same
                | HomeComparison::TextOnly
                | HomeComparison::Unbuilt
                | HomeComparison::Absent
                | HomeComparison::Unreadable(_),
                _,
            ) => NodeChange::Unchanged,
        };
        // A change of bytes alone, as when a comment changed, stays unregistered.
        let text_only = (comparison == HomeComparison::TextOnly)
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
