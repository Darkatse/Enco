//! Registrations described for whoever asks what changed: in the history, the status and the
//! result of a registration.
//!
//! Those of both scopes are listed in one order: the Space's by their numbers, and each of the
//! node's own after the Space registration the node had followed through when it committed it.
use super::*;

/// A bounded description of one accepted registration, without unrelated history.
///
/// `N` is how it names the node that offered it: by the name the Space gives the node, once
/// the member records were read.
#[derive(serde::Serialize)]
pub struct RegistrationDetails<N = NodeName> {
    /// The registration, as it is named.
    pub id: RegistrationRef,
    /// The registration before it in its own scope, absent for the scope's first.
    pub previous: Option<RegistrationRef>,
    /// The node that offered it; one of a node's own registrations is that node's.
    pub node: N,
    /// Caller and their explanation.
    pub initiator: Initiator,
    /// Observation time, used only for presentation.
    pub created_at: DateTime<Utc>,
    /// What it changed, unit by unit.
    pub changes: Vec<UnitChange>,
}

/// Where a registration stands in the one order of both scopes.
///
/// A Space registration stands by its number, whether or not this node has followed through
/// it. One of the node's own stands after the Space registration the node had followed
/// through when it committed it, by its own number.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Position {
    followed: Option<RegistrationId>,
    own: u64,
}

impl Position {
    fn of_space(registration: RegistrationId) -> Self {
        Self {
            followed: Some(registration),
            own: 0,
        }
    }

    fn of_node(registration: &NodeRegistration) -> Self {
        Self {
            followed: registration.followed,
            own: registration.id.number,
        }
    }
}

impl Registry {
    /// Read the accepted changes of both scopes newest first, stopping before the supplied
    /// cursor.
    pub async fn history(
        &self,
        before: Option<&RegistrationRef>,
        limit: usize,
    ) -> Result<Vec<RegistrationDetails>, RegistryError> {
        let entries = self
            .read()
            .await?
            .listed(before, limit, &self.deps.owners)?;
        self.named(entries).await
    }

    /// Read one accepted registration of either scope.
    pub async fn registration(
        &self,
        id: &RegistrationRef,
    ) -> Result<RegistrationDetails, RegistryError> {
        let state = self.read().await?;
        let entry = match id {
            RegistrationRef::Space(id) => {
                let registration = state
                    .history
                    .get(*id)
                    .ok_or_else(|| state.unknown_registration(*id))?;
                state.registration_details(registration, &self.deps.owners)?
            }
            RegistrationRef::Node(named) => {
                state.node_registration_details(state.node_registration(named)?)
            }
        };
        drop(state);
        entry.named(&self.node_names().await?)
    }

    /// `entries` with each node named as the Space names it.
    pub(super) async fn named(
        &self,
        entries: Vec<RegistrationDetails<NodeId>>,
    ) -> Result<Vec<RegistrationDetails>, RegistryError> {
        let names = self.node_names().await?;
        entries
            .into_iter()
            .map(|entry| entry.named(&names))
            .collect()
    }

    /// The name the Space's records give each node, as [`node_names`] reads them.
    pub(super) async fn node_names(&self) -> Result<BTreeMap<NodeId, NodeName>, RegistryError> {
        Ok(node_names(self.deps.store.control_plane().await?))
    }
}

/// The name the records of `control` give each node that is or was a member.
pub(super) fn node_names(control: ControlPlane) -> BTreeMap<NodeId, NodeName> {
    let members = control.members.into_iter();
    let removed = control.removed.into_iter();
    members
        .map(|member| (member.node, member.name))
        .chain(removed.map(|removed| (removed.node, removed.name)))
        .collect()
}

impl RegistrationDetails<NodeId> {
    /// The description with its node named as `names` name it.
    ///
    /// Only a member offers a registration, and the Space keeps its record also once it was
    /// removed, so a node without a name is a fault of the store.
    pub(super) fn named(
        self,
        names: &BTreeMap<NodeId, NodeName>,
    ) -> Result<RegistrationDetails, RegistryError> {
        let node = names.get(&self.node).cloned().ok_or_else(|| {
            RegistryError::Intent(format!(
                "registration {} was offered by node {}, which the Space has no record of",
                self.id, self.node
            ))
        })?;
        Ok(RegistrationDetails {
            id: self.id,
            previous: self.previous,
            node,
            initiator: self.initiator,
            created_at: self.created_at,
            changes: self.changes,
        })
    }
}

impl State {
    /// At most `limit` registrations of both scopes, newest first as this node committed them,
    /// stopping before `before`.
    pub(super) fn listed(
        &self,
        before: Option<&RegistrationRef>,
        limit: usize,
        owners: &[TableOwner],
    ) -> Result<Vec<RegistrationDetails<NodeId>>, RegistryError> {
        let before = match before {
            Some(RegistrationRef::Space(id)) => Some(Position::of_space(*id)),
            Some(RegistrationRef::Node(named)) => {
                Some(Position::of_node(self.node_registration(named)?))
            }
            None => None,
        };
        let earlier = |position: &Position| before.is_none_or(|before| *position < before);
        let mut space = self
            .history
            .through(self.latest())
            .rev()
            .map(|registration| (Position::of_space(registration.id), registration))
            .filter(|(position, _)| earlier(position))
            .peekable();
        let mut node = self
            .node_intent
            .registrations
            .values()
            .rev()
            .map(|registration| (Position::of_node(registration), registration))
            .filter(|(position, _)| earlier(position))
            .peekable();
        let mut entries = Vec::new();
        while entries.len() < limit {
            let own_is_later = match (space.peek(), node.peek()) {
                (Some((space, _)), Some((node, _))) => node > space,
                (None, Some(_)) => true,
                (Some(_), None) => false,
                (None, None) => break,
            };
            let entry = if own_is_later {
                node.next()
                    .map(|(_, registration)| self.node_registration_details(registration))
            } else {
                space
                    .next()
                    .map(|(_, registration)| self.registration_details(registration, owners))
                    .transpose()?
            };
            entries.extend(entry);
        }
        Ok(entries)
    }

    /// One of this node's own registrations, described as the history shows it.
    fn node_registration_details(
        &self,
        registration: &NodeRegistration,
    ) -> RegistrationDetails<NodeId> {
        let previous = self
            .node_intent
            .registrations
            .range(..registration.id)
            .next_back()
            .map(|(id, _)| self.node_reference(*id).into());
        RegistrationDetails {
            id: self.node_reference(registration.id).into(),
            previous,
            node: registration.id.node,
            initiator: registration.initiator.clone(),
            created_at: registration.created_at,
            changes: self.node_changes(registration),
        }
    }

    pub(super) fn unknown_registration(&self, registration: RegistrationId) -> RegistryError {
        match self.latest() {
            Some(latest) => RegistryError::UnknownRegistration {
                registration,
                latest,
            },
            None => RegistryError::NoRegistrations,
        }
    }

    fn registration_details(
        &self,
        registration: &Registration,
        owners: &[TableOwner],
    ) -> Result<RegistrationDetails<NodeId>, RegistryError> {
        Ok(RegistrationDetails {
            id: registration.id.into(),
            previous: self.history.before(registration.id).map(Into::into),
            node: registration.node,
            initiator: registration.initiator.clone(),
            created_at: registration.created_at,
            changes: self.changes(registration, owners)?,
        })
    }
}
