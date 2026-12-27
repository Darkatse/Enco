//! The Sessions this node knows: listing them with where each is, and finding the one a name or an
//! ID leads to.
//!
//! This node has a row for every unarchived root of the Space, whichever node holds it, and for
//! each Session under one as far as its copy of the tree goes. The root directory answers for the
//! roots archived before this node had a row for them.
use super::{
    control, copies::StoppedCopies, forwarding::HeldUpInputs, roots, sessions, tree_commits,
};
use enco_core::{NodeId, SessionId, SessionName, SessionRecord};
use enco_kernel::{
    Elsewhere, KnownSession, SessionArchived, SessionLookupError, SessionSelector, StoreError,
    TreeCopy,
};
use enco_space::RootRecord;
use rusqlite::Connection;
use std::collections::BTreeMap;

type Lookup = Result<SessionRecord, SessionLookupError>;

/// What this node knows of the trees other nodes hold and its database does not record, by the
/// root of each.
pub(super) struct Troubles {
    /// Where this node's copies of some trees stopped.
    pub(super) stopped: StoppedCopies,
    /// The inputs for some trees that wait here.
    pub(super) held_up: HeldUpInputs,
}

/// Every Session the node `node` knows, in the order it got their rows, with where each is that
/// another node holds.
pub(super) fn all(
    connection: &Connection,
    node: NodeId,
    troubles: &Troubles,
) -> Result<Vec<KnownSession>, StoreError> {
    // Every Session of a tree is where its root is, so each tree is asked about once.
    let mut trees: BTreeMap<SessionId, Option<Elsewhere>> = BTreeMap::new();
    let mut known = Vec::new();
    for session in sessions::all(connection)? {
        let root = session.root;
        let elsewhere = match trees.get(&root) {
            Some(elsewhere) => elsewhere.clone(),
            None => {
                let elsewhere = tree_elsewhere(connection, node, root, troubles)?;
                trees.insert(root, elsewhere.clone());
                elsewhere
            }
        };
        known.push(KnownSession { session, elsewhere });
    }
    Ok(known)
}

/// Where the Session `id` is when another node than `node` holds it; none when this one does.
pub(super) fn elsewhere(
    connection: &Connection,
    node: NodeId,
    id: SessionId,
    troubles: &Troubles,
) -> Result<Option<Elsewhere>, StoreError> {
    let root = sessions::recorded(connection, id)?.root;
    tree_elsewhere(connection, node, root, troubles)
}

/// As [`elsewhere`], of every Session in the tree of `root`.
fn tree_elsewhere(
    connection: &Connection,
    node: NodeId,
    root: SessionId,
    troubles: &Troubles,
) -> Result<Option<Elsewhere>, StoreError> {
    let binding = sessions::recorded(connection, root)?.binding;
    if binding.node == node {
        return Ok(None);
    }
    let stopped = troubles.stopped.get(&root);
    let stopped = stopped.and_then(|copy| copy.reason_in(binding.epoch));
    Ok(Some(Elsewhere {
        holder: control::members::holder(connection, binding.node)?,
        copy: TreeCopy {
            until: tree_commits::last_at(connection, root)?,
            stopped: stopped.map(str::to_owned),
        },
        held_up: troubles.held_up.get(&root).cloned(),
    }))
}

/// Find the Session `selector` names, or why there is none.
pub(super) fn look_up(
    connection: &Connection,
    selector: &SessionSelector,
) -> Result<Lookup, StoreError> {
    match selector {
        SessionSelector::Id(id) => by_id(connection, *id),
        SessionSelector::Name(name) => by_name(connection, name),
    }
}

fn by_id(connection: &Connection, id: SessionId) -> Result<Lookup, StoreError> {
    if let Some(session) = sessions::get(connection, id)? {
        return Ok(Ok(session));
    }
    Ok(Err(match control::root(connection, id)? {
        Some(RootRecord {
            root,
            archived_at: Some(_),
            ..
        }) => roots::archived(connection, &root)?.into(),
        _ => SessionLookupError::Unknown(id.into()),
    }))
}

fn by_name(connection: &Connection, name: &SessionName) -> Result<Lookup, StoreError> {
    if let Some(session) = sessions::named(connection, name)? {
        return Ok(Ok(session));
    }
    let ids = sessions::archived_named(connection, name)?;
    let archived = !ids.is_empty() || control::was_root_name(connection, name)?;
    Ok(Err(if archived {
        SessionArchived {
            name: name.clone(),
            ids,
        }
        .into()
    } else {
        SessionLookupError::Unknown(name.clone().into())
    }))
}
