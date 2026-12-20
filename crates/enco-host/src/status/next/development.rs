//! What to do after a development failure or a history comparison.
use super::{CallStep, FixTarget, OwnerAction, Repair, Step, Steps, control_plane_action, repair};
use crate::development::{
    BuildFailure, Comparison, ComparisonMode, ContentFailure, DevelopmentError, Failed,
    HistoryPoint, HistoryQuery, Operation, RewindArguments, RewindConflict, ToolchainProblem,
    tree::WriteConflict,
};
use enco_core::{IntentPath, NodeName, PluginName, RegistrationId};
use enco_kernel::{NotTaken, RegistryError, StoreError};

impl Operation {
    fn retry(&self) -> Option<Step> {
        match self {
            Self::Apply => Some(CallStep::Register.into()),
            Self::Startup => Some(Step::AskOwner(OwnerAction::Restart)),
            Self::Rename { name, to } => Some(
                CallStep::Rename {
                    name: name.clone(),
                    to: to.clone(),
                }
                .into(),
            ),
            Self::Rewind(arguments) => Some(CallStep::Rewind(arguments.clone()).into()),
            Self::Scaffold | Self::History | Self::Status => None,
        }
    }
}

impl Failed {
    /// What to do about the failure: repair what it left behind, then repeat the operation.
    pub fn next(&self) -> Steps {
        let repeat = |repair: Repair| match self.operation.retry() {
            Some(retry) => repair.followed_by(retry),
            None => repair.steps,
        };
        match (&self.operation, &*self.error) {
            // The rename is not registered and its directory moved: the directory goes back
            // before what repairs the failure itself. An undecided rename may yet be
            // registered, and its directory stays.
            (Operation::Rename { name, to }, DevelopmentError::Moved(source))
                if !source.undecided() =>
            {
                let back = Repair::then_retry(vec![Step::Fix(FixTarget::MoveDirectory {
                    from: IntentPath::Plugin(to.clone()),
                    to: IntentPath::Plugin(name.clone()),
                })]);
                Steps::sequence(repeat(Repair::all([back, source.repair()])))
            }
            (
                Operation::Rewind(arguments),
                DevelopmentError::RewindRefused {
                    conflicts,
                    selected,
                },
            ) => rewind_refused(arguments, conflicts, selected),
            (Operation::Rewind(arguments), DevelopmentError::RewindCollision { path }) => {
                Steps::sequence(vec![
                    CallStep::Compare(HistoryQuery::Compare {
                        from: Some(HistoryPoint::Home),
                        to: HistoryPoint::Registration(arguments.registration.clone()),
                    })
                    .into(),
                    Step::Fix(FixTarget::SeparateNames { path: path.clone() }),
                    CallStep::Rewind(arguments.clone()).into(),
                ])
            }
            (
                _,
                DevelopmentError::AmbiguousRename {
                    missing,
                    added,
                    latest,
                },
            ) => ambiguous_rename(missing, added, *latest),
            (_, DevelopmentError::Conflicted { conflicts, latest }) => Steps::sequence(vec![
                CallStep::Review.into(),
                CallStep::Discard {
                    registration: (*latest).into(),
                    paths: conflicts
                        .iter()
                        .map(|conflict| conflict.path.clone())
                        .collect(),
                }
                .into(),
            ]),
            (_, error) => Steps::sequence(repeat(error.repair())),
        }
    }
}

impl DevelopmentError {
    /// The steps that repair this failure, without repeating the operation.
    pub(in crate::status) fn repair(&self) -> Repair {
        let host = || Repair::only(vec![Step::AskOwner(OwnerAction::HostFault)]);
        match self {
            Self::Entry(error) => Repair::then_retry(vec![Step::Fix(FixTarget::Entry {
                path: error.path.clone(),
            })]),
            Self::Build {
                failure: BuildFailure::SourceChanged,
                ..
            } => Repair::retry(),
            // What the build's environment leads to is registered configuration, of the Space
            // or of the node; installing a toolchain is a download the owner decides on.
            Self::Build {
                failure:
                    BuildFailure::Toolchain {
                        problem:
                            ToolchainProblem::NotFound { .. } | ToolchainProblem::Release { .. },
                        ..
                    },
                ..
            } => Repair::then_retry(vec![Step::Fix(FixTarget::Environment)]),
            Self::Build {
                name,
                failure:
                    BuildFailure::Toolchain {
                        problem: ToolchainProblem::Missing | ToolchainProblem::Target,
                        ..
                    },
            } => Repair::only(vec![Step::AskOwner(OwnerAction::Toolchain {
                name: name.clone(),
            })]),
            Self::Build { name, .. } => {
                Repair::then_retry(vec![Step::Fix(FixTarget::Source { name: name.clone() })])
            }
            Self::Registry(error) => registry_repair(error),
            Self::Preparation(errors) => Repair::all(errors.iter().map(DevelopmentError::repair)),
            Self::Moved(source)
            | Self::Partial { source, .. }
            | Self::NodeStands { source, .. } => source.repair(),
            Self::NameTaken { name } | Self::DirectoryExists { name } => {
                Repair::only(vec![Step::Fix(FixTarget::Name { name: name.clone() })])
            }
            Self::RewindPath { .. } => Repair::only(vec![CallStep::Recheck.into()]),
            // The history names each registration as its scope writes it.
            Self::RewindScope { .. } | Self::ComparedScopes { .. } => {
                Repair::only(vec![CallStep::List(None).into()])
            }
            Self::NoSource { .. } | Self::Cancelled => Repair::only(Vec::new()),
            Self::Store(error) => store_repair(error),
            Self::RewindContent { unavailable, .. } => content_repair(&unavailable.cause),
            Self::Corrupt(_) | Self::Host(_) | Self::WriteConflicts { .. } => host(),
            Self::RewindRefused { .. }
            | Self::RewindCollision { .. }
            | Self::AmbiguousRename { .. }
            | Self::Conflicted { .. } => Repair::only(Vec::new()),
        }
    }
}

/// What repairs a failure of the store.
///
/// A control plane that takes no command from this node is brought back by the step its
/// reason names, on this node or on the one that leads, and then the operation can be repeated.
/// A command that may have been taken is not repeated: repeating it could take effect twice, so
/// what is registered is read afterwards instead. A stopped voter shows in the status with its
/// own step. Everything else is a fault the owner looks into; every failure is listed, so a new
/// one is given its repair here.
fn store_repair(error: &StoreError) -> Repair {
    match error {
        StoreError::ControlPlaneUnavailable(unavailable) => {
            Repair::then_retry(vec![Step::AskOwner(control_plane_action(unavailable))])
        }
        StoreError::LeaderTookNothing {
            leader,
            cause: NotTaken::Stopped { .. },
        } => Repair::then_retry(vec![Step::AskOwner(OwnerAction::RestartNode {
            node: leader.clone(),
        })]),
        StoreError::Undecided { .. } => Repair::only(vec![CallStep::Recheck.into()]),
        StoreError::ArtifactUnobtained { unreached, .. }
        | StoreError::BlobUnobtained { unreached, .. } => unobtained(unreached),
        StoreError::LeaderTookNothing {
            cause: NotTaken::Failed { .. } | NotTaken::Lacking,
            ..
        }
        | StoreError::EmptyCommit
        | StoreError::Fenced { .. }
        | StoreError::OutOfOrder { .. }
        | StoreError::Inbox(_)
        | StoreError::UnknownSession(_)
        | StoreError::UnknownSchedule { .. }
        | StoreError::Blob(_)
        | StoreError::Evidence(_)
        | StoreError::Plan { .. }
        | StoreError::Artifact(_)
        | StoreError::UnknownGeneration(_)
        | StoreError::SchemaVersion { .. }
        | StoreError::InUse
        | StoreError::SpaceVersion { .. }
        | StoreError::NotFounded
        | StoreError::JoinUnfinished
        | StoreError::CreatedToFound
        | StoreError::CreatedToJoin
        | StoreError::Backend(_) => Repair::only(vec![Step::AskOwner(OwnerAction::HostFault)]),
    }
}

/// What repairs registered content that could not be read.
pub(in crate::status) fn content_repair(cause: &ContentFailure) -> Repair {
    match cause {
        ContentFailure::Missing { unreached, .. } => unobtained(unreached),
        ContentFailure::Corrupt { .. } | ContentFailure::Unreadable(_) => {
            Repair::only(vec![Step::AskOwner(OwnerAction::HostFault)])
        }
    }
}

/// What repairs content this node lacks and that no other node gave, `unreached` being the
/// nodes that gave no answer.
///
/// A node that gave no answer may hold it, so the link to each is restored and the operation
/// repeated. Once every node answered, none holds it: a fault the owner looks into.
fn unobtained(unreached: &[NodeName]) -> Repair {
    if unreached.is_empty() {
        return Repair::only(vec![Step::AskOwner(OwnerAction::HostFault)]);
    }
    let reconnect = |node: &NodeName| Step::AskOwner(OwnerAction::Reconnect { node: node.clone() });
    Repair::then_retry(unreached.iter().map(reconnect).collect())
}

/// What repairs a failure of the registry, wherever it is reported: with the operation that
/// met it, or in the status of a node it left behind.
pub(in crate::status) fn registry_repair(error: &RegistryError) -> Repair {
    match error {
        RegistryError::Rejected(causes) => {
            Repair::all(causes.iter().map(|cause| repair(&cause.part())))
        }
        RegistryError::Conflict(_) => Repair::then_retry(vec![CallStep::Recheck.into()]),
        RegistryError::Config(error) => Repair::then_retry(vec![Step::Fix(FixTarget::Table {
            name: error.table.clone(),
        })]),
        RegistryError::NodeConfig(error) => {
            Repair::then_retry(vec![Step::Fix(FixTarget::NodeTable {
                name: error.table.clone(),
            })])
        }
        RegistryError::UnknownRegistration { .. }
        | RegistryError::UnknownNodeRegistration { .. }
        | RegistryError::OtherNode { .. } => Repair::only(vec![CallStep::List(None).into()]),
        RegistryError::UnknownPlugin(_) => Repair::only(vec![CallStep::Recheck.into()]),
        RegistryError::NoRollbackTarget | RegistryError::Stopped => Repair::only(Vec::new()),
        RegistryError::Store(error) => store_repair(error),
        RegistryError::FactoryNotShipped(name) => {
            Repair::only(vec![Step::AskOwner(OwnerAction::ShipFactoryCode {
                name: name.clone(),
            })])
        }
        RegistryError::NoRegistrations
        | RegistryError::Intent(_)
        | RegistryError::FactoryIdentity(_)
        | RegistryError::EmptyRequest
        | RegistryError::NotFactory(_)
        | RegistryError::FactoryRemoval(_)
        | RegistryError::UnknownGeneration(_)
        | RegistryError::Bootstrap(_)
        | RegistryError::TableOwner(_) => {
            Repair::only(vec![Step::AskOwner(OwnerAction::HostFault)])
        }
    }
}

/// The next steps after a rewind is refused for conflicts in the paths it selected.
///
/// Unregistered changes are kept unless the Agent overwrites them; registering them first makes
/// the same rewind succeed, because their paths then changed after the target. Overwriting writes
/// every path the refused rewind selected, not only the blocked ones.
fn rewind_refused(
    arguments: &RewindArguments,
    conflicts: &[RewindConflict],
    selected: &[IntentPath],
) -> Steps {
    let blocked = |conflict: &WriteConflict| match conflict {
        WriteConflict::Unregistered { .. } => false,
        WriteConflict::Occupied { .. }
        | WriteConflict::Ignored { .. }
        | WriteConflict::IgnoreRulesChanged { .. } => true,
    };
    let entries = conflicts.iter().flat_map(|refused| &refused.conflicts);
    let clear = entries
        .clone()
        .any(blocked)
        .then_some(Step::Fix(FixTarget::IgnoredEntries));
    let unregistered = entries.clone().any(|conflict| !blocked(conflict));
    let rewind = CallStep::Rewind(arguments.clone()).into();
    if !unregistered {
        return Steps::sequence(clear.into_iter().chain([rewind]).collect());
    }
    Steps {
        first: clear
            .clone()
            .into_iter()
            .chain([CallStep::Register.into(), rewind])
            .collect(),
        alternative: Some(
            clear
                .into_iter()
                .chain([CallStep::Overwrite {
                    registration: arguments.registration.clone(),
                    paths: selected.to_vec(),
                }
                .into()])
                .collect(),
        ),
    }
}

/// A moved directory is a rename. Otherwise the new plugin registers while the old directory is
/// back, and the old plugin is removed in a registration of its own.
fn ambiguous_rename(names: &[PluginName], added: &[PluginName], latest: RegistrationId) -> Steps {
    let missing: Vec<_> = names.iter().cloned().map(IntentPath::Plugin).collect();
    let mut restore = vec![
        CallStep::Restore {
            registration: latest.into(),
            paths: missing.clone(),
        }
        .into(),
        CallStep::Register.into(),
    ];
    restore.extend(
        missing
            .into_iter()
            .map(|path| Step::Fix(FixTarget::RemoveDirectory { path })),
    );
    restore.push(CallStep::RegisterRemoval.into());
    match (names, added) {
        ([name], [to]) => Steps {
            first: vec![
                Step::Fix(FixTarget::MoveDirectory {
                    from: IntentPath::Plugin(to.clone()),
                    to: IntentPath::Plugin(name.clone()),
                }),
                CallStep::Rename {
                    name: name.clone(),
                    to: to.clone(),
                }
                .into(),
            ],
            alternative: Some(restore),
        },
        _ => Steps::sequence(restore),
    }
}

impl Comparison {
    /// What to do about the differences, if anything.
    ///
    /// The home's unregistered changes call for a step only where an apply would register one
    /// of them: changes of text alone need nothing, and an entry that cannot be used is
    /// repaired as the status says. Actions include only paths addressable by the rewind tool.
    pub fn next(&self) -> Option<Steps> {
        // Each scope is rewound by a call of its own, to a registration of that scope.
        let steps = |step: fn(enco_core::RegistrationRef, Vec<IntentPath>) -> CallStep| {
            let calls: Vec<Step> = self
                .rewinds
                .iter()
                .cloned()
                .map(|(registration, paths)| step(registration, paths).into())
                .collect();
            (!calls.is_empty()).then_some(calls)
        };
        match self.mode {
            ComparisonMode::HomeChanges if self.can_register => Some(Steps {
                first: vec![CallStep::Register.into()],
                alternative: steps(|registration, paths| CallStep::Discard {
                    registration,
                    paths,
                }),
            }),
            ComparisonMode::HomeChanges => None,
            ComparisonMode::RewindPreview | ComparisonMode::Registrations => {
                steps(|registration, paths| {
                    CallStep::Rewind(RewindArguments {
                        registration,
                        paths: Some(paths),
                        overwrite: false,
                    })
                })
                .map(Steps::sequence)
            }
        }
    }
}
