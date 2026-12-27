//! The state of a witness, as `enco status` reports it there.
use super::{Attention, Host, MemberStatus, SpaceView, attention, report};
use crate::store::SpaceStore;
use enco_kernel::StoreError;
use serde::{Serialize, Serializer};

/// A witness's state now: what every member's status says, for a witness does nothing else.
///
/// In JSON it stands under `node`, beside the derived `needs_attention`, as a full node's does in
/// [`Status`](super::Status).
pub struct WitnessStatus {
    /// This host, the Space as this node sees it, and what the other members said of themselves.
    pub member: MemberStatus,
}

impl WitnessStatus {
    /// Read the state of the witness of `space`, which runs on `host`.
    ///
    /// Every connected member is asked first, and each has [`REPORT_WAIT`](super::REPORT_WAIT) to
    /// answer.
    pub async fn read(host: &Host, space: &SpaceStore) -> Result<Self, StoreError> {
        let (links, reports) = report::ask_all(space).await;
        let member = MemberStatus {
            host: host.clone(),
            space: SpaceView::with_links(space, links).await?,
            reports,
        };
        Ok(Self { member })
    }

    /// Every situation that needs attention now, each with its next steps.
    pub fn attention(&self) -> Vec<Attention<'_>> {
        attention::of_witness(&self.member)
    }
}

impl Serialize for WitnessStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            node: &'a MemberStatus,
            needs_attention: Vec<Attention<'a>>,
        }
        View {
            node: &self.member,
            needs_attention: self.attention(),
        }
        .serialize(serializer)
    }
}
