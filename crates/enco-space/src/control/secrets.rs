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
        if sealed.to != self.full_nodes() {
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

    /// The rows that give every secret its value sealed anew to `recipients`, the full nodes a
    /// change leaves; none when the change leaves them as they are.
    ///
    /// `secrets` are the values as the command that makes the change carries them. Fails when
    /// they are not those that are to be sealed anew now, and when one is sealed to others.
    pub(super) fn reseal(
        &self,
        secrets: &BTreeMap<SecretName, Resealed>,
        recipients: &BTreeSet<NodeId>,
    ) -> Result<Vec<ControlWrite>, ResealRejection> {
        let changed = *recipients != self.full_nodes();
        let held = self.secrets.values().filter(|held| held.sealed.is_some());
        let to_reseal = held
            .filter(|_| changed)
            .map(|held| (&held.name, held.version));
        let carried = secrets.iter().map(|(name, value)| (name, value.version));
        if !to_reseal.eq(carried) {
            return Err(ResealRejection::SecretsChanged);
        }
        if secrets.values().any(|value| value.sealed.to != *recipients) {
            return Err(ResealRejection::RecipientsMismatch);
        }
        let reseal = |(name, value): (&SecretName, &Resealed)| ControlWrite::ResealSecret {
            name: name.clone(),
            sealed: value.sealed.clone(),
        };
        Ok(secrets.iter().map(reseal).collect())
    }
}
