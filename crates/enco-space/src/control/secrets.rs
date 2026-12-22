//! How commands about the Space's secrets are decided, and how a change of the members carries
//! every value sealed anew.
use super::{ControlWrite, Founded, SecretRecord};
use crate::{
    Outcome, RemoveSecretRejection, ResealRejection, Resealed, Sealed, SetSecretRejection,
};
use enco_core::{NodeId, SecretName};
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
        let version = self.next_secret_version(name);
        let write = ControlWrite::Secret(SecretRecord {
            name: name.clone(),
            version,
            sealed: Some(sealed.clone()),
        });
        Outcome::Accepted {
            value: version,
            writes: vec![write],
        }
    }

    pub(super) fn remove_secret(&self, name: &SecretName) -> Outcome<(), RemoveSecretRejection> {
        if !self
            .secrets
            .get(name)
            .is_some_and(|secret| secret.sealed.is_some())
        {
            return Outcome::Rejected(RemoveSecretRejection::NoSecret);
        }
        let version = self.next_secret_version(name);
        let write = ControlWrite::Secret(SecretRecord {
            name: name.clone(),
            version,
            sealed: None,
        });
        Outcome::Accepted {
            value: (),
            writes: vec![write],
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

    fn next_secret_version(&self, name: &SecretName) -> u64 {
        self.secrets.get(name).map_or(0, |secret| secret.version) + 1
    }

    /// Every secret that holds an active value, in name order.
    pub(super) fn active_secrets(&self) -> impl Iterator<Item = (&SecretName, &SecretRecord)> {
        self.secrets
            .iter()
            .filter(|(_, secret)| secret.sealed.is_some())
    }
}
