//! How commands about the Space's secrets are decided, and how a change of the members carries
//! every value sealed anew.
use super::{ControlWrite, Founded};
use crate::{Outcome, RemoveSecretRejection, ResealRejection, Resealed, SetSecretRejection};
use enco_core::{NodeId, Sealed, SecretName, SecretRecord};
use std::collections::{BTreeMap, BTreeSet};

impl Founded {
    pub(super) fn set_secret(
        &self,
        name: &SecretName,
        sealed: &Sealed,
    ) -> Outcome<u64, SetSecretRejection> {
        if !sealed
            .to
            .iter()
            .eq(self.current().map(|member| &member.node))
        {
            return Outcome::Rejected(SetSecretRejection::RecipientsMismatch);
        }
        let given = SecretRecord::given(name.clone(), sealed.clone(), self.secrets.get(name));
        Outcome::Accepted {
            value: given.version,
            writes: vec![ControlWrite::Secret(given)],
        }
    }

    pub(super) fn remove_secret(&self, name: &SecretName) -> Outcome<(), RemoveSecretRejection> {
        match self.secrets.get(name).and_then(SecretRecord::removed) {
            Some(removed) => Outcome::Accepted {
                value: (),
                writes: vec![ControlWrite::Secret(removed)],
            },
            None => Outcome::Rejected(RemoveSecretRejection::NoSecret),
        }
    }

    /// The rows that give every secret its value sealed anew to `recipients`, the members a
    /// change leaves.
    ///
    /// `secrets` are the values as the command that makes the change carries them. Fails when
    /// they are not the values the Space holds now, and when one is sealed to others.
    pub(super) fn reseal(
        &self,
        secrets: &BTreeMap<SecretName, Resealed>,
        recipients: BTreeSet<NodeId>,
    ) -> Result<Vec<ControlWrite>, ResealRejection> {
        let carried = secrets.iter().map(|(name, value)| (name, value.version));
        if !self
            .active_secrets()
            .map(|(name, secret)| (name, secret.version))
            .eq(carried)
        {
            return Err(ResealRejection::SecretsChanged);
        }
        if secrets.values().any(|value| value.sealed.to != recipients) {
            return Err(ResealRejection::RecipientsMismatch);
        }
        let reseal = |(name, value): (&SecretName, &Resealed)| ControlWrite::ResealSecret {
            name: name.clone(),
            sealed: value.sealed.clone(),
        };
        Ok(secrets.iter().map(reseal).collect())
    }

    /// Every secret that holds an active value, in name order.
    pub(super) fn active_secrets(&self) -> impl Iterator<Item = (&SecretName, &SecretRecord)> {
        self.secrets
            .iter()
            .filter(|(_, secret)| secret.sealed.is_some())
    }
}
