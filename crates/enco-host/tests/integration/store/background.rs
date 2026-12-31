//! Where the end of a command in the background stands with the Session that left it running.
use super::*;
use crate::support::{
    background_commands, home_at, secrets,
    sides::{pipe, within},
};
use enco_host::native_tools;
use enco_kernel::CallContext;
use tokio_util::sync::CancellationToken;

/// The settlement of a call that left a command running, and the input that tells its end. When the
/// answer to the call was `lost`, the settlement does not say that a command goes on.
fn left_running(session: SessionId, lost: bool) -> (EntryBody, Event) {
    let call = CallId::new();
    let command = BackgroundCommand {
        node: NodeRef {
            id: NodeId::new(),
            name: "mac".parse().unwrap(),
        },
        line: "make".into(),
        started_at: Utc::now(),
        output_file: "make.out".into(),
    };
    let outcome = if lost {
        Settlement::Unknown {
            failure: Failure {
                code: code::INTERRUPTED.into(),
                message: "no answer came".into(),
                retryable: false,
            },
        }
    } else {
        Settlement::Ok
    };
    let settled = EntryBody::ToolCallSettled {
        call,
        result: StoredOutcome {
            outcome,
            content: String::new(),
            full: None,
            images: Vec::new(),
            outgoing: None,
            background: (!lost).then(|| command.clone()),
        },
        action: None,
    };
    let ended = BackgroundCommandEnded {
        call,
        command,
        end: BackgroundCommandEnd::Exited { code: Some(0) },
        output: String::new(),
    };
    let event = Event {
        id: EventId::of_background_command_end(call),
        session,
        source: EventSource::Enco,
        body: EventBody::BackgroundCommandEnded(ended),
        received_at: Utc::now(),
    };
    (settled, event)
}

fn halt(session: &SessionRecord) -> Event {
    Event {
        id: EventId::new(),
        session: session.id,
        source: EventSource::Cli,
        body: EventBody::Halt(Halt {
            root: session.reference(),
            by: None,
        }),
        received_at: Utc::now(),
    }
}

async fn tell(store: &FullNodeStore, event: &Event) -> Accepted {
    let accepted = store.accept(std::slice::from_ref(event), None).await;
    accepted.unwrap()[0]
}

/// Once a halt is accepted, the ends of the commands that calls before it left running are refused
/// for good, also where the answer to the call was lost or has yet to come. The end is taken of a
/// command left running after the halt, and of one whose call the Log says nothing of: a halt that
/// waits may be older than that call.
#[tokio::test]
async fn the_end_of_a_command_is_taken_once_unless_its_session_was_halted_since() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = main_session(dir.path()).await;
    let session = support::root_named(&store, "main").await;
    let main = Actor {
        store: &store,
        session: session.id,
    };
    let tell = async |event: &Event| tell(&store, event).await;
    let [ended, halted, later] = [(); 3].map(|()| left_running(session.id, false));
    let [ended_lost, halted_lost] = [(); 2].map(|()| left_running(session.id, true));
    let [unsettled, unheard] = [(); 2].map(|()| left_running(session.id, false));
    let started = EntryBody::ToolCallStarted {
        round: RoundId::new(),
        call: unsettled.1.body.background_command().unwrap(),
        tool: "shell_exec".into(),
        executor: Executor::Remote { node: store.node() },
        effect: Effect::SideEffect,
    };
    let before = vec![ended.0, halted.0, ended_lost.0, halted_lost.0, started];
    main.append(before, Vec::new()).await;
    assert_eq!(tell(&ended.1).await, Accepted::New);
    assert_eq!(tell(&ended.1).await, Accepted::Duplicate);
    assert_eq!(tell(&ended_lost.1).await, Accepted::New);

    let halt = halt(&session);
    assert_eq!(tell(&halt).await, Accepted::New);
    assert_eq!(tell(&halted.1).await, Accepted::Inactive);
    assert_eq!(tell(&halted_lost.1).await, Accepted::Inactive);
    assert_eq!(tell(&unsettled.1).await, Accepted::Inactive);
    assert_eq!(tell(&unheard.1).await, Accepted::New);
    let consumed = [ended.1.clone(), halt].map(|event| EntryBody::EventConsumed { event });
    main.append(consumed.into(), Vec::new()).await;
    assert_eq!(tell(&halted.1).await, Accepted::Inactive);
    assert_eq!(tell(&halted_lost.1).await, Accepted::Inactive);
    assert_eq!(tell(&ended.1).await, Accepted::Duplicate);

    main.append(vec![later.0], Vec::new()).await;
    assert_eq!(tell(&later.1).await, Accepted::New);
}

/// The Session gave the call up and took a halt before the call left its command running. The
/// command is stopped, though the Log and the Inbox do not change after that.
#[tokio::test]
async fn a_command_is_stopped_when_the_halt_came_before_it_was_left_running() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = main_session(dir.path()).await;
    let session = support::root_named(&store, "main").await;
    let (settled, end) = left_running(session.id, true);
    let halt = halt(&session);
    assert_eq!(tell(&store, &halt).await, Accepted::New);
    let main = Actor {
        store: &store,
        session: session.id,
    };
    let consumed = EntryBody::EventConsumed { event: halt };
    main.append(vec![settled, consumed], Vec::new()).await;

    let store = Arc::new(store);
    let node = store.node().id;
    let background = background_commands(&store, dir.path());
    let tools = native_tools(node, home_at(dir.path()), secrets(&[]), background).unwrap();
    let mut tools = tools.into_iter();
    let shell_exec = tools.find(|tool| tool.spec().name == "shell_exec").unwrap();
    let [alive, never] = ["alive", "never"].map(|name| dir.path().join(name));
    pipe(&alive);
    pipe(&never);
    let arguments =
        serde_json::json!({ "command": "exec 3> alive; read line < never", "background": true });
    let ctx = CallContext {
        session: session.reference(),
        node: None,
        working_dir: WorkingDir::new(node, dir.path().to_owned()).unwrap(),
        environment: Arc::default(),
        call: end.body.background_command().unwrap(),
        cancel: CancellationToken::new(),
        result_budget: 16 * 1024,
    };
    let left = shell_exec.call(ctx, arguments.as_object().unwrap().clone());
    let gone = within(move || std::fs::read(alive).unwrap());
    let (left, _) = tokio::join!(left, gone);
    let goes_on = matches!(
        left,
        Outcome::Ok {
            background: Some(_),
            ..
        }
    );
    assert!(goes_on, "{left:?}");
}
