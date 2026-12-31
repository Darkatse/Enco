//! What [`SessionExchange`] guarantees of the questions it answers: one that no one waits for any
//! more is let go of, and a call that the host never took is refused. And of the calls it sends: an
//! outcome counts once all its content is here.
use super::{
    HostQuestion, Kind, NextQuestion, SessionExchange, Telling, TreeProgress, calls::CallAnswer,
    wire,
};
use crate::{
    link::{Incoming, Unreached},
    sqlite::Ordered,
    store::{
        StorePaths,
        consensus::Published,
        content::{Content, Contents},
        database,
        exchange::{Exchange, GetAnswer, encode_get_answer, encoded},
        test_link::TestLink,
        tree_commits::TreeEnd,
    },
};
use enco_core::{
    CallId, ContentHash, Epoch, Home, Image, ImageFormat, NodeId, SessionId, SessionRef,
    Settlement, StoredOutcome,
};
use enco_kernel::{Refusal, RemoteCall, RemoteCallError};
use std::sync::Arc;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

/// A node with a new database whose own requests get `answers` in turn, and its content.
fn node(
    answers: Vec<Result<Vec<u8>, Unreached>>,
) -> (TempDir, Arc<SessionExchange>, Arc<Contents>) {
    let dir = tempfile::tempdir().unwrap();
    let paths = StorePaths {
        home: Home::new(dir.path().into()).unwrap(),
        db: dir.path().join("enco.db"),
        blobs: dir.path().join("blobs"),
        artifacts: dir.path().join("artifacts"),
    };
    std::fs::create_dir_all(&paths.blobs).unwrap();
    std::fs::create_dir_all(&paths.artifacts).unwrap();
    let contents = Arc::new(Contents::new(&paths));
    let mut database = database::open(&paths.db).unwrap();
    let published = Published::read(&mut database.connection).unwrap();
    let (link, _) = TestLink::answering(answers);
    let exchange = Exchange::new(link, database.node, published, Arc::clone(&contents));
    let changes = database.change_senders.clone();
    let telling = Telling::new(Ordered::new(database), changes);
    (dir, SessionExchange::new(exchange, telling), contents)
}

/// A question for trees waits until something follows one. When whoever asked waits no longer, the
/// exchange lets go of it, which frees what its link holds open for the answer.
#[tokio::test]
async fn a_question_no_one_waits_for_is_let_go_of() {
    let (_dir, sessions, _) = node(Vec::new());
    let copy = TreeEnd {
        root: SessionId::new(),
        hold: Epoch(1),
        last: None,
    };
    let question = NextQuestion {
        trees: vec![TreeProgress { copy, input: None }],
        connections: Vec::new(),
        waits: true,
    };
    let question = serde_json::to_vec(&question).unwrap();
    let question = wire::encode(Kind::Next, &question);
    let (incoming, answered) = Incoming::new(NodeId::new(), Vec::new());
    let never = CancellationToken::new();
    let answering = sessions.answer(&question, incoming, &never);
    let given_up = async { drop(answered) };
    tokio::join!(answering, given_up);
}

fn remote_call() -> RemoteCall {
    RemoteCall {
        root: SessionId::new(),
        hold: Epoch(1),
        session: SessionRef {
            id: SessionId::new(),
            name: "main".parse().unwrap(),
        },
        call: CallId::new(),
        tool: "fs_read".into(),
        arguments: serde_json::Map::new(),
    }
}

/// A call that the host never took is refused, so its sender knows that it did not run: one that
/// waited for the host as it stopped taking questions, and one that came after.
#[tokio::test]
async fn a_call_the_host_never_took_is_refused() {
    let (_dir, sessions, _) = node(Vec::new());
    let questions = sessions.host.questions();
    let hand = || {
        let (incoming, answered) = Incoming::new(NodeId::new(), Vec::new());
        let call = HostQuestion::Call(remote_call());
        sessions.host.hand(call, incoming);
        answered
    };
    let waited = hand();
    questions.close().await;
    for answered in [waited, hand()] {
        let answer = answered.await.unwrap();
        let (_dir, sender, _) = node(vec![Ok(answer)]);
        let ran = sender.call(NodeId::new(), &remote_call()).await.unwrap();
        assert_eq!(ran, Err(RemoteCallError::Refused(Refusal::NotServing)));
    }
}

/// The outcome of a call names an image that the member then gives, does not have, or can no longer
/// be asked for. Only the first is an outcome here, and this node holds the image then.
#[tokio::test]
async fn an_outcome_counts_once_its_content_is_here() {
    let bytes = b"an image";
    let content = ContentHash::of(bytes);
    let outcome = StoredOutcome {
        outcome: Settlement::Ok,
        content: "looked".into(),
        full: None,
        images: vec![Image {
            format: ImageFormat::Png,
            size: bytes.len() as u64,
            content,
        }],
        outgoing: None,
        background: None,
    };
    let lost = || Unreached::Unanswered {
        reason: "the connection was lost".into(),
    };
    let held = encode_get_answer(&GetAnswer::Held(bytes), 0);
    let not_held = encode_get_answer(&GetAnswer::NotHeld, 0);
    for (given, came) in [
        (Ok(held), true),
        (Ok(not_held), false),
        (Err(lost()), false),
    ] {
        let answer = encoded(&CallAnswer::Ok(outcome.clone()));
        let (_dir, sessions, contents) = node(vec![Ok(answer), given]);
        let ran = sessions.call(NodeId::new(), &remote_call()).await.unwrap();
        let expected = came
            .then(|| outcome.clone())
            .ok_or(RemoteCallError::NoAnswer);
        assert_eq!(ran, expected);
        let here = contents.read(Content::blob(content)).await.unwrap();
        assert_eq!(here.is_some(), came);
    }
}
