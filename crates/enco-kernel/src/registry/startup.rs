//! Opening the registry on what the store holds, or on the Space's first registration.
use super::registration::{offer, prepare};
use super::target::Brought;
use super::*;
use std::collections::BTreeSet;

/// How a registry starts, as [`Registry::open`] finds what the store holds.
pub enum Startup {
    /// This node runs what the accepted registrations and its own record leave it.
    Running(Arc<Registry>),
    /// No registration is accepted yet: this node founds the Space, and registers its home first.
    First(Box<FirstStart>),
}

/// The first start of the node that founds a Space, before the Space's first registration.
///
/// The host prepares that registration on it, and may first have a change to the node's own
/// intent planned. Nothing is in effect before the Space's first registration, so the node's own
/// cannot stand by itself here: it is committed only once the Space's is admitted too, and right
/// before it.
pub struct FirstStart {
    deps: RegistryDeps,
    state: State,
    /// The change to the node's own intent, planned and not yet committed.
    own: Option<Arc<NodeRegistration>>,
}

impl FirstStart {
    /// The Space's intent to prepare the first registration on: the names this host reserves,
    /// and nothing registered.
    pub fn baseline(&self) -> Result<RegisteredIntent, RegistryError> {
        // No registration is accepted yet, so no unit was changed by a node to name.
        self.state
            .registered_intent(&self.deps.factory, None)?
            .named(&BTreeMap::new())
    }

    /// What the node registers of its own intent so far.
    ///
    /// That is nothing, unless an earlier first start committed it and the control plane then
    /// did not take the Space's first registration.
    pub fn node_intent(&self) -> RegisteredNodeIntent {
        self.state.node_intent(self.state.node_history.latest())
    }

    /// Plan the change to the node's own intent, to be committed with the Space's first
    /// registration; nothing is written.
    pub fn plan_node_intent(
        &mut self,
        request: NodeRegistrationRequest,
    ) -> Result<(), RegistryError> {
        self.own = Some(node::plan(&self.deps, &self.state, request)?);
        Ok(())
    }

    /// The variables the processes this node starts get once a first registration that brings
    /// `configuration` stands.
    ///
    /// They are those [`Registry::environment_with`] gives later on, with the change planned to
    /// the node's own intent. Nothing is in effect before, so without one there are none.
    pub fn environment_with(
        &self,
        configuration: Option<&Configuration>,
    ) -> Result<Arc<Environment>, RegistryError> {
        let Some(configuration) = configuration else {
            return Ok(Arc::default());
        };
        let mut history = self.state.node_history.clone();
        if let Some(own) = &self.own {
            history.add(own.clone());
        }
        let node = ActiveNode::of(&history)?;
        configuration::environment(configuration, &node.settings, &self.deps)
    }

    /// Register the Space's first registration, after the node's own, and start on it.
    ///
    /// Both are checked before either is committed. The uses it configures are not probed: a
    /// first start makes no real call, so that a Space can be founded offline.
    pub async fn register(
        self,
        request: RegistrationRequest,
    ) -> Result<Arc<Registry>, RegistryError> {
        let Self { deps, state, own } = self;
        let state = Mutex::new(state);
        let (plan, candidate) = prepare(&deps, &state, request).await?;
        let target = candidate.admit(&deps, &*state.lock().await).await?;
        if let Some(own) = own {
            node::commit(&deps, &mut *state.lock().await, own).await?;
        }
        offer(&deps, &state, &plan, target.clone()).await?;
        references::follow(&deps, &mut *state.lock().await, target).await?;
        start(deps, state).await
    }
}

/// Open the registry on what the store holds.
pub(super) async fn open(deps: RegistryDeps) -> Result<Startup, RegistryError> {
    configuration::check_owners(&deps.owners)?;
    let mut state = State::new(
        deps.store.registry().await?,
        deps.store.node(),
        &deps.factory,
    );
    state.read(deps.store.unfollowed().await?);
    factory::load(&deps, &mut state).await?;
    let Some(latest) = state.latest() else {
        return Ok(Startup::First(Box::new(FirstStart {
            deps,
            state,
            own: None,
        })));
    };
    let runs_nothing = state.followed_through().is_none();
    let state = Mutex::new(state);
    if runs_nothing {
        first_follow(&deps, &state, latest).await?;
    }
    start(deps, state).await.map(Startup::Running)
}

/// Move a node that runs nothing yet to the target of the registrations accepted through `latest`.
///
/// It is a node that joined, or one that stopped before it followed what it founded the Space
/// with. Its uses are not probed, as at any first start. A failure leaves it with nothing to run,
/// so it does not start.
async fn first_follow(
    deps: &RegistryDeps,
    state: &Mutex<State>,
    latest: RegistrationId,
) -> Result<(), RegistryError> {
    let held = state.lock().await;
    let draft = held.draft(&held.history, latest)?;
    drop(held);
    let candidate = draft.check(deps, state, &Brought::new()).await?;
    let mut state = state.lock().await;
    let target = candidate.admit(deps, &state).await?;
    references::follow(deps, &mut state, target).await
}

/// Start the registry of a node that has followed a registration, on what it runs.
async fn start(
    deps: RegistryDeps,
    mut state: Mutex<State>,
) -> Result<Arc<Registry>, RegistryError> {
    let held = state.get_mut();
    settle::settle(&deps, held).await?;
    load_rollback_targets(&deps, held).await?;
    held.release();
    cleanup_artifacts(&deps, held).await;
    // Subscribed before the first view reads the set, so no change after it is missed.
    let mut secrets = deps.secrets.subscribe();
    let open = secrets.borrow_and_update().clone();
    let (views, _) = watch::channel(Arc::new(held.view(&deps, open)?));
    let registry = Arc::new(Registry {
        deps,
        state,
        views,
        secrets: secrets::Following::default(),
    });
    // Nothing stops a start on the way to what the node is to run.
    if let Err(error) = registry.catch_up(&CancellationToken::new()).await {
        tracing::warn!(%error, "this node starts behind the latest registration");
    }
    registry.secrets.start(Arc::downgrade(&registry), secrets);
    Ok(registry)
}

/// Load the rollback targets, as far as they load; settling has loaded or recovered every active
/// reference.
async fn load_rollback_targets(
    deps: &RegistryDeps,
    state: &mut State,
) -> Result<(), RegistryError> {
    let codes: BTreeSet<_> = state.referenced().collect();
    for code in codes {
        if state.loaded.contains_key(&code) {
            continue;
        }
        if let Ok(loaded) = recovery::load_referenced(deps, state, code).await? {
            state.loaded.insert(code, loaded);
        }
    }
    Ok(())
}
