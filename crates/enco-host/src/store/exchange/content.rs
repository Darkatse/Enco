//! Content between the members: bringing it to one, and obtaining what others hold.
//!
//! What a member gives counts only once it matches the content's address.
use super::{ASK_AGAIN_PAUSE, Exchange, GetAnswer, unread, wire};
use crate::{
    link::Unreached,
    store::{StoreError, content::Content},
};
use enco_core::{CommandId, ContentHash, NodeId, NodeName};
use enco_kernel::{ContentKind, FetchError, FetchWait};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::{collections::BTreeSet, time::Duration};
use tokio::time::Instant;

/// The longest a fetch of content lasts, from when it first asks the other members.
///
/// Whoever has not answered by then is given up, and no member is asked after it.
const FETCH_DEADLINE: Duration = Duration::from_secs(30);

/// Why this node could not obtain the content it asked one member for, though the member may hold
/// it.
#[derive(Debug, thiserror::Error)]
pub(in crate::store) enum ObtainError {
    /// The member gave no answer.
    #[error(transparent)]
    Unreached(#[from] Unreached),
    /// The member holds the content and could not read it, for this reason.
    #[error("the content it names could not be read: {0}")]
    Unreadable(String),
    /// This node's own store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl Exchange {
    /// Bring `member` the `bytes` of content of `kind` for `command`.
    ///
    /// An answer this node does not read counts as no answer.
    pub(in crate::store) async fn put(
        &self,
        member: NodeId,
        command: CommandId,
        kind: ContentKind,
        bytes: &[u8],
    ) -> Result<(), Unreached> {
        let request = wire::encode_put(command, kind, bytes);
        let answer = self.link.request(member, request).await?;
        if answer != [wire::STORED] {
            return Err(unread("put"));
        }
        Ok(())
    }

    /// The bytes of `content`, read here when this node holds them and asked of the other full
    /// nodes otherwise.
    ///
    /// Bytes a member gives count only once they match the address, and are stored before they
    /// are returned. With [`FetchWait::ForUnreached`] the members are asked again after each
    /// pause while some member is not reached, until [`FETCH_DEADLINE`] from the first asking.
    /// Fails with [`Content::unobtained`] when no member gave the bytes.
    pub(in crate::store) async fn fetch(
        &self,
        content: Content,
        wait: FetchWait,
    ) -> Result<Vec<u8>, FetchError> {
        if let Some(bytes) = self.contents.read(content).await? {
            return Ok(bytes);
        }
        let deadline = Instant::now() + FETCH_DEADLINE;
        loop {
            match self.ask_content(content, deadline).await {
                Asked::Given(bytes) => {
                    self.contents.put(content.kind, &bytes).await?;
                    return Ok(bytes);
                }
                Asked::NotGiven { unreached } => {
                    if wait == FetchWait::Never
                        || unreached.is_empty()
                        || Instant::now() >= deadline
                    {
                        return Err(content.unobtained(unreached).into());
                    }
                }
            }
            tokio::time::sleep_until((Instant::now() + ASK_AGAIN_PAUSE).min(deadline)).await;
        }
    }

    /// What `member` answers to a get of `content`, with all its bytes when it holds them.
    ///
    /// They come in as many segments as they take. The bytes are the member's word: whoever asked
    /// checks them against the address. An answer this node does not read counts as no answer.
    pub(in crate::store) async fn get(
        &self,
        member: NodeId,
        content: Content,
    ) -> Result<GetAnswer<Vec<u8>>, Unreached> {
        let mut held = Vec::new();
        loop {
            let request = wire::encode_get(content, held.len() as u64);
            let answer = self.link.request(member, request).await?;
            let answer = wire::decode_get_answer(&answer).map_err(|_| unread("get"))?;
            let segment = match answer {
                GetAnswer::Held(segment) => segment,
                GetAnswer::NotHeld => return Ok(GetAnswer::NotHeld),
                GetAnswer::Unreadable(reason) => return Ok(GetAnswer::Unreadable(reason)),
            };
            held.extend(segment.bytes);
            if held.len() as u64 >= segment.length {
                return Ok(GetAnswer::Held(held));
            }
            if segment.bytes.is_empty() {
                return Err(unread("get"));
            }
        }
    }

    /// Have this node hold the blobs at `hashes`, as far as `member`, which named them, does.
    ///
    /// Content the member lacks is not waited for: what a long result was kept in may have been
    /// removed since, and this node then lacks what the member lacks.
    pub(in crate::store) async fn obtain(
        &self,
        member: NodeId,
        hashes: impl IntoIterator<Item = ContentHash>,
    ) -> Result<(), ObtainError> {
        for hash in hashes.into_iter().collect::<BTreeSet<_>>() {
            self.obtain_one(member, hash).await?;
        }
        Ok(())
    }

    /// Have this node hold the blob at `hash`, which `member` named; whether it does now.
    pub(in crate::store) async fn obtain_one(
        &self,
        member: NodeId,
        hash: ContentHash,
    ) -> Result<bool, ObtainError> {
        let content = Content::blob(hash);
        if self.contents.read(content).await?.is_some() {
            return Ok(true);
        }
        match self.get(member, content).await? {
            GetAnswer::Held(bytes) if ContentHash::of(&bytes) == hash => {
                self.contents.put(content.kind, &bytes).await?;
                return Ok(true);
            }
            GetAnswer::Held(_) => tracing::warn!(
                %member,
                %hash,
                "a member gave other bytes than the content's address names"
            ),
            GetAnswer::NotHeld => {
                tracing::info!(%member, %hash, "a member named content it lacks");
            }
            GetAnswer::Unreadable(reason) => return Err(ObtainError::Unreadable(reason)),
        }
        Ok(false)
    }

    /// Ask each other full node for `content` once, until one gives it or `deadline`; a witness
    /// holds none.
    ///
    /// The members are those applied when it asks. They are all asked at once, so one that
    /// does not answer keeps none of the others from giving the bytes. Bytes count only once
    /// they match the content's address; a member that gives other bytes is passed over.
    async fn ask_content(&self, content: Content, deadline: Instant) -> Asked {
        let nodes = self.published.applied_nodes().borrow().clone();
        let others = nodes
            .full_nodes()
            .filter(|member| member.node != self.this_node);
        // The members that have not answered what they hold: all of them until they do.
        let mut unreached: Vec<_> = others.clone().collect();
        let mut asked: FuturesUnordered<_> = others
            .map(|member| async move { (member, self.get(member.node, content).await) })
            .collect();
        let answers = async {
            while let Some((member, answer)) = asked.next().await {
                match answer {
                    Ok(GetAnswer::Held(bytes)) if ContentHash::of(&bytes) == content.hash => {
                        return Some(bytes);
                    }
                    Ok(GetAnswer::Held(_)) => tracing::warn!(
                        member = %member.name,
                        hash = %content.hash,
                        "a member gave other bytes than the content's address names"
                    ),
                    Ok(GetAnswer::Unreadable(reason)) => tracing::warn!(
                        member = %member.name,
                        hash = %content.hash,
                        %reason,
                        "a member could not read content it was asked for"
                    ),
                    Ok(GetAnswer::NotHeld) => {}
                    Err(_) => continue,
                }
                unreached.retain(|other| other.node != member.node);
            }
            None
        };
        match tokio::time::timeout_at(deadline, answers).await {
            Ok(Some(bytes)) => Asked::Given(bytes),
            Ok(None) | Err(_) => Asked::NotGiven {
                unreached: unreached
                    .into_iter()
                    .map(|member| member.name.clone())
                    .collect(),
            },
        }
    }
}

/// What asking every other member for content once came to.
enum Asked {
    /// A member gave these bytes, which are the content: they match its address.
    Given(Vec<u8>),
    /// No member gave it.
    NotGiven {
        /// The members that could not be asked or had not answered by the deadline, by name.
        ///
        /// The others answered that they hold none or could not read it, or gave other bytes.
        unreached: Vec<NodeName>,
    },
}
