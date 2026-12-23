use super::{selection::Combination, *};
use std::{collections::HashMap, path::PathBuf};

/// What the service reported for the previous plan, and the combination whose tokenizer counted
/// it; another model counts the same request differently.
pub(super) struct Measured {
    pub usage: Usage,
    pub combination: Combination,
}

/// The standing instructions one Round reads, from those registered when it started.
pub(super) struct StandingInstructions {
    pub owner: Option<String>,
    pub profile: Option<String>,
    pub node: Option<String>,
}

impl StandingInstructions {
    /// The registered instructions `view` holds for a Round of `profile`.
    ///
    /// Safe mode reads none; `owner` says whether the Round reads the owner's context, which
    /// the owner's and the node's instructions take and the profile's do not.
    pub fn of(view: &View, profile: &ProfileName, safe_mode: bool, owner: bool) -> Self {
        let registered = |file: InstructionsFile| {
            let read = view.instructions.get(&file)?;
            Some(read.content.as_str().to_owned())
        };
        let node = || Some(view.node.instructions.as_ref()?.as_str().to_owned());
        Self {
            owner: owner.then(|| registered(InstructionsFile::Owner)).flatten(),
            profile: (!safe_mode)
                .then(|| registered(InstructionsFile::Profile(profile.clone())))
                .flatten(),
            node: owner.then(node).flatten(),
        }
    }
}

/// Facts gathered once per Round; a later composition changes only its targets and Transcript.
pub(super) struct Gathered {
    pub memories: Vec<Memory>,
    pub omitted: Vec<Omission>,
    pub previous_plan: Option<ContextPlan>,
    pub measured: Option<Measured>,
    pub compaction_requested: bool,
    pub transcript: Transcript,
    pub blob_paths: HashMap<ContentHash, PathBuf>,
}

impl SessionActor {
    /// Gather the Round's facts; `owner` says whether it reads the owner's context.
    pub(super) async fn gather(
        &self,
        snapshot: &Snapshot,
        owner: bool,
        token: &CancellationToken,
    ) -> Result<Gathered, RoundError> {
        // A Round reads its history from the conversation as it now stands, not the whole Log.
        let conversation = crate::transcript::conversation(self.tail.entries());
        let query = ContextQuery {
            session: self.session.clone(),
            latest_event: crate::transcript::latest_input(&conversation)
                .map(|(_, event)| event.clone()),
            new_input: crate::transcript::new_input(&conversation),
            cancel: token.child_token(),
        };
        let offered = if owner {
            contribute(snapshot.memories.as_ref(), &query, token).await?
        } else {
            OfferedMemories::default()
        };
        let mut omitted = offered.omitted;
        let (previous_plan, measured) = self.previous_plan(&conversation, &mut omitted).await?;
        let (transcript, blob_paths, compaction_requested) = self.transcript();
        Ok(Gathered {
            memories: offered.memories,
            omitted,
            previous_plan,
            measured,
            compaction_requested,
            transcript,
            blob_paths,
        })
    }

    /// The conversation's transcript, where each blob it refers to is stored, and whether it
    /// carries the owner's compaction request; a compaction changes all three.
    pub(super) fn transcript(&self) -> (Transcript, HashMap<ContentHash, PathBuf>, bool) {
        let conversation = crate::transcript::conversation(self.tail.entries());
        let transcript = crate::transcript::project(&conversation);
        let blob_paths = transcript
            .items
            .iter()
            .flat_map(|item| {
                let images = item.message.parts.iter().filter_map(|part| match part {
                    Part::Image(image) => Some(image.content),
                    _ => None,
                });
                images.chain(item.event.iter().flat_map(Event::blobs))
            })
            .map(|content| (content, self.deps.store.blob_path(&content)))
            .collect();
        let requested = crate::transcript::compaction_requested(&conversation, &[]);
        (transcript, blob_paths, requested)
    }

    async fn previous_plan(
        &self,
        conversation: &[&Entry],
        omitted: &mut Vec<Omission>,
    ) -> Result<(Option<ContextPlan>, Option<Measured>), RoundError> {
        let Some(last) = crate::transcript::last_reply(conversation) else {
            return Ok((None, None));
        };
        match self.deps.store.plan(last.plan).await {
            Ok(plan) => Ok((
                Some(plan),
                Some(Measured {
                    usage: last.usage.clone(),
                    combination: Combination {
                        settings: last.settings.clone(),
                        provider: *last.provider,
                    },
                }),
            )),
            Err(StoreError::Plan { .. }) => {
                omitted.push(Omission {
                    source: format!("previous-plan:{}", last.plan),
                    reason: "previous plan is missing or corrupt".into(),
                });
                Ok((None, None))
            }
            Err(error) => Err(error.into()),
        }
    }
}

/// Cancellation is checked before and after the source, so a cancelled Round asks no further.
async fn contribute(
    source: &dyn ContextSource,
    query: &ContextQuery,
    token: &CancellationToken,
) -> Result<OfferedMemories, RoundError> {
    cancelled(token)?;
    let supplied = source.contribute(query).await;
    cancelled(token)?;
    supplied.map_err(|e| failed(code::CONTEXT_FAILED, e.to_string()))
}
