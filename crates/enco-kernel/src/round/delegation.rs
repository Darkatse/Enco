use super::*;
use crate::{builtin::SELF_ROAM, nodes::OtherNodes, snapshot::SnapshotTool};
use std::collections::{BTreeMap, BTreeSet};

/// What a Session may do once its profile is narrowed by every ancestor's.
pub(super) struct Permissions {
    /// The tools it may be offered, by name.
    pub tools: BTreeSet<String>,
    /// Whether it is given the owner's context.
    pub owner_context: bool,
    /// The Space's other nodes, some of which it can go to or have its calls run on; none unless it
    /// has a tool for either.
    pub other_nodes: OtherNodes,
}

impl SessionActor {
    /// This Session's profile and the permissions it keeps along its lineage.
    ///
    /// A Round with an ancestor whose profile cannot be resolved fails rather than widening them.
    pub(super) async fn permissions<'a>(
        &self,
        settings: &'a KernelSettings,
        snapshot: &Snapshot,
        ancestors: &[SessionRecord],
        safe_mode: bool,
    ) -> Result<(&'a Profile, Permissions), RoundError> {
        let profile = settings
            .profiles
            .get(&self.session.profile)
            .ok_or_else(|| unknown(&self.session))?;
        let mut tools: BTreeSet<_> = snapshot
            .tools
            .iter()
            .map(|tool| tool.spec.name.clone())
            .collect();
        let mut owner_context = true;
        let policies = std::iter::once(Ok(profile)).chain(ancestors.iter().map(|ancestor| {
            settings
                .profiles
                .get(&ancestor.profile)
                .ok_or_else(|| unknown(ancestor))
        }));
        for policy in policies {
            let policy = policy?;
            owner_context &= policy.owner_context;
            if let Some(allowed) = &policy.tools {
                tools.retain(|name| allowed.contains(name));
            }
        }
        if ancestors.len() as u64 >= u64::from(settings.max_depth) {
            for name in crate::builtin::DELEGATION {
                tools.remove(name);
            }
        }
        // A child goes where its root goes.
        if !ancestors.is_empty() {
            tools.remove(SELF_ROAM);
        }
        let reaches_nodes = |tool: &SnapshotTool| {
            tools.contains(&tool.spec.name) && (tool.uses_machine() || tool.spec.name == SELF_ROAM)
        };
        // Only the owner's context tells of the nodes, which such a tool's calls and results name.
        // Safe mode is for a repair, which is made here.
        let other_nodes = if owner_context && !safe_mode && snapshot.tools.iter().any(reaches_nodes)
        {
            self.deps.other_nodes().await?
        } else {
            OtherNodes::default()
        };
        if other_nodes.full.is_empty() {
            tools.remove(SELF_ROAM);
        }
        Ok((
            profile,
            Permissions {
                tools,
                owner_context,
                other_nodes,
            },
        ))
    }

    pub(super) async fn children(&self) -> Result<Vec<Child>, StoreError> {
        let mut children = Vec::new();
        for child in self.deps.store.children(self.session.id).await? {
            children.push(Child {
                state: self.deps.store.child_state(child.id).await?,
                name: child.name.short_name().into(),
                profile: child.profile,
            });
        }
        Ok(children)
    }
}

/// The profiles a child created on this node can reply with, each with its reply models in effect
/// here.
///
/// One whose reply models the owner limits to other nodes is left out: such a child would fail.
pub(super) fn delegable(
    profiles: &BTreeMap<ProfileName, Profile>,
    exports: &Exports,
) -> Vec<DelegableProfile> {
    profiles
        .iter()
        .map(|(name, profile)| DelegableProfile {
            name: name.clone(),
            description: profile.description.clone(),
            reply: exports
                .candidates(&profile.reply)
                .map(|endpoint| ProfileEndpoint {
                    endpoint: endpoint.endpoint.name.clone(),
                    model: endpoint.endpoint.settings.model.clone(),
                    accepts: endpoint.accepts.clone(),
                    budget: endpoint.budget,
                })
                .collect(),
        })
        .filter(|profile| !profile.reply.is_empty())
        .collect()
}

fn unknown(session: &SessionRecord) -> RoundError {
    failed(
        code::PROFILE_UNKNOWN,
        format!(
            "session {} uses the profile {}, which the configuration does not have",
            session.name, session.profile
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::candidate;

    fn profile(reply: CompletionEndpoint, more: Vec<CompletionEndpoint>) -> Profile {
        Profile {
            description: String::new(),
            composer: ComposerSettings {
                plugin: "composer".parse().unwrap(),
                options: serde_json::Map::new(),
            },
            compaction: Endpoints::new(reply.clone(), vec![]),
            reply: Endpoints::new(reply, more),
            requires_lifeline: false,
            tools: None,
            owner_context: true,
        }
    }

    #[test]
    fn a_profile_is_offered_with_the_reply_models_in_effect_here_and_not_without_one() {
        let here = || candidate("cloud", None);
        let elsewhere = || candidate("vps-local", Some(&["vps"]));
        let profiles = BTreeMap::from([
            ("both".parse().unwrap(), profile(elsewhere(), vec![here()])),
            ("theirs".parse().unwrap(), profile(elsewhere(), vec![])),
        ]);
        let offered = delegable(&profiles, &Exports::of_idle_node("mac"));
        let [offered] = &offered[..] else {
            panic!("one profile has a model here: {}", offered.len());
        };
        assert_eq!(offered.name.as_str(), "both");
        let models: Vec<_> = offered.reply.iter().map(|reply| &reply.endpoint).collect();
        assert_eq!(models, ["cloud"]);
    }
}
