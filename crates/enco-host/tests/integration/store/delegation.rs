//! Atomic delegation rejection and archive behavior through the persistence port.
use super::*;
use enco_kernel::{CommitRejection, SessionDeliveryKind};

fn outgoing(session: SessionId) -> Event {
    Event {
        id: EventId::new(),
        session,
        source: EventSource::Parent,
        body: EventBody::SessionMessage(Outgoing {
            text: "task".into(),
            file: None,
        }),
        received_at: Utc::now(),
    }
}

/// The record a parent writes when it creates its `research` child.
fn creation(parent: &SessionRecord) -> Creation {
    Creation {
        id: SessionId::new(),
        name: parent.name.child("research").unwrap(),
        parent: Some(parent.reference()),
        created_at: Utc::now(),
        binding: parent.binding,
        profile: parent.profile.clone(),
        working_dir: parent.working_dir.clone(),
    }
}

/// The settled delegation that creates `child` and hands it `task`.
fn created(child: Creation, task: &Event) -> EntryBody {
    EntryBody::ToolCallSettled {
        call: CallId::new(),
        result: StoredOutcome {
            outcome: Settlement::Ok,
            content: "delegated".into(),
            full: None,
            images: vec![],
            outgoing: None,
            background: None,
        },
        action: Some(CallAction::Delegated(Delegated {
            target: DelegationTarget::Created(child),
            event: task.id,
        })),
    }
}

/// The Sessions that the archive of `top` took, `top` first.
async fn archived(store: &FullNodeStore, top: SessionId) -> Vec<SessionId> {
    let taken = store.halted(top, EventId::archive_halt(top)).await.unwrap();
    taken.into_iter().map(|session| session.id).collect()
}

/// Commits the sender consuming `input`, then `facts`, and handing `delivery` on.
async fn append(
    store: &FullNodeStore,
    sender: SessionId,
    input: &Event,
    facts: Vec<EntryBody>,
    delivery: SessionDelivery,
) -> CommitOutcome {
    store
        .accept(std::slice::from_ref(input), None)
        .await
        .unwrap();
    let mut bodies = vec![EntryBody::EventConsumed {
        event: input.clone(),
    }];
    bodies.extend(facts);
    Actor {
        store,
        session: sender,
    }
    .try_append(bodies, vec![delivery])
    .await
    .unwrap()
}

/// The delivery of a parent's delegation to its child.
fn delegation(task: Event) -> SessionDelivery {
    SessionDelivery {
        event: task,
        kind: SessionDeliveryKind::Delegation {
            profile: None,
            working_dir: None,
        },
    }
}

async fn create_child(
    store: &FullNodeStore,
    parent: &SessionRecord,
    input: &Event,
) -> SessionRecord {
    let child = creation(parent);
    let id = child.id;
    let task = outgoing(id);
    let given = task.id;
    let committed = append(
        store,
        parent.id,
        input,
        vec![created(child, &task)],
        delegation(task),
    )
    .await;
    assert!(matches!(committed, CommitOutcome::Committed));
    let taken = store.pending(id).await.unwrap();
    assert!(taken.iter().map(|event| event.id).eq([given]));
    store.session(id).await.unwrap().unwrap()
}

#[tokio::test]
async fn child_creation_and_profile_assertions_are_atomic_with_the_senders_facts() {
    let dir = tempfile::tempdir().unwrap();
    let (store, input) = main_session(dir.path()).await;
    let parent = store.session(input.session).await.unwrap().unwrap();
    let child = create_child(&store, &parent, &input).await;
    assert_eq!(
        child.parent,
        Some(SessionRef {
            id: parent.id,
            name: parent.name.clone()
        })
    );
    let retry = Event {
        id: EventId::new(),
        ..input.clone()
    };
    let rejected = append(
        &store,
        parent.id,
        &retry,
        vec![],
        SessionDelivery {
            event: outgoing(child.id),
            kind: SessionDeliveryKind::Delegation {
                profile: Some("other".parse().unwrap()),
                working_dir: None,
            },
        },
    )
    .await;
    assert!(matches!(
        rejected,
        CommitOutcome::Rejected(CommitRejection::ExistsWithProfile(_))
    ));
    assert_eq!(
        store.pending(parent.id).await.unwrap(),
        std::slice::from_ref(&retry)
    );
    assert_eq!(store.log(parent.id, None).await.unwrap().len(), 2);
    assert_eq!(store.pending(child.id).await.unwrap().len(), 1);
    let other_dir = WorkingDir::new(parent.working_dir.node, dir.path().join("other")).unwrap();
    let rejected = append(
        &store,
        parent.id,
        &retry,
        vec![],
        SessionDelivery {
            event: outgoing(child.id),
            kind: SessionDeliveryKind::Delegation {
                profile: None,
                working_dir: Some(other_dir),
            },
        },
    )
    .await;
    assert!(matches!(
        rejected,
        CommitOutcome::Rejected(CommitRejection::ExistsWithWorkingDir(_))
    ));
    assert_eq!(support::records_here(&store).await.len(), 2);
}

#[tokio::test]
async fn pending_halts_reject_tools_but_keep_boundary_facts_without_delivering() {
    let dir = tempfile::tempdir().unwrap();
    let (store, input) = main_session(dir.path()).await;
    let parent = store.session(input.session).await.unwrap().unwrap();
    let child = create_child(&store, &parent, &input).await;
    let halt = support::halt_of(child.reference());
    let halted = store.accept(&[halt], None).await.unwrap();
    assert_eq!(halted, [Accepted::New]);
    let pending = store.pending(child.id).await.unwrap();
    let first = pending[0].clone();
    // Consumption before the delivery check must also roll back on tool rejection.
    let rejected = append(
        &store,
        child.id,
        &first,
        vec![],
        SessionDelivery {
            event: outgoing(parent.id),
            kind: SessionDeliveryKind::Message,
        },
    )
    .await;
    assert!(matches!(
        rejected,
        CommitOutcome::Rejected(CommitRejection::Halted)
    ));
    assert_eq!(store.pending(child.id).await.unwrap(), pending);
    assert!(store.log(child.id, None).await.unwrap().is_empty());
    let new = creation(&child);
    let task = outgoing(new.id);
    let rejected = append(
        &store,
        child.id,
        &first,
        vec![created(new, &task)],
        delegation(task),
    )
    .await;
    assert!(matches!(
        rejected,
        CommitOutcome::Rejected(CommitRejection::Halted)
    ));
    let committed = append(
        &store,
        child.id,
        &first,
        vec![],
        SessionDelivery {
            event: outgoing(parent.id),
            kind: SessionDeliveryKind::Boundary,
        },
    )
    .await;
    assert!(matches!(committed, CommitOutcome::Committed));
    assert!(store.pending(parent.id).await.unwrap().is_empty());
    assert_eq!(store.log(child.id, None).await.unwrap().len(), 1);
}

#[tokio::test]
async fn archive_atomically_halts_the_active_subtree_and_releases_names() {
    let dir = tempfile::tempdir().unwrap();
    let (store, input) = main_session(dir.path()).await;
    let parent = store.session(input.session).await.unwrap().unwrap();
    let child = create_child(&store, &parent, &input).await;
    let at = Utc::now();
    let halt = Halt {
        root: parent.reference(),
        by: None,
    };
    store.archive(parent.id, None, at).await.unwrap().unwrap();
    let ids = archived(&store, parent.id).await;
    assert_eq!(ids, [parent.id, child.id]);
    for id in ids {
        let record = store.session(id).await.unwrap().unwrap();
        assert_eq!(record.archived_at, Some(at));
        let pending = store.pending(id).await.unwrap();
        let event = pending.last().unwrap();
        assert_eq!(event.body, EventBody::Halt(halt.clone()));
        assert_eq!(event.received_at, at);
        assert_eq!(
            event.source,
            if id == parent.id {
                EventSource::ControlPlane
            } else {
                EventSource::Parent
            }
        );
        assert_eq!(
            store.accept(&[outgoing(id)], None).await.unwrap(),
            [Accepted::Archived]
        );
        assert_eq!(store.pending(id).await.unwrap(), pending);
    }
    assert!(store.session_by_name(&parent.name).await.unwrap().is_none());
    let replacement = support::root_named(&store, parent.name.as_str()).await;
    assert_ne!(replacement.id, parent.id);
    assert_eq!(replacement.parent, None);
    // The archived child's name is free for the new root's child at once.
    let task = Event {
        session: replacement.id,
        id: EventId::new(),
        ..input.clone()
    };
    let new_child = create_child(&store, &replacement, &task).await;
    assert_eq!(new_child.name, child.name);
    assert_ne!(new_child.id, child.id);
    // Archived again, it takes nothing: neither itself nor what has its names now.
    let again = store.archive(parent.id, None, at).await.unwrap();
    assert_eq!(
        again,
        Err(enco_kernel::SessionArchived::here(parent.reference()))
    );
    support::close(store).await;
    let store = support::open_store(dir.path()).await;
    assert_eq!(
        store
            .session_by_name(&parent.name)
            .await
            .unwrap()
            .unwrap()
            .id,
        replacement.id
    );
    assert_eq!(
        store
            .session(child.id)
            .await
            .unwrap()
            .unwrap()
            .parent
            .unwrap()
            .id,
        parent.id
    );
}

#[tokio::test]
async fn a_roots_archive_takes_nothing_an_earlier_archive_took() {
    let dir = tempfile::tempdir().unwrap();
    let (store, input) = main_session(dir.path()).await;
    let root = store.session(input.session).await.unwrap().unwrap();
    let child = create_child(&store, &root, &input).await;
    let at = Utc::now();
    store.archive(child.id, None, at).await.unwrap().unwrap();
    assert_eq!(archived(&store, child.id).await, [child.id]);
    let halted = store.pending(child.id).await.unwrap();
    store.archive(root.id, None, at).await.unwrap().unwrap();
    assert_eq!(archived(&store, root.id).await, [root.id]);
    // The child was archived already, so the root's archive brings it no second halt.
    assert_eq!(store.pending(child.id).await.unwrap(), halted);
}

#[tokio::test]
async fn halting_or_archiving_a_session_that_does_not_exist_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = main_session(dir.path()).await;
    let missing = SessionId::new();
    let halt = support::halt_of(SessionRef {
        id: missing,
        name: "missing".parse().unwrap(),
    });
    let halted = store.accept(&[halt], None).await;
    assert!(matches!(halted, Err(StoreError::UnknownSession(id)) if id == missing));
    let archived = store.archive(missing, None, Utc::now()).await;
    assert!(matches!(
        archived,
        Err(enco_kernel::SubmitError::Store(StoreError::UnknownSession(id))) if id == missing
    ));
}

#[tokio::test]
async fn an_archived_parent_cannot_take_back_a_child_name_its_archive_released() {
    let dir = tempfile::tempdir().unwrap();
    let (store, input) = main_session(dir.path()).await;
    let parent = store.session(input.session).await.unwrap().unwrap();
    let at = Utc::now();
    store.archive(parent.id, None, at).await.unwrap().unwrap();
    let replacement = support::root_named(&store, parent.name.as_str()).await;
    let task = Event {
        session: replacement.id,
        id: EventId::new(),
        ..input
    };
    let child = create_child(&store, &replacement, &task).await;
    // The archived parent's actor can still settle a delegation it resolved before the archive;
    // its halt rejects the settlement before the released name is touched.
    let stale = creation(&parent);
    assert_eq!(stale.name, child.name);
    let message = outgoing(stale.id);
    let rejected = Actor {
        store: &store,
        session: parent.id,
    }
    .try_append(vec![created(stale, &message)], vec![delegation(message)])
    .await
    .unwrap();
    assert!(matches!(
        rejected,
        CommitOutcome::Rejected(CommitRejection::Halted)
    ));
    assert!(store.log(parent.id, None).await.unwrap().is_empty());
    let named = store.session_by_name(&child.name).await.unwrap().unwrap();
    assert_eq!(named.id, child.id);
}

#[tokio::test]
async fn archived_sessions_list_no_schedules_and_take_no_reminders() {
    let dir = tempfile::tempdir().unwrap();
    let (store, input) = main_session(dir.path()).await;
    let session = store.session(input.session).await.unwrap().unwrap();
    let main = Actor {
        store: &store,
        session: session.id,
    };
    let at = Utc::now();
    let schedule = main
        .create_schedule(ScheduleRule::Once {
            at: at + chrono::Duration::hours(1),
        })
        .await;
    let recorded = store.log(session.id, None).await.unwrap();
    store.archive(session.id, None, at).await.unwrap().unwrap();
    assert!(store.schedules(None).await.unwrap().is_empty());
    let reminder = Event {
        id: EventId::reminder(schedule, at + chrono::Duration::hours(1)),
        body: EventBody::Reminder {
            schedule,
            due_at: at + chrono::Duration::hours(1),
            skipped: 0,
            text: "briefing".into(),
        },
        source: EventSource::Scheduler,
        ..input
    };
    assert_eq!(
        store
            .accept(std::slice::from_ref(&reminder), None)
            .await
            .unwrap(),
        [Accepted::Archived]
    );
    // The Session's own facts are as they were.
    assert_eq!(store.log(session.id, None).await.unwrap(), recorded);
}
