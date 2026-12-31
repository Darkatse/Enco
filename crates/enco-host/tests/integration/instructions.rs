#![expect(
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support;

use async_trait::async_trait;
use enco_core::*;
use enco_host::{
    BackgroundCommands, FullNodeStore,
    development::*,
    status::{AttentionKind, CallStep, FixTarget, Status, Step, Steps},
};
use enco_kernel::*;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use support::*;
use tokio_util::sync::CancellationToken;

/// The owner's and the profile's instructions one composition read.
type Read = (Option<RegisteredText>, Option<RegisteredText>);

/// Records the standing instructions of each composition.
#[derive(Default)]
struct Observed(Mutex<Vec<Read>>);

#[async_trait]
impl Composer for Observed {
    async fn compose(
        &self,
        _: &ComposerOptions,
        input: &ComposeInput,
    ) -> Result<Composition, Failure> {
        let owner = input.owner_context.as_ref().unwrap();
        let read = (
            owner.instructions.clone(),
            input.profile_instructions.clone(),
        );
        self.0.lock().unwrap().push(read);
        Ok(Composition::Plan(reply_plan(input)))
    }
}

/// Answers every request.
struct Replies;

#[async_trait]
impl Provider for Replies {
    async fn complete(
        &self,
        _: &ProviderSettings,
        _: ProviderRequest,
        _: Option<Recording>,
    ) -> Result<Answered, StoreError> {
        Ok(Answered {
            result: reply("ok").map_err(CompleteError::from),
            origin: None,
        })
    }
}

struct Node {
    development: Arc<Development>,
    registry: Arc<Registry>,
    store: Arc<FullNodeStore>,
    background: Arc<BackgroundCommands>,
    kernel: Kernel,
    observed: Arc<Observed>,
}

impl Node {
    /// Start a node on `root`; a new home is registered with `document` as its configuration.
    async fn start(root: &Path, document: serde_json::Value) -> Self {
        let observed = Arc::new(Observed::default());
        let runtime = factory_runtime(fixture(Arc::new(Replies), ScriptedProvider::new(vec![])));
        runtime.insert(COMPOSER_BYTES, composer_loaded(observed.clone()));
        let (development, registry, store) = scripted_home(root, runtime, document, vec![]).await;
        let background = background_commands(&store, root);
        let deps = kernel_deps_with(
            root,
            store.clone(),
            registry.clone(),
            None,
            Some(development.clone()),
            background.clone(),
        )
        .await;
        Self {
            development,
            registry,
            store,
            background,
            kernel: Kernel::start(deps).await.unwrap(),
            observed,
        }
    }

    async fn stop(self) {
        shut_down(self.kernel, self.store).await;
    }

    /// The instructions the next Round of the Session `main` reads.
    async fn round(&self) -> Read {
        let session = self.kernel.open_session("main").await.unwrap();
        let mut rx = self.kernel.subscribe(session.id).await.unwrap();
        self.kernel
            .submit(session.id, EventId::new(), "hello".into(), Vec::new())
            .await
            .unwrap();
        finish(&mut rx).await;
        self.observed.0.lock().unwrap().last().cloned().unwrap()
    }

    async fn apply(&self) -> Result<Applied, Box<Failed>> {
        self.development
            .apply(
                &self.registry,
                Initiator::Owner { reason: None },
                &CancellationToken::new(),
            )
            .await
    }

    /// The changes to standing instructions of a registration this apply makes.
    async fn applied(&self) -> Vec<(InstructionsFile, FileChangeKind)> {
        instruction_changes(&self.apply().await.unwrap().registered().unwrap().changes)
    }

    async fn status(&self, root: &Path) -> Status {
        current_status(
            root,
            &self.development,
            &self.kernel,
            &self.store,
            &self.background,
        )
        .await
    }

    async fn rewind(&self, arguments: RewindArguments) -> Result<Rewound, Box<Failed>> {
        self.development
            .rewind(&self.registry, arguments, &CancellationToken::new())
            .await
    }

    /// Every registration, newest first.
    async fn registrations(&self) -> Vec<RegistrationDetails> {
        self.registry.history(None, 100).await.unwrap()
    }
}

fn instruction_changes(changes: &[UnitChange]) -> Vec<(InstructionsFile, FileChangeKind)> {
    changes
        .iter()
        .filter_map(|change| match change {
            UnitChange::File {
                path: IntentPath::Instructions(file),
                change,
            } => Some((file.clone(), change.clone())),
            _ => None,
        })
        .collect()
}

fn profile(name: &str) -> InstructionsFile {
    InstructionsFile::Profile(name.parse().unwrap())
}

fn path(file: InstructionsFile) -> IntentPath {
    IntentPath::Instructions(file)
}

fn read(owner: Option<&str>, profile: Option<&str>) -> Read {
    (owner.map(registered_text), profile.map(registered_text))
}

/// The next steps of the situation `kind` matches; fails unless exactly one does.
fn expect_situation(status: &Status, kind: impl Fn(&AttentionKind) -> bool) -> Steps {
    let mut matching: Vec<_> = status
        .attention()
        .into_iter()
        .filter(|item| kind(&item.kind))
        .collect();
    assert_eq!(matching.len(), 1);
    matching.remove(0).next
}

fn write(root: &Path, relative: &str, bytes: impl AsRef<[u8]>) {
    let location = root.join(relative);
    std::fs::create_dir_all(location.parent().unwrap()).unwrap();
    std::fs::write(location, bytes).unwrap();
}

/// Replace whatever is at `location` with a link whose target does not exist.
fn link_nowhere(location: &Path) {
    match std::fs::symlink_metadata(location) {
        Ok(entry) if entry.is_dir() => std::fs::remove_dir_all(location).unwrap(),
        Ok(_) => std::fs::remove_file(location).unwrap(),
        Err(_) => {}
    }
    std::os::unix::fs::symlink("missing", location).unwrap();
}

fn configuration_with(profiles: &[&str]) -> serde_json::Value {
    let mut document = configuration();
    for name in profiles {
        document["profile"][*name] = document["profile"]["default"].clone();
    }
    document
}

fn write_configuration(root: &Path, document: &serde_json::Value) {
    write(root, "config.toml", toml::to_string(document).unwrap());
}

fn rejected_for_missing_profile(failed: &Failed, name: &str) {
    assert!(matches!(failed.common(),
        Some(CommonError::Registry(RegistryError::Rejected(causes)))
        if matches!(causes.as_slice(), [Cause::InstructionsWithoutProfile { profile }]
            if profile.as_str() == name)));
    assert!(
        failed
            .next()
            .first
            .contains(&Step::Fix(FixTarget::ProfileInstructions {
                profile: name.parse().unwrap(),
            }))
    );
}

#[tokio::test]
async fn rounds_read_the_registered_instructions_until_the_home_is_registered() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "AGENTS.md", "Owner one");
    write(root.path(), "profiles/default.md", "Default one");
    let node = Node::start(root.path(), configuration()).await;
    let first = node.registrations().await.pop().unwrap();
    assert_eq!(
        instruction_changes(&first.changes),
        [
            (InstructionsFile::Owner, FileChangeKind::Text),
            (profile("default"), FileChangeKind::Text),
        ]
    );
    assert_eq!(
        node.round().await,
        read(Some("Owner one"), Some("Default one"))
    );

    write(root.path(), "AGENTS.md", "Owner two");
    assert_eq!(
        node.round().await,
        read(Some("Owner one"), Some("Default one"))
    );
    let latest = node.registrations().await[0].id.clone();
    let status = node.status(root.path()).await;
    expect_situation(&status, |kind| {
        matches!(kind, AttentionKind::Unregistered { path: at, registration }
            if *at == path(InstructionsFile::Owner) && *registration == latest)
    });
    node.stop().await;

    let node = Node::start(root.path(), configuration()).await;
    assert_eq!(
        node.round().await,
        read(Some("Owner one"), Some("Default one"))
    );
    assert_eq!(
        node.applied().await,
        [(InstructionsFile::Owner, FileChangeKind::Text)]
    );
    assert_eq!(
        node.round().await,
        read(Some("Owner two"), Some("Default one"))
    );
    node.stop().await;
}

#[tokio::test]
async fn a_new_or_removed_file_needs_registering_and_a_removal_can_be_restored() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "AGENTS.md", "Owner one");
    let node = Node::start(root.path(), configuration()).await;
    let first = node.registrations().await.pop().unwrap().id;

    write(root.path(), "profiles/default.md", "Default one");
    let new = expect_situation(
        &node.status(root.path()).await,
        |kind| matches!(kind, AttentionKind::New { path: at } if *at == path(profile("default"))),
    );
    assert_eq!(new.first, [Step::Call(CallStep::Register)]);
    assert!(new.alternative.is_none());

    std::fs::remove_file(root.path().join("AGENTS.md")).unwrap();
    let removed = expect_situation(&node.status(root.path()).await, |kind| {
        matches!(kind, AttentionKind::FileRemoved { path: at, registration }
            if *at == path(InstructionsFile::Owner) && *registration == first)
    });
    assert_eq!(removed.first, [Step::Call(CallStep::RegisterRemoval)]);
    let Some(
        [
            Step::Call(CallStep::Restore {
                registration,
                paths,
            }),
        ],
    ) = removed.alternative.as_deref()
    else {
        panic!("expected a restore, got {:?}", removed.alternative);
    };
    assert_eq!(*registration, first);
    assert_eq!(*paths, [path(InstructionsFile::Owner)]);
    assert_eq!(node.round().await, read(Some("Owner one"), None));

    node.rewind(RewindArguments {
        registration: registration.clone(),
        paths: Some(paths.clone()),
        overwrite: true,
    })
    .await
    .unwrap();
    assert_eq!(
        std::fs::read(root.path().join("AGENTS.md")).unwrap(),
        b"Owner one"
    );
    std::fs::remove_file(root.path().join("AGENTS.md")).unwrap();
    assert_eq!(
        node.applied().await,
        [
            (InstructionsFile::Owner, FileChangeKind::Removed),
            (profile("default"), FileChangeKind::Text),
        ]
    );
    assert_eq!(node.round().await, read(None, Some("Default one")));
    node.stop().await;
}

#[tokio::test]
async fn profile_instructions_need_their_profile_in_both_directions() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    let before = node.registrations().await.len();

    write(root.path(), "profiles/research.md", "Research");
    rejected_for_missing_profile(&node.apply().await.err().unwrap(), "research");
    assert_eq!(node.registrations().await.len(), before);

    write_configuration(root.path(), &configuration_with(&["research"]));
    assert_eq!(
        node.applied().await,
        [(profile("research"), FileChangeKind::Text)]
    );
    let registered = node.registrations().await.len();

    write_configuration(root.path(), &configuration());
    rejected_for_missing_profile(&node.apply().await.err().unwrap(), "research");
    assert_eq!(node.registrations().await.len(), registered);
    assert!(
        node.registry
            .view()
            .instructions
            .contains_key(&profile("research"))
    );

    std::fs::remove_file(root.path().join("profiles/research.md")).unwrap();
    assert_eq!(
        node.applied().await,
        [(profile("research"), FileChangeKind::Removed)]
    );
    assert!(node.registry.view().instructions.is_empty());
    node.stop().await;
}

#[tokio::test]
async fn files_that_cannot_be_registered_need_attention_and_fail_apply() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    let before = node.registrations().await.len();

    // Entries that are not `.md` files are no instructions.
    write(root.path(), "profiles/.DS_Store", "finder");
    write(root.path(), "profiles/notes.txt", "notes");
    let status = node.status(root.path()).await;
    assert!(status.development.instructions.is_empty());
    assert!(status.development.profiles_unreadable.is_none());
    assert!(node.apply().await.unwrap().registered().is_none());

    let misnamed = root.path().join("profiles/two words.md");
    write(root.path(), "profiles/two words.md", "Two words");
    let status = node.status(root.path()).await;
    assert_eq!(
        status.development.profiles_unreadable,
        Some(EntryError {
            path: misnamed.clone(),
            problem: EntryProblem::NotProfileName,
        })
    );
    expect_situation(
        &status,
        |kind| matches!(kind, AttentionKind::ProfilesUnreadable { error } if error.path == misnamed),
    );
    let failed = node.apply().await.err().unwrap();
    assert!(matches!(
        *failed,
        Failed::Apply {
            cause: ApplyFailure::Unusable(_),
            ..
        }
    ));
    std::fs::remove_file(&misnamed).unwrap();

    let too_long = RegisteredText::MAX_BYTES + 1;
    for (bytes, problem) in [
        (vec![0xff], EntryProblem::NotText),
        (
            vec![b'a'; too_long],
            EntryProblem::TooLong { bytes: too_long },
        ),
    ] {
        write(root.path(), "AGENTS.md", bytes);
        let status = node.status(root.path()).await;
        assert_eq!(
            status.development.instructions[&InstructionsFile::Owner].home,
            Some(HomeState::Unusable(EntryError {
                path: root.path().join("AGENTS.md"),
                problem,
            }))
        );
        expect_situation(&status, |kind| {
            matches!(kind, AttentionKind::Unusable { path: at, .. }
                if *at == path(InstructionsFile::Owner))
        });
        let failed = node.apply().await.err().unwrap();
        assert!(matches!(
            *failed,
            Failed::Apply {
                cause: ApplyFailure::Unusable(_),
                ..
            }
        ));
    }
    std::fs::remove_file(root.path().join("AGENTS.md")).unwrap();

    // Nor can a `profiles` that is no directory be listed.
    let profiles = root.path().join("profiles");
    std::fs::remove_dir_all(&profiles).unwrap();
    std::fs::write(&profiles, "not a directory").unwrap();
    let status = node.status(root.path()).await;
    expect_situation(
        &status,
        |kind| matches!(kind, AttentionKind::ProfilesUnreadable { error } if error.path == profiles),
    );
    assert!(node.apply().await.is_err());
    std::fs::remove_file(&profiles).unwrap();
    assert_eq!(node.registrations().await.len(), before);

    write(
        root.path(),
        "AGENTS.md",
        vec![b'a'; RegisteredText::MAX_BYTES],
    );
    assert_eq!(
        node.applied().await,
        [(InstructionsFile::Owner, FileChangeKind::Text)]
    );
    node.stop().await;
}

#[tokio::test]
async fn an_entry_that_leads_nowhere_stops_what_reads_it_and_is_not_taken_as_removed() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    let first = node.registrations().await.pop().unwrap().id;
    write(root.path(), "AGENTS.md", "Owner");
    write(root.path(), "profiles/default.md", "Default");
    node.apply().await.unwrap().registered().unwrap();
    let before = node.registrations().await.len();
    let registered = node.registry.view().instructions.clone();

    // A file: registering does not take it as removed, and a rewind that would remove it
    // leaves it where it is.
    let owner = root.path().join("AGENTS.md");
    link_nowhere(&owner);
    let status = node.status(root.path()).await;
    assert!(matches!(
        &status.development.instructions[&InstructionsFile::Owner].home,
        Some(HomeState::Unusable(error)) if error.path == owner
    ));
    assert!(node.apply().await.is_err());
    let stopped = node.rewind(RewindArguments {
        registration: first.clone(),
        paths: Some(vec![path(InstructionsFile::Owner)]),
        overwrite: false,
    });
    let stopped = stopped.await.err().unwrap();
    assert!(matches!(stopped.common(), Some(CommonError::Entry(error)) if error.path == owner));
    assert!(std::fs::symlink_metadata(&owner).unwrap().is_symlink());
    std::fs::remove_file(&owner).unwrap();
    write(root.path(), "AGENTS.md", "Owner");

    // A directory: what it holds is unknown, so nothing under it is registered as removed.
    let profiles = root.path().join("profiles");
    link_nowhere(&profiles);
    let status = node.status(root.path()).await;
    expect_situation(
        &status,
        |kind| matches!(kind, AttentionKind::ProfilesUnreadable { error } if error.path == profiles),
    );
    assert!(
        status.development.instructions[&profile("default")]
            .home
            .is_none()
    );
    assert!(node.apply().await.is_err());
    std::fs::remove_file(&profiles).unwrap();
    write(root.path(), "profiles/default.md", "Default");

    let plugins = root.path().join("plugins");
    link_nowhere(&plugins);
    let status = node.status(root.path()).await;
    expect_situation(
        &status,
        |kind| matches!(kind, AttentionKind::PluginsUnreadable { error } if error.path == plugins),
    );
    assert!(node.apply().await.is_err());

    assert_eq!(node.registrations().await.len(), before);
    assert_eq!(node.registry.view().instructions, registered);
    node.stop().await;
}

#[tokio::test]
async fn a_rewind_writes_instructions_back_and_keeps_unregistered_edits_unless_overwritten() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "AGENTS.md", "Owner one");
    write(root.path(), "profiles/default.md", "Default one");
    let node = Node::start(root.path(), configuration_with(&["research"])).await;
    let first = node.registrations().await.pop().unwrap().id;
    write(root.path(), "AGENTS.md", "Owner two");
    std::fs::remove_file(root.path().join("profiles/default.md")).unwrap();
    write(root.path(), "profiles/research.md", "Research two");
    assert_eq!(
        node.applied().await,
        [
            (InstructionsFile::Owner, FileChangeKind::Text),
            (profile("default"), FileChangeKind::Removed),
            (profile("research"), FileChangeKind::Text),
        ]
    );

    write(root.path(), "AGENTS.md", "Unregistered edit");
    let history = node
        .development
        .history(
            &node.registry,
            HistoryQuery::Compare {
                from: None,
                to: HistoryPoint::Home,
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    let units: Vec<_> = history
        .comparison()
        .units
        .into_iter()
        .map(|unit| unit.path)
        .collect();
    assert_eq!(units, [path(InstructionsFile::Owner)]);

    let all = RewindArguments {
        registration: first.clone(),
        paths: None,
        overwrite: false,
    };
    let refused = node.rewind(all.clone()).await.err().unwrap();
    assert!(
        matches!(&*refused, Failed::Rewind { cause: RewindFailure::Blocked { conflicts, .. }, .. }
        if matches!(conflicts.as_slice(), [conflict] if conflict.path == path(InstructionsFile::Owner)))
    );
    let held = |relative: &str| std::fs::read(root.path().join(relative)).ok();
    assert_eq!(
        held("AGENTS.md").as_deref(),
        Some(&b"Unregistered edit"[..])
    );
    assert_eq!(held("profiles/default.md"), None);
    assert_eq!(
        held("profiles/research.md").as_deref(),
        Some(&b"Research two"[..])
    );

    let named = RewindArguments {
        registration: first.clone(),
        paths: Some(vec![path(InstructionsFile::Owner)]),
        overwrite: false,
    };
    assert!(matches!(
        &*node.rewind(named).await.err().unwrap(),
        Failed::Rewind { cause: RewindFailure::Blocked { conflicts, .. }, .. }
            if matches!(conflicts.as_slice(), [conflict] if conflict.path == path(InstructionsFile::Owner))
    ));
    assert_eq!(
        held("AGENTS.md").as_deref(),
        Some(&b"Unregistered edit"[..])
    );

    node.rewind(RewindArguments {
        registration: first,
        paths: Some(vec![path(InstructionsFile::Owner)]),
        overwrite: true,
    })
    .await
    .unwrap();
    assert_eq!(held("AGENTS.md").as_deref(), Some(&b"Owner one"[..]));
    assert_eq!(
        held("profiles/research.md").as_deref(),
        Some(&b"Research two"[..])
    );

    let rewound = node.rewind(all).await.unwrap();
    assert_eq!(rewound.written, [path(profile("default"))]);
    assert_eq!(rewound.removed, [path(profile("research"))]);
    assert_eq!(held("AGENTS.md").as_deref(), Some(&b"Owner one"[..]));
    assert_eq!(
        held("profiles/default.md").as_deref(),
        Some(&b"Default one"[..])
    );
    assert_eq!(held("profiles/research.md"), None);
    node.stop().await;
}

#[tokio::test]
async fn the_owners_rollback_leaves_the_registered_instructions() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "AGENTS.md", "Owner one");
    let node = Node::start(root.path(), configuration()).await;
    let first = node.registry.view().config.registration;

    // A registration of instructions alone brings nothing a rollback restores.
    write(root.path(), "AGENTS.md", "Owner alone");
    node.apply().await.unwrap().registered().unwrap();
    assert!(matches!(
        node.registry.rollback().await,
        Err(RegistryError::NoRollbackTarget)
    ));

    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 30});
    write_configuration(root.path(), &document);
    write(root.path(), "AGENTS.md", "Owner two");
    node.apply().await.unwrap().registered().unwrap();

    node.registry.rollback().await.unwrap();
    let view = node.registry.view();
    assert_eq!(view.config.registration, first);
    assert_eq!(
        view.instructions[&InstructionsFile::Owner].content.as_str(),
        "Owner two"
    );
    assert_eq!(node.round().await, read(Some("Owner two"), None));
    node.stop().await;
}

#[tokio::test]
async fn instructions_are_admitted_against_the_registered_configuration_not_the_running_one() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    let first = node.registry.view().config.registration;
    write_configuration(root.path(), &configuration_with(&["research"]));
    write(root.path(), "profiles/research.md", "Research");
    node.apply().await.unwrap().registered().unwrap();

    // The rollback runs the first configuration again, which has no such profile; the
    // registered configuration still has it, and so the registered file still has its profile.
    node.registry.rollback().await.unwrap();
    assert_eq!(node.registry.view().config.registration, first);
    write(root.path(), "AGENTS.md", "Owner one");
    assert_eq!(
        node.applied().await,
        [(InstructionsFile::Owner, FileChangeKind::Text)]
    );
    assert!(
        node.registry
            .view()
            .instructions
            .contains_key(&profile("research"))
    );
    node.stop().await;
}
