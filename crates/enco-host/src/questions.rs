//! What the other nodes of the Space ask this node's host, and what it answers: its report, and
//! whether it can hold a tree that another node holds.
use crate::{
    following::Following,
    status,
    store::{HoldQuestion, Question, SqliteStore, TreeProfiles},
};
use enco_core::{Machine, RoamObstacle};
use enco_kernel::{Registry, RegistryError, Store};
use serde::Serialize;
use std::sync::Arc;

/// Answer the other nodes' questions to this node's host, until shutdown.
///
/// The questions are taken from `store` from now on, and each is answered from `store` and
/// `registry` as they are then; a report names `machine`, which this node runs on. One that this
/// node fails to answer is let go of, and the node that asked finds no answer.
pub fn answer_questions(
    store: Arc<SqliteStore>,
    registry: Arc<Registry>,
    machine: Machine,
) -> Following {
    let mut questions = store.questions();
    Following::start(|stop| async move {
        while let Some(Some((question, asked))) = stop.run_until_cancelled(questions.recv()).await {
            let answer = match question {
                Question::Report => status::own_report(&store, &registry, &machine)
                    .await
                    .map(|report| encoded(&report)),
                Question::Hold(question) => obstacle(&store, &registry, question)
                    .await
                    .map(|obstacle| encoded(&obstacle)),
            };
            match answer {
                Ok(answer) => asked.answer(answer),
                Err(error) => {
                    tracing::error!(%error, "a question of another node could not be answered");
                }
            }
        }
    })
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

#[expect(
    clippy::expect_used,
    reason = "an answer holds strings, numbers and sequences with string keys, which JSON always represents"
)]
fn encoded(answer: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(answer).expect("an answer serializes")
}
