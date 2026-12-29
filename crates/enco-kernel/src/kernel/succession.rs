//! Going on with the trees of nodes that are gone, when there is something to do in them.
//!
//! A node that is away for too long goes on with nothing, as it promised, so its trees may be taken
//! over without the owner. One is taken over only once a Session of it would act: what waits idle
//! is left where it is, for its node may be back soon. Whichever node sees that takes the tree
//! over. The control plane gives a tree to the first that asks, and the others then find it taken.
use super::Kernel;
use crate::{
    AbsentNode, BeforeTakeover, Contact, KernelError, KnownSession, SessionChange, SessionChanges,
    session::{SessionDeps, would_act},
};
use enco_core::*;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::{
    task::{JoinHandle, JoinSet},
    time::Instant,
};

/// How long this node waits before it looks again at a tree that it could not go on with.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// Go on with the trees of nodes that are gone until the kernel shuts down, as the trees change and
/// nodes go.
pub(super) fn start(deps: Arc<SessionDeps>) -> JoinHandle<()> {
    let trees = deps.store.tree_changes();
    tokio::spawn(async move {
        deps.shutdown.run_until_cancelled(run(&deps, trees)).await;
    })
}

async fn run(deps: &Arc<SessionDeps>, mut trees: SessionChanges) {
    let mut contact = deps.store.contact();
    let mut applied = deps.store.applied();
    let mut look_at = SessionChange::Any;
    // When to look again at the trees that this node could not go on with, if there are any.
    let mut again = None;
    loop {
        if look_at == SessionChange::Any {
            again = None;
        }
        let done = look(deps, look_at).await.unwrap_or_else(|error| {
            tracing::error!(%error, "the trees of nodes that are gone were not read");
            false
        });
        if !done {
            again.get_or_insert_with(|| Instant::now() + LOOK_AGAIN);
        }
        let pause = async {
            match again {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        // Only the change taken here counts as seen. One to a single tree has that tree alone looked
        // at, so any other that came meanwhile is left for the next time.
        look_at = tokio::select! {
            changed = trees.next() => changed,
            Ok(()) = contact.changed() => SessionChange::Any,
            Ok(()) = applied.changed() => SessionChange::Any,
            () = pause => SessionChange::Any,
        };
    }
}

/// Go on with each tree to `look_at` whose node is gone and that has something to do; whether none
/// of them is left to look at again.
async fn look(deps: &Arc<SessionDeps>, look_at: SessionChange) -> Result<bool, KernelError> {
    // Side by side: one that a silent member holds up keeps no other waiting.
    let mut looking = JoinSet::new();
    for (root, tree) in trees_of_gone(deps, look_at).await? {
        let deps = Arc::clone(deps);
        looking.spawn(async move {
            match go_on_with(&deps, root, &tree).await {
                Ok(obstacle) => obstacle.is_none(),
                Err(error) => {
                    tracing::warn!(%error, %root, "a tree whose node is gone was not taken over");
                    false
                }
            }
        });
    }
    Ok(looking.join_all().await.into_iter().all(|done| done))
}

/// A tree whose node is absent.
struct TreeOfAbsent {
    /// How that node is absent.
    holder: AbsentNode,
    /// The unarchived Sessions of the tree, as this node has it.
    sessions: Vec<SessionRecord>,
}

/// The trees to `look_at`, each by its root, whose nodes are gone, as this node has them now.
async fn trees_of_gone(
    deps: &SessionDeps,
    look_at: SessionChange,
) -> Result<BTreeMap<SessionId, TreeOfAbsent>, KernelError> {
    let contact = deps.store.contact().borrow().clone();
    // Most of what changes is in trees whose nodes are there, and no reason to read every other.
    let may_be_gone = match look_at {
        _ if contact.absent.is_empty() => false,
        SessionChange::Any => true,
        SessionChange::One(root) => {
            let root = deps.store.session(root).await?;
            root.is_some_and(|root| contact.is_gone(root.binding.node))
        }
    };
    if !may_be_gone {
        return Ok(BTreeMap::new());
    }
    let mut trees = trees_of_absent(&contact, &deps.store.sessions().await?);
    let looked_at = |root| look_at == SessionChange::Any || look_at == SessionChange::One(root);
    trees.retain(|root, tree| tree.holder.gone && looked_at(*root));
    Ok(trees)
}

/// The unarchived trees among the `known` Sessions whose nodes are absent by `contact`, each by its
/// root.
///
/// One that was archived has nothing more to do, whatever its node left undone.
fn trees_of_absent(contact: &Contact, known: &[KnownSession]) -> BTreeMap<SessionId, TreeOfAbsent> {
    let mut trees = BTreeMap::new();
    let sessions = known.iter().map(|known| &known.session);
    for session in sessions.filter(|session| session.archived_at.is_none()) {
        if let Some(holder) = contact.absence_of(session.binding.node) {
            let tree = trees.entry(session.root).or_insert_with(|| TreeOfAbsent {
                holder: holder.clone(),
                sessions: Vec::new(),
            });
            tree.sessions.push(session.clone());
        }
    }
    trees
}

impl TreeOfAbsent {
    /// Whether any Session of the tree would do something next, by what this node has of it.
    async fn would_act(&self, deps: &SessionDeps) -> Result<bool, KernelError> {
        for session in &self.sessions {
            if would_act(deps, session).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Take over `tree`, that of `root`, whose node is gone, if there is something to do in it; what
/// keeps this node from it, if anything does.
///
/// The others are asked first for what more they have of it. What is to be done there, and whether
/// this node can do it, goes by all of that: by then it may be done, or a Session may have another
/// profile.
async fn go_on_with(
    deps: &SessionDeps,
    root: SessionId,
    tree: &TreeOfAbsent,
) -> Result<Option<HoldObstacle>, KernelError> {
    // No one is asked for one that is idle here.
    if !tree.would_act(deps).await? {
        return Ok(None);
    }
    let BeforeTakeover::Ready { held, .. } = deps.store.prepare_takeover(root).await? else {
        return Ok(None);
    };
    let mut now = trees_of_gone(deps, SessionChange::One(root)).await?;
    let Some(tree) = now.remove(&root) else {
        return Ok(None);
    };
    if !tree.would_act(deps).await? {
        return Ok(None);
    }
    let obstacle = deps.hold_obstacle(root, None).await?;
    if obstacle.is_none() {
        let absence = tree.holder.absence;
        let by = TakeoverBy::Absence { absence };
        // The one answer besides is that it was archived meanwhile: nothing more is to be done.
        let command = CommandId::new();
        let _ = deps.store.take_over(command, root, held, by).await?;
    }
    Ok(obstacle)
}

/// How the node that holds a tree is absent, and what keeps this one from going on with the tree.
///
/// Once the holder is gone, a node that sees something to do in the tree goes on with it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct HolderAbsence {
    /// The node that holds the tree.
    #[serde(flatten)]
    pub holder: AbsentNode,
    /// What keeps this node from going on with the tree though there is something to do in it; none
    /// when nothing does, or there is nothing to do.
    pub obstacle: Option<HoldObstacle>,
}

impl Kernel {
    /// What keeps this node from going on with the tree of `root` now; none when nothing does.
    ///
    /// `profiles` are those the tree uses, each with a Session that does, as a node that has more
    /// of it says; none reads them from what is here. A node is asked this before a tree goes to
    /// it, and asks itself before it takes one over without the owner.
    pub async fn hold_obstacle(
        &self,
        root: SessionId,
        profiles: Option<BTreeMap<ProfileName, SessionName>>,
    ) -> Result<Option<HoldObstacle>, KernelError> {
        self.deps.hold_obstacle(root, profiles).await
    }

    /// How the node that holds `session` is absent; none while it is there, as far as this node can
    /// tell, or is this node, and none for an archived Session.
    pub async fn holder_absence(
        &self,
        session: &SessionRecord,
    ) -> Result<Option<HolderAbsence>, KernelError> {
        let contact = self.deps.store.contact();
        if contact.borrow().absence_of(session.binding.node).is_none() {
            return Ok(None);
        }
        let mut tree = self.deps.store.sessions().await?;
        tree.retain(|known| known.session.root == session.root);
        Ok(self.holder_absences(&tree).await?.remove(&session.root))
    }

    /// As [`Self::holder_absence`], of each tree that is whole among the `known` Sessions, by its
    /// root.
    pub(super) async fn holder_absences(
        &self,
        known: &[KnownSession],
    ) -> Result<BTreeMap<SessionId, HolderAbsence>, KernelError> {
        let contact = self.deps.store.contact().borrow().clone();
        let mut absences = BTreeMap::new();
        for (root, tree) in trees_of_absent(&contact, known) {
            let obstacle = if tree.would_act(&self.deps).await? {
                self.deps.hold_obstacle(root, None).await?
            } else {
                None
            };
            let holder = tree.holder;
            absences.insert(root, HolderAbsence { holder, obstacle });
        }
        Ok(absences)
    }
}

impl SessionDeps {
    /// As [`Kernel::hold_obstacle`] says.
    pub(super) async fn hold_obstacle(
        &self,
        root: SessionId,
        profiles: Option<BTreeMap<ProfileName, SessionName>>,
    ) -> Result<Option<HoldObstacle>, KernelError> {
        let elsewhere = self.store.elsewhere(root).await?;
        if elsewhere.is_some_and(|elsewhere| elsewhere.copy.stopped.is_some()) {
            return Ok(Some(HoldObstacle::CopyStopped));
        }
        let profiles = match profiles {
            Some(profiles) => profiles,
            None => self.store.profiles_in_tree(root).await?,
        };
        let view = self.registry.view();
        let mut profiles = profiles.into_iter();
        let unusable = profiles.find(|(profile, _)| !view.can_reply(profile));
        Ok(unusable.map(|(profile, session)| HoldObstacle::NoReplyModel { session, profile }))
    }
}
