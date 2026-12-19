#![expect(clippy::unwrap_used, reason = "behavior fixtures fail with context")]
use crate::support;

use enco_core::*;
use enco_host::{
    SqliteStore,
    development::*,
    status::{
        AttentionKind, CallStep, Divergence, FixTarget, OwnerAction, Status, Step, Steps,
        self_status_spec,
    },
};
use enco_kernel::*;
use serde_json::{Map, Value, json};
use std::{path::Path, sync::Arc};
use support::*;
use tokio_util::sync::CancellationToken;

struct Node {
    development: Arc<Development>,
    registry: Arc<Registry>,
    store: Arc<SqliteStore>,
    kernel: Kernel,
}

impl Node {
    async fn start(root: &Path) -> Self {
        let provider = ScriptedProvider::new(vec![]);
        let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
        for bytes in [b"one".as_slice(), b"two", b"three"] {
            runtime.insert(bytes, fixture(provider.clone(), provider.clone()));
        }
        let (development, registry, store) =
            scripted_home(root, runtime, configuration(), vec![]).await;
        let kernel = Kernel::start(
            kernel_deps(
                root,
                store.clone(),
                registry.clone(),
                None,
                Some(development.clone()),
            )
            .await,
        )
        .await
        .unwrap();
        Self {
            development,
            registry,
            store,
            kernel,
        }
    }

    async fn source(&self, root: &Path, name: &str, bytes: &[u8]) -> Registered {
        source_fixture(
            root,
            &self.store,
            &self.development,
            &self.registry,
            name,
            bytes,
        )
        .await
    }

    async fn status(&self, root: &Path) -> Status {
        current_status(
            root,
            &self.development,
            &self.kernel,
            &enco_host::link::Unlinked,
        )
        .await
    }

    async fn apply(&self) -> Applied {
        self.development
            .apply(
                &self.registry,
                Initiator::Owner { reason: None },
                &CancellationToken::new(),
            )
            .await
            .unwrap()
    }

    /// Register `label` as the only setting of the plugin `name`, with nothing else changed;
    /// the generation it brings.
    async fn settings(&self, root: &Path, name: &str, label: &str) -> GenerationRecord {
        let mut document = configuration();
        document["plugin"][name] = json!({"config": {"label": label}});
        std::fs::write(
            root.join("config.toml"),
            toml::to_string(&document).unwrap(),
        )
        .unwrap();
        self.apply().await.registered.unwrap().generations.remove(0)
    }

    async fn promote(&self, generation: &GenerationRecord) {
        for _ in 0..TRIAL_CALLS {
            self.registry
                .report(&named(generation.id).into(), Verdict::Ok, None)
                .await
                .unwrap();
        }
    }

    /// Have the trial of `generation` fail with [`trap`].
    async fn fail(&self, generation: &GenerationRecord) {
        self.registry
            .report(&named(generation.id).into(), Verdict::Failed(trap()), None)
            .await
            .unwrap();
    }
}

fn trap() -> Failure {
    Failure {
        code: code::PLUGIN_TRAP.into(),
        message: "fixture trap".into(),
        retryable: false,
    }
}

fn attention(status: &Status, kind: &str) -> Value {
    serde_json::to_value(status).unwrap()["needs_attention"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == kind)
        .unwrap()
        .clone()
}

fn steps(status: &Status, kind: impl Fn(&AttentionKind) -> bool) -> Steps {
    status
        .attention()
        .into_iter()
        .find(|item| kind(&item.kind))
        .unwrap()
        .next
}

#[tokio::test]
async fn a_node_that_failed_to_catch_up_says_where_it_is_until_it_does() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path()).await;
    let instructions = root.path().join("AGENTS.md");
    std::fs::write(&instructions, "Be brief.\n").unwrap();
    let one = node.source(root.path(), "alpha", b"one").await;
    let healthy = node.status(root.path()).await;
    let control = &healthy.node.execution.control_plane;
    assert_eq!(control.registration, Some(one.registration.id));
    assert_eq!(healthy.development.registration, one.registration.id);
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER refuse_follow BEFORE INSERT ON followed BEGIN SELECT RAISE(FAIL, 'follow unavailable'); END").unwrap();
    // The control plane accepts the next registration, which also removes the owner's
    // instructions, and this node fails to follow it.
    std::fs::remove_file(&instructions).unwrap();
    let two = node.source(root.path(), "alpha", b"two").await;
    assert!(two.unfollowed.is_some());
    let status = node.status(root.path()).await;
    // The instructions the latest registration removed are still in effect here.
    let owner = &status.development.instructions[&InstructionsFile::Owner];
    assert_eq!(owner.running, Some(one.registration.id));
    assert_eq!(owner.registered, None);
    assert_eq!(owner.home, None);
    let behind = attention(&status, "behind");
    assert_eq!(behind["registration"], json!(one.registration.id));
    assert_eq!(behind["latest"], json!(two.registration.id));
    assert_eq!(status.development.followed, one.registration.id);
    assert_eq!(status.development.registration, two.registration.id);
    // The store failed, which is what the registration that met the failure was told too.
    assert!(matches!(
        steps(&status, |kind| matches!(kind, AttentionKind::Behind { .. })).first[..],
        [Step::AskOwner(OwnerAction::HostFault)]
    ));
    // The registered layer is the latest registration, whichever one this node runs by: the
    // home holds what registration two brought, so nothing in it is unregistered.
    assert_eq!(
        status.development.plugins["alpha"].home.code,
        Some(HomeState::Registered)
    );
    assert_eq!(status.attention().len(), 1);
    // What the home holds beyond the latest registration is listed while the node is behind
    // as at any other time: a node that stays behind may register what repairs it.
    let gamma = root.path().join("plugins/gamma");
    std::fs::create_dir(&gamma).unwrap();
    std::fs::write(gamma.join("source.txt"), b"new").unwrap();
    assert_eq!(node.status(root.path()).await.attention().len(), 2);
    std::fs::remove_dir_all(&gamma).unwrap();
    // What cannot be read is reported whichever registration this node runs by.
    let config = root.path().join("config.toml");
    let aside = root.path().join("config.aside");
    std::fs::rename(&config, &aside).unwrap();
    std::fs::create_dir(&config).unwrap();
    let unreadable = node.status(root.path()).await;
    assert_eq!(attention(&unreadable, "unusable")["path"], "config.toml");
    attention(&unreadable, "behind");
    std::fs::remove_dir(&config).unwrap();
    std::fs::rename(&aside, &config).unwrap();
    sql.execute_batch("DROP TRIGGER refuse_follow").unwrap();
    // The next apply finds nothing to register and has the node try again.
    assert!(node.apply().await.registered.is_none());
    let status = node.status(root.path()).await;
    assert_eq!(status.development.followed, two.registration.id);
    let owner = InstructionsFile::Owner;
    assert!(!status.development.instructions.contains_key(&owner));
    assert!(
        !status
            .attention()
            .iter()
            .any(|item| matches!(item.kind, AttentionKind::Behind { .. }))
    );
}

#[tokio::test]
async fn a_stopped_control_plane_needs_attention_and_says_how_far_it_applied() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path()).await;
    let running = node.status(root.path()).await.node.execution;
    assert_eq!(running.seat, enco_kernel::Seat::Leads);
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_registration BEFORE INSERT ON registrations BEGIN SELECT RAISE(FAIL, 'registration unavailable'); END").unwrap();
    // The voter takes a registration, fails to apply it, and stops.
    let directory = root.path().join("plugins/alpha");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("source.txt"), b"one").unwrap();
    retain_build(root.path(), &node.store, &directory, b"one").await;
    let failed = node
        .development
        .apply(
            &node.registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await;
    assert!(failed.is_err_and(|failed| failed.undecided()));
    let status = node.status(root.path()).await;
    let stopped = attention(&status, "control_plane_unavailable");
    assert_eq!(stopped["applied"], json!(running.control_plane.applied));
    assert!(matches!(
        steps(&status, |kind| matches!(
            kind,
            AttentionKind::ControlPlaneUnavailable { .. }
        ))
        .first[..],
        [Step::AskOwner(OwnerAction::Restart)]
    ));
    // What the node already runs is still reported.
    assert_eq!(
        status.node.execution.control_plane.registration,
        running.control_plane.registration
    );
}

#[tokio::test]
async fn home_attention_distinguishes_meaning_build_evidence_and_read_failures() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path()).await;
    node.source(root.path(), "alpha", b"one").await;
    let path = root.path().join("plugins/alpha/source.txt");
    std::fs::write(&path, b"one with a comment").unwrap();
    attention(&node.status(root.path()).await, "unbuilt");
    retain_build(root.path(), &node.store, path.parent().unwrap(), b"one").await;
    let config = root.path().join("config.toml");
    let mut text = std::fs::read_to_string(&config).unwrap();
    text.push_str("\n# Owner comment\n");
    std::fs::write(&config, &text).unwrap();
    let applied = node.apply().await;
    assert!(applied.registered.is_none());
    assert_eq!(
        applied.text_only,
        [IntentPath::Configuration, "plugins/alpha".parse().unwrap()]
    );
    let status = node.status(root.path()).await;
    assert!(status.attention().is_empty());
    assert_eq!(
        status.development.configuration.home,
        HomeState::Modified {
            meaning: Meaning::Same
        }
    );
    assert_eq!(
        status.development.plugins["alpha"].home.code,
        Some(HomeState::Modified {
            meaning: Meaning::Same
        })
    );
    text.push_str("\n[plugin.alpha.config]\nlabel = 'edited'\n");
    std::fs::write(&config, &text).unwrap();
    let status = node.status(root.path()).await;
    assert_eq!(status.attention().len(), 1);
    assert_eq!(attention(&status, "unregistered")["path"], "config.toml");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    assert_eq!(
        attention(&node.status(root.path()).await, "removed")["path"],
        "plugins/alpha"
    );
    std::fs::remove_dir(root.path().join("plugins")).unwrap();
    std::fs::write(root.path().join("plugins"), "not a directory").unwrap();
    let status = node.status(root.path()).await;
    assert_eq!(
        status.development.plugins_unreadable.as_ref().unwrap().path,
        root.path().join("plugins")
    );
    attention(&status, "plugins_unreadable");
    node.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn runtime_attention_uses_the_selected_generation_and_keeps_running_source_only_when_it_differs()
 {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path()).await;
    let first = node.source(root.path(), "alpha", b"one").await;
    for _ in 0..TRIAL_CALLS {
        node.registry
            .report(&named(first.generations[0].id).into(), Verdict::Ok, None)
            .await
            .unwrap();
    }
    let second = node.source(root.path(), "alpha", b"two").await;
    node.registry.rollback().await.unwrap();
    let status = node.status(root.path()).await;
    let diverged = attention(&status, "diverged");
    assert_eq!(
        diverged["divergence"]["registered"],
        json!(PluginActivation::Generation {
            registration: second.generations[0].id.registration,
            factory: None,
        })
    );
    assert_eq!(
        diverged["next"]["first"][0]["arguments"],
        json!({"registration":first.registration.id,"paths":["plugins/alpha"]})
    );
    let broken = node.source(root.path(), "alpha", b"three").await;
    let failure = Failure {
        code: code::PLUGIN_TRAP.into(),
        message: "fixture trap".into(),
        retryable: false,
    };
    node.registry
        .report(
            &named(broken.generations[0].id).into(),
            Verdict::Failed(failure.clone()),
            None,
        )
        .await
        .unwrap();
    let rolled = attention(&node.status(root.path()).await, "rolled_back");
    assert_eq!(rolled["cause"]["failure"], json!(failure));
    assert_eq!(
        rolled["next"]["alternative"][0]["arguments"]["registration"],
        json!(first.registration.id)
    );
    let alone = node.source(root.path(), "alone", b"one").await;
    node.registry
        .report(
            &named(alone.generations[0].id).into(),
            Verdict::Failed(failure),
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        attention(&node.status(root.path()).await, "stopped")["path"],
        "plugins/alone"
    );
    let mut document = configuration();
    document["run"] = json!({"max_rounds": 23});
    std::fs::write(
        root.path().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    node.apply().await;
    node.registry.rollback().await.unwrap();
    attention(&node.status(root.path()).await, "configuration_diverged");
    node.kernel.shutdown().await.unwrap();
}

/// New settings alone run with the plugin's registered code. Where the same code runs instead
/// of them after their trial failed, it runs with other settings, so the settings failed.
#[tokio::test]
async fn settings_that_fail_with_the_code_that_runs_instead_are_what_failed() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path()).await;
    let code = node.source(root.path(), "alpha", b"one").await;
    node.promote(&code.generations[0]).await;
    let settings = node.settings(root.path(), "alpha", "new").await;
    node.fail(&settings).await;
    let status = node.status(root.path()).await;
    let rolled = attention(&status, "rolled_back");
    assert_eq!(
        rolled["cause"],
        json!({"kind": "settings", "failure": trap()})
    );
    assert_eq!(
        rolled["next"]["first"][1],
        json!({"purpose": "fix", "target": "plugin_settings", "name": "alpha"})
    );
    assert_eq!(rolled["next"]["alternative"], Value::Null);
    assert!(status.document().contains(&format!(
        "Registration {}'s settings failed: fixture trap. Registering the same settings again changes nothing.",
        settings.id.registration
    )));
    node.kernel.shutdown().await.unwrap();
}

/// Where other code runs instead, the registered code came back with the settings, and the
/// two failed together: the status names both, and its steps lead to both and to keeping what
/// runs.
#[tokio::test]
async fn settings_that_fail_with_registered_code_that_does_not_run_fail_together_with_it() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path()).await;
    let running = node.source(root.path(), "alpha", b"one").await;
    node.promote(&running.generations[0]).await;
    let registered = node.source(root.path(), "alpha", b"two").await;
    node.fail(&registered.generations[0]).await;
    let settings = node.settings(root.path(), "alpha", "new").await;
    node.fail(&settings).await;
    let status = node.status(root.path()).await;
    let rolled = attention(&status, "rolled_back");
    assert_eq!(
        rolled["cause"],
        json!({
            "kind": "code_and_settings",
            "failure": trap(),
            "code": registered.registration.id,
        })
    );
    assert_eq!(
        rolled["next"]["first"][1],
        json!({"purpose": "fix", "target": "source_or_settings", "name": "alpha"})
    );
    // Returning the directory keeps the running code and tries the new settings with it,
    // so the step does not promise to keep what runs.
    let returning = &rolled["next"]["alternative"][0];
    assert_eq!(returning["call"], "rewind");
    assert_eq!(
        returning["arguments"],
        json!({"registration": running.registration.id, "paths": ["plugins/alpha"]})
    );
    let document = status.document();
    assert!(
        document.contains(&format!(
            "Registration {}'s settings with registration {}'s code failed: fixture trap. Registering the same source and settings again changes nothing.",
            settings.id.registration, registered.registration.id
        )),
        "{document}"
    );
    assert!(
        document.contains(
            "fix whichever the failure comes from: the source in `plugins/alpha` or `[plugin.alpha]` in `config.toml`, then register"
        ),
        "{document}"
    );
    node.kernel.shutdown().await.unwrap();
}

/// Where nothing runs instead, the registered code and the settings failed together as well.
#[tokio::test]
async fn settings_that_fail_with_registered_code_while_nothing_runs_fail_together_with_it() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path()).await;
    let registered = node.source(root.path(), "alpha", b"one").await;
    node.fail(&registered.generations[0]).await;
    let settings = node.settings(root.path(), "alpha", "new").await;
    node.fail(&settings).await;
    let stopped = attention(&node.status(root.path()).await, "stopped");
    assert_eq!(
        stopped["cause"]["cause"],
        json!({
            "kind": "code_and_settings",
            "failure": trap(),
            "code": registered.registration.id,
        })
    );
    let first = stopped["next"]["first"].as_array().unwrap();
    assert_eq!(
        first[0],
        json!({"purpose": "fix", "target": "source_or_settings", "name": "alpha"})
    );
    assert_eq!(first[1]["call"], "register");
    assert_eq!(first.len(), 2);
    node.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn owner_switch_and_stopped_owners_are_reported_from_execution_facts() {
    let root = tempfile::tempdir().unwrap();
    let runtime = factory_runtime(fixture(
        ScriptedProvider::new(vec![]),
        ScriptedProvider::new(vec![]),
    ));
    let (development, registry, store) =
        scripted_home(root.path(), runtime, configuration(), vec![]).await;
    let session = root_named(&store, "broken").await;
    // A recorded schedule whose rule this host cannot read back stops the Scheduler.
    crate::store::Actor {
        store: &store,
        session: session.id,
    }
    .create_schedule(ScheduleRule::Cron {
        expr: "invalid".into(),
        timezone: None,
    })
    .await;
    // A future Log body is valid JSON but unreadable by this host's Session owner.
    rusqlite::Connection::open(root.path().join("enco.db"))
        .unwrap()
        .execute(
            "INSERT INTO log(session_id,epoch,seq,at,body) VALUES (?,1,2,?,?)",
            rusqlite::params![
                session.id.to_string(),
                session.created_at.to_rfc3339(),
                r#"{"kind":"future_record"}"#
            ],
        )
        .unwrap();
    let kernel = Kernel::start(
        kernel_deps(
            root.path(),
            store,
            registry,
            None,
            Some(development.clone()),
        )
        .await,
    )
    .await
    .unwrap();
    kernel.set_safe_mode(true).await.unwrap();
    assert!(kernel.schedules(None).await.is_err());
    kernel.shutdown().await.unwrap();
    let status = current_status(
        root.path(),
        &development,
        &kernel,
        &enco_host::link::Unlinked,
    )
    .await;
    for kind in ["safe_mode", "scheduler_stopped", "session_stopped"] {
        attention(&status, kind);
    }
}

/// The match has no wildcard, so a new step kind fails to compile until it is chained in here.
fn successor(step: &CallStep) -> Option<CallStep> {
    let registration = RegistrationId(3);
    let plugin: IntentPath = "plugins/web".parse().unwrap();
    let (name, to): (PluginName, PluginName) = ("old".parse().unwrap(), "new".parse().unwrap());
    Some(match step {
        CallStep::Review(_) => CallStep::Compare(HistoryQuery::Compare {
            from: Some(HistoryPoint::Home),
            to: HistoryPoint::Registration(registration.into()),
        }),
        CallStep::Compare(_) => CallStep::List(Some(registration.into())),
        CallStep::List(_) => CallStep::Show(registration.into()),
        CallStep::Show(_) => CallStep::Register,
        CallStep::Register => CallStep::RegisterRemoval,
        CallStep::RegisterRemoval => CallStep::CatchUp,
        CallStep::CatchUp => CallStep::Discard {
            registration: registration.into(),
            paths: vec![IntentPath::Configuration],
        },
        CallStep::Discard { .. } => CallStep::KeepRunning {
            registration,
            path: plugin,
        },
        CallStep::KeepRunning { .. } => CallStep::Restore {
            registration: registration.into(),
            paths: vec![plugin],
        },
        CallStep::Restore { .. } => CallStep::Rewind(RewindArguments {
            registration: registration.into(),
            paths: None,
            overwrite: false,
        }),
        CallStep::Rewind(_) => CallStep::Overwrite {
            registration: registration.into(),
            paths: vec![plugin],
        },
        CallStep::Overwrite { .. } => CallStep::RecordName { name, to },
        CallStep::RecordName { .. } => CallStep::Rename { name, to },
        CallStep::Rename { .. } => CallStep::TakeOver { name: to },
        CallStep::TakeOver { .. } => CallStep::Recheck,
        CallStep::Recheck => return None,
    })
}

fn every_call_step() -> Vec<CallStep> {
    let first = CallStep::Review(HistoryQuery::Compare {
        from: None,
        to: HistoryPoint::Home,
    });
    std::iter::successors(Some(first), successor).collect()
}

/// Check and parse as execution does: dispatch checks the declared schema, then the tool's name
/// selects the one parser of that tool.
fn parse_as_executed(tool: &str, arguments: Map<String, Value>) -> Result<Value, Failure> {
    let developed = DevelopmentTool::named(tool);
    let spec = match developed {
        Some(tool) => tool.spec().unwrap(),
        None => {
            assert_eq!(tool, STATUS);
            self_status_spec()
        }
    };
    let arguments = spec
        .input_schema
        .accept(arguments)
        .map_err(|error| Failure {
            code: code::TOOL_INVALID_ARGUMENTS.into(),
            message: error.to_string(),
            retryable: false,
        })?;
    match developed {
        Some(tool) => tool
            .parse(arguments)
            .map(|call| serde_json::to_value(call).unwrap()),
        None => Ok(Value::Object(arguments)),
    }
}

#[test]
fn every_suggested_call_parses_with_the_parser_execution_uses() {
    let reason = json!("Keep the running behavior");
    for step in every_call_step() {
        let invocation = step.invocation();
        let Value::Object(mut arguments) = serde_json::to_value(&invocation.arguments).unwrap()
        else {
            panic!("{step:?} suggests arguments that are not an object");
        };
        for field in invocation.agent_supplies {
            assert_eq!(arguments[field], REASON_PLACEHOLDER, "{step:?}");
            assert_eq!(
                parse_as_executed(invocation.tool, arguments.clone())
                    .unwrap_err()
                    .code,
                code::TOOL_INVALID_ARGUMENTS,
                "{step:?} must not run with the placeholder"
            );
            arguments.insert(field.into(), reason.clone());
        }
        assert_eq!(
            parse_as_executed(invocation.tool, arguments.clone()).unwrap(),
            Value::Object(arguments),
            "{step:?}"
        );
    }

    // The declared schema, which a call passes before it is parsed, rejects empty `paths`.
    let Value::Object(empty_paths) = json!({"registration": 3, "paths": []}) else {
        panic!("object");
    };
    assert_eq!(
        parse_as_executed(REWIND, empty_paths).unwrap_err().code,
        code::TOOL_INVALID_ARGUMENTS
    );
}

#[test]
fn a_rename_that_fails_after_moving_moves_the_directory_back_before_its_own_repair() {
    let (name, to): (PluginName, PluginName) = ("old".parse().unwrap(), "new".parse().unwrap());
    let back = Step::Fix(FixTarget::MoveDirectory {
        from: IntentPath::Plugin(to.clone()),
        to: IntentPath::Plugin(name.clone()),
    });
    let again = Step::Call(CallStep::Rename {
        name: name.clone(),
        to: to.clone(),
    });
    for (error, repair) in [
        // Another registration came first: the same rename may succeed on what is latest now.
        (
            RegistryError::Conflict("registration baseline".into()),
            vec![Step::Call(CallStep::Recheck), again],
        ),
        // The name is taken, so repeating the same rename fails again: another name is needed.
        (
            RegistryError::Rejected(vec![Cause::NameTaken { name: to.clone() }]),
            vec![Step::Fix(FixTarget::Name { name: to.clone() })],
        ),
    ] {
        let failed = Failed {
            operation: Operation::Rename {
                name: name.clone(),
                to: to.clone(),
            },
            error: Box::new(DevelopmentError::Moved(Box::new(
                DevelopmentError::Registry(error),
            ))),
        };
        assert_eq!(failed.code(), code::PLUGIN_REJECTED);
        let next = failed.next();
        assert_eq!(next.first, [vec![back.clone()], repair].concat());
        assert!(next.alternative.is_none());
    }
}

#[tokio::test]
async fn fallback_to_factory_exposes_an_unserved_use_without_inventing_source_to_rewind() {
    let root = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    let mut optional = fixture(provider.clone(), provider);
    optional.credentials = vec![credential(false)];
    runtime.insert(b"optional", optional);
    let (development, registry, store) =
        scripted_home(root.path(), runtime, configuration(), vec![]).await;
    let trial = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "fixture",
        b"optional",
    )
    .await;
    let mut document = configuration();
    document["endpoint"]["embed"]["secret"] = FIXTURE_SECRET.into();
    std::fs::write(
        root.path().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    development
        .apply(
            &registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    registry
        .report(
            &named(trial.generations[0].id).into(),
            Verdict::Failed(Failure {
                code: code::PLUGIN_TRAP.into(),
                message: "fixture trap".into(),
                retryable: false,
            }),
            None,
        )
        .await
        .unwrap();
    let kernel = Kernel::start(
        kernel_deps(
            root.path(),
            store,
            registry,
            None,
            Some(development.clone()),
        )
        .await,
    )
    .await
    .unwrap();
    let status = current_status(
        root.path(),
        &development,
        &kernel,
        &enco_host::link::Unlinked,
    )
    .await;
    assert_eq!(
        attention(&status, "unserved_use")["usage"]["user"],
        "memory.embedding"
    );
    assert!(
        attention(&status, "rolled_back")["next"]
            .get("alternative")
            .is_none()
    );
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_table_the_current_host_cannot_read_is_reported_at_its_owner() {
    let root = tempfile::tempdir().unwrap();
    let runtime = factory_runtime(fixture(
        ScriptedProvider::new(vec![]),
        ScriptedProvider::new(vec![]),
    ));
    let store = Arc::new(open_store(root.path()).await);
    let mut old = registry_deps(store.clone(), runtime.clone(), FACTORY_BYTES);
    old.owners
        .iter_mut()
        .find(|owner| owner.tables.iter().any(|table| table.name() == "memory"))
        .unwrap()
        .declare = |_, _| Ok(enco_kernel::TableDeclaration::default());
    let mut document = configuration();
    document["memory"]["embedding"] = "missing".into();
    let (development, registry) =
        open_home(root.path(), store.clone(), old, document.clone()).await;
    drop((development, registry));
    let (development, registry) = open_home(
        root.path(),
        store.clone(),
        registry_deps(store.clone(), runtime, FACTORY_BYTES),
        document,
    )
    .await;
    let kernel = Kernel::start(
        kernel_deps(
            root.path(),
            store,
            registry,
            None,
            Some(development.clone()),
        )
        .await,
    )
    .await
    .unwrap();
    let status = current_status(
        root.path(),
        &development,
        &kernel,
        &enco_host::link::Unlinked,
    )
    .await;
    assert_eq!(
        attention(&status, "invalid_table")["error"]["table"],
        "memory"
    );
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn registered_code_provenance_follows_the_selected_generation_through_settings() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path()).await;
    let provenance = |status: Status| {
        status.development.plugins["fixture"]
            .registered
            .as_ref()
            .unwrap()
            .plugin
            .selected
            .as_ref()
            .unwrap()
            .source
    };
    assert!(provenance(node.status(root.path()).await) == CodeSource::Factory);
    let source = node.source(root.path(), "fixture", b"one").await;
    let generation = &source.generations[0];
    let Origin::Directory {
        source: content, ..
    } = generation.origin
    else {
        panic!("source registration must record its directory");
    };
    let registered_code = CodeSource::Directory {
        registration: source.registration.id,
        source: content,
    };
    assert!(provenance(node.status(root.path()).await) == registered_code);
    let mut document = configuration();
    document["plugin"]["fixture"]["config"] = json!({"label": "new settings"});
    std::fs::write(
        root.path().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    // A settings-only generation keeps the provenance of the code it runs.
    let settings = node.apply().await.registered.unwrap().generations[0].id;
    let status = node.status(root.path()).await;
    let registered = &status.development.plugins["fixture"]
        .registered
        .as_ref()
        .unwrap()
        .plugin
        .selected
        .as_ref()
        .unwrap();
    assert_eq!(
        registered.here.unwrap().code(),
        CodeRef::from(named(settings)).code
    );
    assert!(registered.source == registered_code);
    node.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn new_plugins_and_each_runtime_difference_offer_scoped_repairs() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path()).await;
    std::fs::create_dir(root.path().join("plugins/draft")).unwrap();
    std::fs::write(root.path().join("plugins/draft/source.txt"), "draft").unwrap();
    let draft: IntentPath = "plugins/draft".parse().unwrap();
    let new = steps(
        &node.status(root.path()).await,
        |kind| matches!(kind, AttentionKind::New { path } if *path == draft),
    );
    assert_eq!(new.first, [Step::Call(CallStep::Register)]);
    std::fs::remove_dir_all(root.path().join("plugins/draft")).unwrap();
    node.source(root.path(), "alpha", b"one").await;
    node.development
        .rename(
            &node.registry,
            &"alpha".parse().unwrap(),
            &"beta".parse().unwrap(),
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    node.registry.rollback().await.unwrap();
    let name = steps(&node.status(root.path()).await, |kind| {
        matches!(kind, AttentionKind::Diverged { divergence: Divergence::Name { running, .. }, .. }
            if running.as_str() == "alpha")
    });
    assert_eq!(
        name.first,
        [Step::Call(CallStep::RecordName {
            name: "beta".parse().unwrap(),
            to: "alpha".parse().unwrap(),
        })]
    );
    assert!(name.alternative.is_none());
    let mut document = configuration();
    document["plugin"]["fixture"]["config"] = json!({"label": "new settings"});
    std::fs::write(
        root.path().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    node.apply().await;
    node.registry.rollback().await.unwrap();
    let settings = steps(&node.status(root.path()).await, |kind| {
        matches!(
            kind,
            AttentionKind::Diverged {
                divergence: Divergence::Settings { .. },
                ..
            }
        )
    });
    assert!(matches!(settings.first.as_slice(), [
        Step::Call(CallStep::Compare(_)),
        Step::Fix(FixTarget::PluginSettings { name }),
        Step::Call(CallStep::Register),
    ] if name.as_str() == "fixture"));
    assert!(settings.alternative.is_none());
    let removal_target = node.source(root.path(), "removed", b"one").await;
    for _ in 0..TRIAL_CALLS {
        node.registry
            .report(
                &named(removal_target.generations[0].id).into(),
                Verdict::Ok,
                None,
            )
            .await
            .unwrap();
    }
    std::fs::remove_dir_all(root.path().join("plugins/removed")).unwrap();
    let removed = node.apply().await.registered.unwrap().registration.id;
    node.registry.rollback().await.unwrap();
    let restored = steps(&node.status(root.path()).await, |kind| {
        matches!(kind, AttentionKind::Diverged { divergence: Divergence::Unregistered { removed_by, .. }, .. }
            if *removed_by == removed)
    });
    assert!(matches!(
        restored.first.as_slice(),
        [Step::Call(CallStep::Compare(_))]
    ));
    node.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn rename_precheck_rejection_keeps_its_plugin_error_code() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path()).await;
    let tool = enco_host::development_tools(node.development.clone(), node.registry.clone())
        .unwrap()
        .into_iter()
        .find(|tool| tool.spec().name == RENAME)
        .unwrap();
    let session = node.kernel.open_session("rename").await.unwrap();
    let outcome = tool
        .call(
            CallContext {
                session: SessionRef {
                    id: session.id,
                    name: session.name.clone(),
                },
                working_dir: session.working_dir.clone(),
                environment: Arc::default(),
                call: CallId::new(),
                cancel: CancellationToken::new(),
                result_budget: 10000,
            },
            json!({"name":"fixture", "to":"renamed", "reason":"Use the new name"})
                .as_object()
                .unwrap()
                .clone(),
        )
        .await;
    assert!(
        matches!(outcome, Outcome::Failed { failure } if failure.code == code::PLUGIN_REJECTED)
    );
    node.kernel.shutdown().await.unwrap();
}
