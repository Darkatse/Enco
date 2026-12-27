//! What this node says to another of what it runs, in the words of its own status.
use super::{errors::not_run, situations};
use crate::status::{Runs, RunsReport, Secrets, StaysBehind};
use enco_kernel::{RegistryError, RegistryStatus};

impl RunsReport {
    /// What the node whose registry holds `registry` says.
    ///
    /// Each line is the one the node's own status shows for the same situation. Fails with
    /// [`enco_kernel::RegistryFault::NoRegistrations`] before the first registration.
    pub(crate) fn of(registry: &RegistryStatus) -> Result<Self, RegistryError> {
        let secrets = Secrets::read(&registry.view);
        let runs = Runs::of_registry(registry, &secrets)?;
        let behind = runs.stays_behind().map(|behind| StaysBehind {
            latest: behind.latest,
            reason: not_run(&behind.reason),
        });
        let situations = runs.situations();
        Ok(Self {
            followed: runs.followed,
            behind,
            not_as_registered: situations
                .iter()
                .map(|situation| situations::facts(&situation.kind))
                .collect(),
        })
    }
}
