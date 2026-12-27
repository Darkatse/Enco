//! What the other nodes of the Space ask this node's host, and what it answers.
//!
//! They ask for its report, whether it can hold a tree that another node holds, for it to introduce
//! itself, and for it to run a call.
use crate::{
    answers::Answers,
    following::Following,
    link::Incoming,
    status,
    store::{HoldQuestion, Question, SqliteStore, TreeProfiles, encoded},
};
use enco_core::{Machine, RoamObstacle};
use enco_kernel::{Kernel, Registry, RegistryError, RemoteCall, Store};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Answer the other nodes' questions to this node's host, side by side, until shutdown.
///
/// The questions are taken from `store` from now on, and each is answered from `store` and `kernel`
/// as they are then; a report names `machine`, which this node runs on. One that this node fails to
/// answer is let go of, and the node that asked finds no answer.
///
/// A call runs until its tool has ended, which it is told to once no one waits for the outcome any
/// more or this node shuts down.
pub fn answer_questions(
    kernel: Arc<Kernel>,
    store: Arc<SqliteStore>,
    machine: Machine,
) -> Following {
    let mut questions = store.questions();
    let machine = Arc::new(machine);
    Following::start(|stop| async move {
        let mut answers = Answers::default();
        loop {
            let (question, asked) = tokio::select! {
                biased;
                () = stop.cancelled() => break,
                Some(()) = answers.ended() => continue,
                asking = questions.next() => match asking {
                    Some(asking) => asking,
                    None => break,
                },
            };
            let (kernel, store) = (kernel.clone(), store.clone());
            match question {
                Question::Report => {
                    let machine = machine.clone();
                    let answer = async move {
                        let report = status::own_report(&store, kernel.registry(), &machine).await;
                        give(asked, report.map(|report| encoded(&report)));
                    };
                    answers.spawn_until(&stop, answer);
                }
                Question::Hold(question) => {
                    let answer = async move {
                        let obstacle = obstacle(&store, kernel.registry(), question).await;
                        give(asked, obstacle.map(|obstacle| encoded(&obstacle)));
                    };
                    answers.spawn_until(&stop, answer);
                }
                Question::Introduction => asked.answer(encoded(&kernel.introduction())),
                Question::Call(call) => answers.spawn(run(kernel, call, asked, stop.child_token())),
            }
        }
        questions.close().await;
        answers.finish().await;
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

/// What keeps this node from holding the tree of `question`; none when nothing does.
async fn obstacle(
    store: &SqliteStore,
    registry: &Registry,
    HoldQuestion { root, profiles }: HoldQuestion,
) -> Result<Option<RoamObstacle>, RegistryError> {
    let elsewhere = store.elsewhere(root).await?;
    if elsewhere.is_some_and(|elsewhere| elsewhere.copy.stopped.is_some()) {
        return Ok(Some(RoamObstacle::CopyStopped));
    }
    let profiles = match profiles {
        TreeProfiles::Told(profiles) => profiles,
        TreeProfiles::LookUp => store.profiles_in_tree(root).await?,
    };
    let view = registry.view();
    let mut unusable = profiles
        .into_iter()
        .filter(|(profile, _)| !view.can_reply(profile));
    Ok(unusable
        .next()
        .map(|(profile, session)| RoamObstacle::NoReplyModel { session, profile }))
}
