//! One node asking another to let go of a channel account, which it can serve and comes before that
//! one for.
//!
//! The answer says only that the other heard it. Whether that one lets go shows in the control
//! plane, and may take it a while, in which it may lose contact. So no one waits for it here.
use super::{Kind, unanswered};
use crate::store::{FullNodeStore, encode, exchange::Questions};
use enco_core::{ChannelAccount, NodeId};

impl FullNodeStore {
    /// Ask `holder` to let go of `account`.
    pub(crate) async fn ask_to_release(&self, holder: NodeId, account: &ChannelAccount) {
        let asked = async {
            let question = encode(account).map_err(unanswered)?;
            let sessions = &self.sessions;
            sessions.ask(holder, Kind::Release, &question).await
        };
        if let Err(unreached) = asked.await {
            tracing::debug!(%unreached, %account, "a node may not have heard that it is asked to let go of an account");
        }
    }

    /// What the other nodes ask this one to let go of, for whoever sees to that from now on.
    pub(crate) fn release_requests(&self) -> ReleaseRequests {
        ReleaseRequests(self.sessions.channels.questions())
    }
}

/// The requests of other nodes that this one let go of a channel account.
pub(crate) struct ReleaseRequests(Questions<ChannelAccount>);

impl ReleaseRequests {
    /// The account that the next request is for, and the node that asks, which learns that it was
    /// heard; none once another takes the requests.
    pub(crate) async fn next(&mut self) -> Option<(ChannelAccount, NodeId)> {
        let (account, asker) = self.0.next().await?;
        let node = asker.from();
        asker.answer(b"{}".to_vec());
        Some((account, node))
    }
}
