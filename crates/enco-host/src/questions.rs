//! What the other nodes ask this node's host about Sessions, and what it answers.
//!
//! They ask whether it can hold a tree that another node holds, for it to introduce itself, for it
//! to run a call, and for it to cancel the Run of a Session it holds.
use crate::{
    following::Following,
    link::Incoming,
    store::{FullNodeStore, HoldQuestion, HostQuestion, TreeProfiles, encoded},
};
use enco_kernel::{Kernel, RemoteCall};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Answer the other nodes' questions about Sessions to this node's host, side by side, until
/// shutdown.
///
/// The questions are taken from `store` from now on, and each is answered by `kernel` as it is
/// then. One that this node fails to answer is let go of, and the node that asked finds no answer.
///
/// A call runs until its tool has ended, which it is told to once no one waits for the outcome any
/// more or this node shuts down.
pub fn answer_questions(kernel: Arc<Kernel>, store: &FullNodeStore) -> Following {
    let questions = store.host_questions();
    questions.answer_each(move |question, asked, stop| {
        let kernel = kernel.clone();
        async move {
            match question {
                HostQuestion::Hold(HoldQuestion { root, profiles }) => {
                    let profiles = match profiles {
                        TreeProfiles::Told(profiles) => Some(profiles),
                        TreeProfiles::LookUp => None,
                    };
                    let obstacle = kernel.hold_obstacle(root, profiles);
                    if let Some(obstacle) = stop.run_until_cancelled(obstacle).await {
                        give(asked, obstacle.map(|obstacle| encoded(&obstacle)));
                    }
                }
                HostQuestion::Introduction => asked.answer(encoded(&kernel.introduction())),
                HostQuestion::Call(call) => run(kernel, call, asked, stop).await,
                HostQuestion::Cancel(session) => {
                    let answer = kernel.serve_cancel(session).await;
                    if let Some(answer) = answer.transpose() {
                        give(asked, answer.map(|answer| encoded(&answer)));
                    }
                }
            }
        }
    })
}

/// Give `asked` the `answer`, or let go of it when there is none.
fn give<E: std::fmt::Display>(asked: Incoming, answer: Result<Vec<u8>, E>) {
    match answer {
        Ok(answer) => asked.answer(answer),
        Err(error) => {
            tracing::error!(%error, "a question of another node could not be answered");
        }
    }
}

/// Run `call`, and give `asked` what it came to; the tool is told to end at `cancel`, and once the
/// node that asked no longer waits.
async fn run(
    kernel: Arc<Kernel>,
    call: RemoteCall,
    mut asked: Incoming,
    cancel: CancellationToken,
) {
    let mut running = std::pin::pin!(kernel.serve_call(call, cancel.clone()));
    let ran = tokio::select! {
        ran = &mut running => ran,
        () = asked.given_up() => {
            cancel.cancel();
            running.await
        }
    };
    give(asked, ran.map(|answer| encoded(&answer)));
}
