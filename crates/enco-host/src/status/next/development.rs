//! What to do after a development failure or a history comparison.
use super::{CallStep, FixTarget, OwnerAction, Repair, Step, Steps, control_plane_action, repair};
use crate::development::{
    ApplyFailure, BuildFailure, CommonError, Comparison, ComparisonMode, ContentFailure,
    EntryError, Failed, HistoryFailure, HistoryPoint, HistoryQuery, RenameFailure, RewindArguments,
    RewindConflict, RewindFailure, ScaffoldFailure, ToolchainProblem, tree::WriteConflict,
};
use enco_core::{IntentPath, NodeName, PluginName, RegistrationId};
use enco_kernel::{ControlError, NotTaken, RegistryError};

impl Failed {
    /// What to do about the failure: repair what it left behind, then repeat the operation.
    pub fn next(&self) -> Steps {
        match self {
            Self::Apply { cause, .. } => after_apply(cause, CallStep::Register.into()),
            // The node that founds a Space leads it, so what failed is its own replica, which a
            // restart starts again on whatever it took.
            Self::FirstStart(ApplyFailure::Common(CommonError::Registry(
                RegistryError::Control(_),
            ))) => Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]),
            Self::FirstStart(cause) => after_apply(cause, Step::AskOwner(OwnerAction::Restart)),
            Self::Start(error) => {
                let repair = common_repair(error).of_registered();
                Steps::sequence(repair.followed_by(Step::AskOwner(OwnerAction::Restart)))
            }
            Self::Rename {
                name,
                to,
                moved,
                cause,
            } => {
                // One whose decision is not known may be registered, and its directory stays.
                let back = (*moved && !self.decision_unknown()).then(|| move_back(name, to));
                // A rename registers the new name alone, on what is registered.
                let repair = rename_repair(cause).then_registered();
                let repair = Repair::all(back.into_iter().chain([repair]));
                let (name, to) = (name.clone(), to.clone());
                Steps::sequence(repair.followed_by(CallStep::Rename { name, to }.into()))
            }
            Self::Rewind {
                arguments, cause, ..
            } => after_rewind(arguments, cause),
            Self::Scaffold { cause, .. } => Steps::sequence(match cause {
                ScaffoldFailure::NameTaken(name) | ScaffoldFailure::DirectoryExists(name) => {
                    vec![Step::Fix(FixTarget::Name { name: name.clone() })]
                }
                ScaffoldFailure::Common(error) => common_repair(error).steps,
            }),
            Self::History(cause) => Steps::sequence(match cause {
                // The history names each registration as its scope writes it.
                HistoryFailure::DifferentScopes { .. } => vec![CallStep::List(None).into()],
                HistoryFailure::Common(error) => common_repair(error).steps,
            }),
            Self::Status(error) => Steps::sequence(common_repair(error).steps),
        }
    }
}

/// The steps after the home was not registered; `again` repeats the operation that registers it.
fn after_apply(cause: &ApplyFailure, again: Step) -> Steps {
    let repair = match cause {
        ApplyFailure::Unusable(entries) => Repair::all(entries.iter().map(entry_repair)),
        ApplyFailure::BuildsFailed(failures) => Repair::all(
            failures
                .iter()
                .map(|(name, failure)| build_repair(name, failure)),
        ),
        ApplyFailure::AmbiguousRename {
            missing,
            added,
            latest,
        } => return ambiguous_rename(missing, added, *latest),
        ApplyFailure::Conflicted { conflicts, latest } => {
            let paths = conflicts.iter().map(|conflict| conflict.path.clone());
            return Steps::sequence(vec![
                CallStep::Review.into(),
                CallStep::Discard {
                    registration: (*latest).into(),
                    paths: paths.collect(),
                }
                .into(),
            ]);
        }
        ApplyFailure::Common(error) => common_repair(error),
    };
    Steps::sequence(repair.followed_by(again))
}

/// The steps after the rewind `arguments` ask for failed.
fn after_rewind(arguments: &RewindArguments, cause: &RewindFailure) -> Steps {
    let again = CallStep::Rewind(arguments.clone()).into();
    Steps::sequence(match cause {
        RewindFailure::OtherScope { .. } => vec![CallStep::List(None).into()],
        RewindFailure::UnknownPath(_) => vec![CallStep::Recheck.into()],
        RewindFailure::NameTaken(path) => vec![
            CallStep::Compare(HistoryQuery::Compare {
                from: Some(HistoryPoint::Home),
                to: HistoryPoint::Registration(arguments.registration.clone()),
            })
            .into(),
            Step::Fix(FixTarget::SeparateNames { path: path.clone() }),
            again,
        ],
        RewindFailure::Blocked {
            conflicts,
            selected,
        } => return blocked_rewind(arguments, conflicts, selected),
        RewindFailure::Unavailable { content, .. } => {
            content_repair(&content.cause).followed_by(again)
        }
        RewindFailure::Common(error) => common_repair(error).followed_by(again),
    })
}

/// The directory of a rename that is not registered goes back before anything else.
fn move_back(name: &PluginName, to: &PluginName) -> Repair {
    Repair::then_retry(vec![Step::Fix(FixTarget::MoveDirectory {
        from: IntentPath::Plugin(to.clone()),
        to: IntentPath::Plugin(name.clone()),
    })])
}

fn rename_repair(cause: &RenameFailure) -> Repair {
    match cause {
        RenameFailure::DirectoryExists(name) => {
            Repair::only(vec![Step::Fix(FixTarget::Name { name: name.clone() })])
        }
        RenameFailure::NoSource(_) => Repair::only(Vec::new()),
        RenameFailure::Common(error) => common_repair(error),
    }
}

/// What repairs a failure that any operation may meet.
fn common_repair(error: &CommonError) -> Repair {
    match error {
        CommonError::Entry(error) => entry_repair(error),
        CommonError::Registry(error) => registry_repair(error),
        CommonError::Host(_) => host_fault(),
        CommonError::Cancelled => Repair::only(Vec::new()),
    }
}

/// What a fault of Enco itself leaves to do: the owner looks into it.
fn host_fault() -> Repair {
    Repair::only(vec![Step::AskOwner(OwnerAction::HostFault)])
}

fn entry_repair(error: &EntryError) -> Repair {
    Repair::then_retry(vec![Step::Fix(FixTarget::Entry {
        path: error.path.clone(),
    })])
}

/// What repairs the build of the plugin `name`.
fn build_repair(name: &PluginName, failure: &BuildFailure) -> Repair {
    match failure {
        BuildFailure::Unusable(error) => entry_repair(error),
        BuildFailure::SourceChanged => Repair::retry(),
        // What the build's environment leads to is registered configuration, of the Space
        // or of the node; installing a toolchain is a download the owner decides on.
        BuildFailure::Toolchain { problem, .. } => match problem {
            ToolchainProblem::NotFound { .. } | ToolchainProblem::Release { .. } => {
                Repair::then_retry(vec![Step::Fix(FixTarget::Environment)])
            }
            ToolchainProblem::Fails { .. } | ToolchainProblem::Target => {
                Repair::only(vec![Step::AskOwner(OwnerAction::Toolchain {
                    name: name.clone(),
                })])
            }
        },
        BuildFailure::Cargo { .. }
        | BuildFailure::NoArtifact(_)
        | BuildFailure::EmptySettings(_)
        | BuildFailure::TooLarge { .. } => {
            Repair::then_retry(vec![Step::Fix(FixTarget::Source { name: name.clone() })])
        }
    }
}

/// What repairs a failure of the control plane to decide a command.
///
/// A control plane that takes no command from this node is brought back by the step its
/// reason names, on this node or on the one that leads, and then the operation can be repeated.
/// A command that may have been taken is not repeated: repeating it could take effect twice, so
/// what is registered is read afterwards instead. A stopped replica shows in the status with its
/// own step. Everything else is a fault the owner looks into; every failure is listed, so a new
/// one is given its repair here.
fn control_repair(error: &ControlError) -> Repair {
    match error {
        ControlError::Unavailable(unavailable) => {
            Repair::then_retry(vec![Step::AskOwner(control_plane_action(unavailable))])
        }
        ControlError::LeaderTookNothing {
            leader,
            cause: NotTaken::Stopped { .. },
        } => Repair::then_retry(vec![Step::AskOwner(OwnerAction::RestartNode {
            node: leader.clone(),
        })]),
        ControlError::DecisionUnknown { .. } => Repair::only(vec![CallStep::Recheck.into()]),
        ControlError::LeaderTookNothing {
            cause: NotTaken::Failed { .. } | NotTaken::Lacking,
            ..
        } => host_fault(),
    }
}

/// What repairs registered content that could not be read.
pub(in crate::status) fn content_repair(cause: &ContentFailure) -> Repair {
    match cause {
        ContentFailure::Missing { unreached, .. } => unobtained(unreached),
        ContentFailure::Corrupt { .. } | ContentFailure::Unreadable(_) => host_fault(),
    }
}

/// What repairs content this node lacks and that no other node gave, `unreached` being the
/// nodes that gave no answer.
///
/// A node that gave no answer may hold it, so the link to each is restored and the operation
/// repeated. Once every node answered, none holds it: a fault the owner looks into.
fn unobtained(unreached: &[NodeName]) -> Repair {
    if unreached.is_empty() {
        return host_fault();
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
        RegistryError::NotNext | RegistryError::NodeChanged => {
            Repair::then_retry(vec![CallStep::Recheck.into()])
        }
        RegistryError::UnknownRegistration { .. } | RegistryError::OtherNode { .. } => {
            Repair::only(vec![CallStep::List(None).into()])
        }
        RegistryError::UnknownPlugin(_) => Repair::only(vec![CallStep::Recheck.into()]),
        RegistryError::NoRollbackTarget | RegistryError::Stopped => Repair::only(Vec::new()),
        RegistryError::Control(error) => control_repair(error),
        RegistryError::Unobtained(error) => unobtained(&error.unreached),
        RegistryError::FactoryNotShipped(name) => {
            Repair::only(vec![Step::AskOwner(OwnerAction::ShipFactoryCode {
                name: name.clone(),
            })])
        }
        RegistryError::Fault(_) => host_fault(),
    }
}

/// The next steps after a rewind that conflicts in the paths it selected blocked.
///
/// Unregistered changes are kept unless the Agent overwrites them; registering them first makes
/// the same rewind succeed, because their paths then changed after the target. Overwriting writes
/// every path the rewind selected, not only the blocked ones.
fn blocked_rewind(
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
