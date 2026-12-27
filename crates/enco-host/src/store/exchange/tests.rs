//! What [`Exchange`] guarantees of the requests it answers: a stalled `Submit` stalls neither
//! `Append` nor `Get`, appends are answered one at a time in arrival order, a question no one
//! waits for any more is let go of, and an answer that panics loses only itself while stopping
//! reports the panic. And of the calls it sends: an outcome counts once all its content is here.
use super::{
    CallAnswer, CommitsQuestion, Exchange, GetAnswer, HostQuestions, Question, Trees, encoded, wire,
};
use crate::{
    link::{Incoming, Link, LinkState, Unlinked, Unreached},
    membership::Applicant,
    sqlite::Ordered,
    store::{
        KnownNodes, StorePaths,
        content::{Content, Contents},
        database,
        tree_commits::CopyEnd,
    },
};
use async_trait::async_trait;
use enco_core::{
    CallId, ContentHash, Epoch, Home, Image, ImageFormat, Member, NodeId, SessionId, SessionRef,
    Settlement, StoredOutcome,
};
use enco_kernel::{ContentKind, Refusal, RemoteCall, RemoteCallError};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::sync::{Notify, mpsc, watch};

/// A link whose requests from the members come over a channel, and whose own get `answers` in
/// turn.
struct ChannelLink {
    incoming: tokio::sync::Mutex<mpsc::UnboundedReceiver<Incoming>>,
    answers: Mutex<Vec<Result<Vec<u8>, Unreached>>>,
}

#[async_trait]
impl Link for ChannelLink {
    async fn request(&self, _member: NodeId, _request: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        self.answers.lock().unwrap().remove(0)
    }

    async fn incoming(&self) -> Option<Incoming> {
        self.incoming.lock().await.recv().await
    }

    async fn applicant(&self) -> Option<Applicant> {
        None
    }

    async fn removed(&self) {
        std::future::pending().await
    }

    fn states(&self) -> BTreeMap<NodeId, LinkState> {
        BTreeMap::new()
    }

    fn relays(&self) -> BTreeMap<NodeId, crate::link::RelayState> {
        Unlinked.relays()
    }

    fn unserved(&self, own: &Member) -> crate::link::Unserved {
        Unlinked.unserved(own)
    }

    fn relay_pass(
        &self,
        expires_at: enco_core::DateTime<enco_core::Utc>,
    ) -> crate::membership::RelayPass {
        Unlinked.relay_pass(expires_at)
    }

    async fn relay_record(
        &self,
        url: enco_core::RelayUrl,
        current: Option<&enco_core::Relay>,
    ) -> Result<enco_core::Relay, crate::link::RelayCertError> {
        Unlinked.relay_record(url, current).await
    }
}

/// This node's content, kept under `dir`.
fn contents(dir: &Path) -> Arc<Contents> {
    let paths = StorePaths {
        home: Home::new(dir.into()).unwrap(),
        db: dir.join("enco.db"),
        blobs: dir.join("blobs"),
        artifacts: dir.join("artifacts"),
    };
    std::fs::create_dir_all(&paths.blobs).unwrap();
    std::fs::create_dir_all(&paths.artifacts).unwrap();
    Arc::new(Contents::new(&paths))
}

/// An exchange that answers from `contents`, and from a new database beside them in `dir`, the
/// requests sent on the channel it returns.
async fn over_channel(
    dir: &Path,
    contents: Arc<Contents>,
) -> (Arc<Exchange>, mpsc::UnboundedSender<Incoming>) {
    over_link(dir, contents, Vec::new()).await
}

/// As [`over_channel`], whose own requests get `answers` in turn.
async fn over_link(
    dir: &Path,
    contents: Arc<Contents>,
    answers: Vec<Result<Vec<u8>, Unreached>>,
) -> (Arc<Exchange>, mpsc::UnboundedSender<Incoming>) {
    let (requests, incoming) = mpsc::unbounded_channel();
    let link = Arc::new(ChannelLink {
        incoming: tokio::sync::Mutex::new(incoming),
        answers: Mutex::new(answers),
    });
    let (_, nodes) = watch::channel(Arc::<KnownNodes>::default());
    let database = database::open(&dir.join("enco.db")).unwrap();
    let node = database.node;
    let trees = Trees::over(&Ordered::new(database)).await.unwrap();
    (Exchange::new(link, node, nodes, contents, trees), requests)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stalled_submit_does_not_block_get_or_fifo_appends() {
    let dir = tempfile::tempdir().unwrap();
    let contents = contents(dir.path());
    let blob_bytes = b"stored payload";
    let blob_hash = contents.put(ContentKind::Blob, blob_bytes).await.unwrap();
    let (exchange, tx) = over_channel(dir.path(), contents).await;

    let submit_entered = Arc::new(Notify::new());
    let release_submit = Arc::new(Notify::new());
    let append1_entered = Arc::new(Notify::new());
    let release_append1 = Arc::new(Notify::new());
    let append_trace = Arc::new(Mutex::new(Vec::<u8>::new()));

    let on_append = {
        let append1_entered = Arc::clone(&append1_entered);
        let release_append1 = Arc::clone(&release_append1);
        let append_trace = Arc::clone(&append_trace);
        move |body: Vec<u8>| {
            let append1_entered = Arc::clone(&append1_entered);
            let release_append1 = Arc::clone(&release_append1);
            let append_trace = Arc::clone(&append_trace);
            async move {
                let id = body[0];
                append_trace.lock().unwrap().push(id);
                if id == 1 {
                    append1_entered.notify_one();
                    release_append1.notified().await;
                }
                append_trace.lock().unwrap().push(id + 10);
                Some(vec![id])
            }
        }
    };
    let on_submit = {
        let submit_entered = Arc::clone(&submit_entered);
        let release_submit = Arc::clone(&release_submit);
        move |body: Vec<u8>| {
            let submit_entered = Arc::clone(&submit_entered);
            let release_submit = Arc::clone(&release_submit);
            async move {
                submit_entered.notify_one();
                release_submit.notified().await;
                Some(body)
            }
        }
    };

    let serving = exchange.serve(on_append, on_submit, async {});

    // 1. Send a Submit that stalls inside its handler.
    let (submit_req, submit_ans) = Incoming::new(NodeId::new(), wire::encode_submit(b"cmd"));
    tx.send(submit_req).unwrap();
    submit_entered.notified().await;

    // 2. While Submit is stalled, send three Appends in arrival order. The first pauses briefly
    //    on a Notify so we prove the second and third wait in FIFO order without interleaving.
    let (a1, a1_ans) = Incoming::new(NodeId::new(), wire::encode_append(&[1]));
    let (a2, a2_ans) = Incoming::new(NodeId::new(), wire::encode_append(&[2]));
    let (a3, a3_ans) = Incoming::new(NodeId::new(), wire::encode_append(&[3]));
    tx.send(a1).unwrap();
    append1_entered.notified().await;
    tx.send(a2).unwrap();
    tx.send(a3).unwrap();

    // 3. While both Submit and Append(1) are stalled, a Get request still completes immediately.
    let (get_req, get_ans) =
        Incoming::new(NodeId::new(), wire::encode_get(Content::blob(blob_hash), 0));
    tx.send(get_req).unwrap();
    let get_reply = get_ans.await.unwrap();
    let whole = wire::Segment {
        length: blob_bytes.len() as u64,
        bytes: blob_bytes,
    };
    assert_eq!(
        wire::decode_get_answer(&get_reply).unwrap(),
        wire::GetAnswer::Held(whole)
    );

    // 4. Release Append(1): all three Appends complete in strict sequential FIFO order,
    //    even while Submit remains stalled.
    release_append1.notify_one();
    assert_eq!(a1_ans.await.unwrap(), vec![1]);
    assert_eq!(a2_ans.await.unwrap(), vec![2]);
    assert_eq!(a3_ans.await.unwrap(), vec![3]);
    assert_eq!(*append_trace.lock().unwrap(), vec![1, 11, 2, 12, 3, 13]);

    // 5. Release Submit and shut down cleanly.
    release_submit.notify_one();
    assert_eq!(submit_ans.await.unwrap(), b"cmd");
    serving.stop().await.unwrap();
}

/// A request that `request` lays out whose answer panics, then one that is answered.
async fn panics_then_answers(request: fn(&[u8]) -> Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let (exchange, requests) = over_channel(dir.path(), contents(dir.path())).await;
    let answering = |body: Vec<u8>| async move {
        if body == b"panic" {
            panic!("the answer panics");
        }
        Some(body)
    };
    let serving = exchange.serve(answering, answering, async {});
    let (panicking, unanswered) = Incoming::new(NodeId::new(), request(b"panic"));
    let (next, answered) = Incoming::new(NodeId::new(), request(b"next"));
    requests.send(panicking).unwrap();
    requests.send(next).unwrap();
    assert!(unanswered.await.is_err());
    assert_eq!(answered.await.unwrap(), b"next");
    assert!(serving.stop().await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_panicking_answer_loses_only_itself_and_stopping_reports_it() {
    panics_then_answers(wire::encode_append).await;
    panics_then_answers(wire::encode_submit).await;
}

/// A question for commits waits until some tree has one. When whoever asked waits no longer, the
/// exchange lets go of it, which frees what its link holds open for the answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_question_no_one_waits_for_is_let_go_of() {
    let dir = tempfile::tempdir().unwrap();
    let (exchange, requests) = over_channel(dir.path(), contents(dir.path())).await;
    let serving = exchange.serve(async |_| None, async |_| None, async {});
    let copy = CopyEnd {
        root: SessionId::new(),
        hold: Epoch(1),
        last: None,
    };
    let question = CommitsQuestion {
        copies: vec![copy],
        waits: true,
    };
    let question = serde_json::to_vec(&question).unwrap();
    let answers = || Arc::strong_count(&exchange);
    let idle = answers();
    let (question, answer) = Incoming::new(NodeId::new(), wire::encode_commits(&question));
    requests.send(question).unwrap();
    while answers() == idle {
        tokio::task::yield_now().await;
    }
    drop(answer);
    while answers() > idle {
        tokio::task::yield_now().await;
    }
    serving.stop().await.unwrap();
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
    let host = HostQuestions::default();
    let questions = host.take();
    let hand = || {
        let (incoming, answered) = Incoming::new(NodeId::new(), Vec::new());
        host.hand(Question::Call(remote_call()), incoming);
        answered
    };
    let waited = hand();
    questions.close().await;
    let refused = encoded(&CallAnswer::Err(Refusal::NotServing));
    for answered in [waited, hand()] {
        assert_eq!(answered.await.unwrap(), refused);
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
    };
    let call = remote_call();
    let lost = || Unreached::Unanswered {
        reason: "the connection was lost".into(),
    };
    let held = wire::encode_get_answer(&GetAnswer::Held(bytes), 0);
    let not_held = wire::encode_get_answer(&GetAnswer::NotHeld, 0);
    for (given, came) in [
        (Ok(held), true),
        (Ok(not_held), false),
        (Err(lost()), false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let contents = contents(dir.path());
        let answer = encoded(&CallAnswer::Ok(outcome.clone()));
        let answers = vec![Ok(answer), given];
        let (exchange, _) = over_link(dir.path(), contents.clone(), answers).await;
        let ran = exchange.call(NodeId::new(), &call).await.unwrap();
        let expected = came
            .then(|| outcome.clone())
            .ok_or(RemoteCallError::NoAnswer);
        assert_eq!(ran, expected);
        let here = contents.read(Content::blob(content)).await.unwrap();
        assert_eq!(here.is_some(), came);
    }
}
