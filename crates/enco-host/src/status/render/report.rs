//! This node's report to another node, in the words of its own status.
use super::{errors::unfollowed, situations};
use crate::status::{Report, Runs, Secrets, StaysBehind};
use enco_kernel::{RegistryError, RegistryStatus};

impl Report {
    /// The report of the node whose registry holds `registry` and whose replica of the control
    /// plane stopped for `control_plane_stopped`, when it has.
    ///
    /// Each line is the one the node's own status shows for the same situation. Fails with
    /// [`RegistryError::NoRegistrations`] before the first registration.
    pub(crate) fn of(
        registry: &RegistryStatus,
        control_plane_stopped: Option<String>,
    ) -> Result<Self, RegistryError> {
        let secrets = Secrets::read(&registry.view);
        let runs = Runs::of_registry(registry, &secrets)?;
        let behind = runs.stays_behind().map(|behind| StaysBehind {
            latest: behind.latest,
            reason: unfollowed(&behind.reason),
        });
        let situations = runs.situations();
        Ok(Self {
            control_plane_stopped,
            followed: runs.followed,
            behind,
            not_as_registered: situations
                .iter()
                .map(|situation| situations::facts(&situation.kind))
                .collect(),
        })
    }
}
