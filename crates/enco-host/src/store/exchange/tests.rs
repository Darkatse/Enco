//! What [`Exchange`] guarantees of the requests it answers: a stalled question to the replica
//! stalls neither `Append` nor `Get`, appends are answered one at a time in arrival order, and an
//! answer that panics loses only itself while stopping reports the panic.
use super::{Exchange, wire};
use crate::{
    link::Incoming,
    store::{
        StorePaths,
        consensus::Published,
        content::{Content, Contents},
        database,
        test_link::TestLink,
    },
};
use enco_core::{Home, NodeId};
use enco_kernel::ContentKind;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::sync::{Notify, mpsc};

/// The exchange of a node whose new store is under `dir`, and its content; it answers the requests
/// sent on the channel this returns.
fn over_channel(
    dir: &Path,
) -> (
    Arc<Exchange>,
    Arc<Contents>,
    mpsc::UnboundedSender<Incoming>,
) {
    let paths = StorePaths {
        home: Home::new(dir.into()).unwrap(),
        db: dir.join("enco.db"),
        blobs: dir.join("blobs"),
        artifacts: dir.join("artifacts"),
    };
    std::fs::create_dir_all(&paths.blobs).unwrap();
    std::fs::create_dir_all(&paths.artifacts).unwrap();
    let contents = Arc::new(Contents::new(&paths));
    let mut database = database::open(&paths.db).unwrap();
    let published = Published::read(&mut database.connection).unwrap();
    let (link, requests) = TestLink::answering(Vec::new());
    let exchange = Exchange::new(link, database.node, published, Arc::clone(&contents));
    (exchange, contents, requests)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stalled_question_blocks_neither_a_get_nor_the_appends_in_their_order() {
    let dir = tempfile::tempdir().unwrap();
    let (exchange, contents, tx) = over_channel(dir.path());
    let blob_bytes = b"stored payload";
    let blob_hash = contents.put(ContentKind::Blob, blob_bytes).await.unwrap();

    let question_entered = Arc::new(Notify::new());
    let release_question = Arc::new(Notify::new());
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
    let on_question = {
        let question_entered = Arc::clone(&question_entered);
        let release_question = Arc::clone(&release_question);
        move |body: Vec<u8>| {
            let question_entered = Arc::clone(&question_entered);
            let release_question = Arc::clone(&release_question);
            async move {
                question_entered.notify_one();
                release_question.notified().await;
                Some(body)
            }
        }
    };

    let serving = exchange.serve(on_append, on_question, async {});

    // 1. Send a question that stalls inside its handler.
    let (question, question_answered) = Incoming::new(NodeId::new(), wire::encode_replica(b"cmd"));
    tx.send(question).unwrap();
    question_entered.notified().await;

    // 2. While the question is stalled, send three Appends in arrival order. The first pauses
    //    briefly on a Notify so we prove the second and third wait in FIFO order without
    //    interleaving.
    let (a1, a1_ans) = Incoming::new(NodeId::new(), wire::encode_append(&[1]));
    let (a2, a2_ans) = Incoming::new(NodeId::new(), wire::encode_append(&[2]));
    let (a3, a3_ans) = Incoming::new(NodeId::new(), wire::encode_append(&[3]));
    tx.send(a1).unwrap();
    append1_entered.notified().await;
    tx.send(a2).unwrap();
    tx.send(a3).unwrap();

    // 3. While both the question and Append(1) are stalled, a Get request still completes
    //    immediately.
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
    //    even while the question remains stalled.
    release_append1.notify_one();
    assert_eq!(a1_ans.await.unwrap(), vec![1]);
    assert_eq!(a2_ans.await.unwrap(), vec![2]);
    assert_eq!(a3_ans.await.unwrap(), vec![3]);
    assert_eq!(*append_trace.lock().unwrap(), vec![1, 11, 2, 12, 3, 13]);

    // 5. Release the question and shut down cleanly.
    release_question.notify_one();
    assert_eq!(question_answered.await.unwrap(), b"cmd");
    serving.stop().await.unwrap();
}

/// A request that `request` lays out whose answer panics, then one that is answered.
async fn panics_then_answers(request: fn(&[u8]) -> Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let (exchange, _, requests) = over_channel(dir.path());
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
    panics_then_answers(wire::encode_replica).await;
}
