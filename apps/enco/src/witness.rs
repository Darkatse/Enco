//! A witness: a node that keeps the Space's control plane and only votes.
use crate::{
    application::Base,
    commands::{CommandError, render},
    protocol::Output,
};
use anyhow::Result;
use enco_core::{FullMember, Tz};
use enco_host::{
    Following,
    status::{WitnessStatus, give_reports},
};
use enco_kernel::KernelError;
use serde_json::Value;

pub(crate) struct Witness {
    pub base: Base,
    /// Gives the other members this node's report.
    reporting: Following,
}

/// Compose a witness on top of `base`, which is nearly all there is to it.
pub(crate) fn compose(base: Base) -> Witness {
    let reporting = give_reports(base.space.clone(), None, base.host.machine.clone());
    Witness { base, reporting }
}

impl Witness {
    /// Stop answering, then close the store, which its replica writes to until the end.
    pub(crate) async fn shutdown(&self, connections: impl Future<Output = ()>) -> Result<()> {
        connections.await;
        let reporting_result = self.reporting.shutdown().await;
        let link_result = self.base.link.close().await;
        let store_result = self.base.space.close().await;
        reporting_result?;
        link_result?;
        store_result?;
        Ok(())
    }

    /// This node's state, as `output` asks.
    pub(crate) async fn status(&self, output: Output) -> Result<Value, CommandError> {
        let status = WitnessStatus::read(&self.base.host, &self.base.space)
            .await
            .map_err(KernelError::from)?;
        Ok(render(output, &status, || status.document(self.timezone())))
    }

    /// The timezone of this machine: a witness runs no configuration that would say the owner's.
    pub(crate) fn timezone(&self) -> Tz {
        let zone = iana_time_zone::get_timezone().ok();
        let zone = zone.and_then(|zone| zone.parse().ok());
        zone.unwrap_or(Tz::UTC)
    }

    /// What to answer to a command of a full node: the nodes where it is to be used.
    pub(crate) async fn only_votes(&self) -> CommandError {
        let control = match self.base.space.control_plane().await {
            Ok(control) => control,
            Err(error) => return KernelError::from(error).into(),
        };
        let name = |full: FullMember<'_>| format!("`{}`", full.name);
        let full: Vec<_> = control.full_nodes().map(name).collect();
        let on = match full.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            _ => full.concat(),
        };
        CommandError {
            code: "witness",
            message: format!(
                "this node only votes: it has no Sessions, channels or secrets; use that command on {on}"
            ),
        }
    }
}
