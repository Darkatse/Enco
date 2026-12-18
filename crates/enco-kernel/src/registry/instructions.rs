//! Standing instructions as registered text: a Round reads what the registrations this node
//! has followed through left registered.
//!
//! Nothing builds, tries or rolls them back, so they have no reference of their own: they go
//! with the registration the node has followed through, and stay with the node when it stays.
use super::*;
use std::{collections::BTreeSet, ops::Bound};

/// One registered file of standing instructions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredInstructions {
    /// The registration that last changed the file.
    pub registration: RegistrationId,
    /// The file's text.
    pub text: Instructions,
}

/// The registered files of standing instructions at one point of the history.
type Registered = BTreeMap<InstructionsFile, RegisteredInstructions>;

/// Make `registered` what `registration`, which brought `changes`, leaves registered.
fn apply(registered: &mut Registered, registration: RegistrationId, changes: &InstructionsChanges) {
    for (file, text) in changes {
        match text {
            Some(text) => registered.insert(
                file.clone(),
                RegisteredInstructions {
                    registration,
                    text: text.clone(),
                },
            ),
            None => registered.remove(file),
        };
    }
}

impl State {
    /// The standing instructions a Round reads on this node: those registered as of the
    /// registration it has followed through, none before its first follow.
    pub fn instructions_in_effect(&self) -> Registered {
        self.followed_through()
            .map(|followed| self.instructions_at(Some(followed)))
            .unwrap_or_default()
    }

    /// The standing instructions registered as of `at`, or of the latest registration.
    pub fn instructions_at(&self, at: Option<RegistrationId>) -> Registered {
        let through = at.map_or(Bound::Unbounded, Bound::Included);
        let mut registered = Registered::new();
        for (registration, changes) in self.intent.instructions.range((Bound::Unbounded, through)) {
            apply(&mut registered, *registration, changes);
        }
        registered
    }
}

/// Admit `changes` to the standing instructions: each profile's file a registration leaves
/// registered needs its profile.
///
/// `profiles` are those of the configuration the registration leaves registered. Profile
/// instructions are read by the Sessions that run the profile, so a file without one would be
/// text nothing reads: removing a profile and removing its instructions are one registration.
pub(super) fn admit(
    state: &State,
    changes: &InstructionsChanges,
    profiles: &BTreeSet<ProfileName>,
) -> Result<(), RegistryError> {
    let mut left = state.instructions_at(None);
    apply(&mut left, state.next_registration(), changes);
    let causes: Vec<_> = left
        .into_keys()
        .filter_map(|file| match file {
            InstructionsFile::Profile(profile) if !profiles.contains(&profile) => {
                Some(Cause::InstructionsWithoutProfile { profile })
            }
            InstructionsFile::Owner | InstructionsFile::Profile(_) => None,
        })
        .collect();
    if causes.is_empty() {
        Ok(())
    } else {
        Err(RegistryError::Rejected(causes))
    }
}
