//! The Sessions this node knows: listing them, and finding the one a name or an ID leads to.
//!
//! This node's rows answer for the Sessions it holds, and the root directory for the roots that
//! have no row here.
use super::{control, roots, sessions};
use enco_core::{NodeId, SessionId, SessionName, SessionRecord};
use enco_kernel::{Located, SessionArchived, SessionLookupError, SessionSelector, StoreError};
use enco_space::RootRecord;
use rusqlite::Connection;

type Lookup = Result<Located<SessionRecord>, SessionLookupError>;

/// Every Session the node `node` holds, in creation order, then the unarchived roots other nodes
/// hold.
pub(super) fn all(
    connection: &Connection,
    node: NodeId,
) -> Result<Vec<Located<SessionRecord>>, StoreError> {
    let here = sessions::all(connection)?.into_iter().map(Located::Here);
    let elsewhere = control::roots_elsewhere(connection, node)?.into_iter();
    Ok(here.chain(elsewhere.map(Located::Elsewhere)).collect())
}

/// Find the Session `selector` names, as the node `node` knows it, or why there is none.
pub(super) fn look_up(
    connection: &Connection,
    node: NodeId,
    selector: &SessionSelector,
) -> Result<Lookup, StoreError> {
    match selector {
        SessionSelector::Id(id) => by_id(connection, node, *id),
        SessionSelector::Name(name) => by_name(connection, node, name),
    }
}

fn by_id(connection: &Connection, node: NodeId, id: SessionId) -> Result<Lookup, StoreError> {
    if let Some(session) = sessions::get(connection, id)? {
        return Ok(Ok(Located::Here(session)));
    }
    let elsewhere = control::roots_elsewhere(connection, node)?;
    if let Some(root) = elsewhere.into_iter().find(|root| root.id == id) {
        return Ok(Ok(Located::Elsewhere(root)));
    }
    Ok(Err(match control::root(connection, id)? {
        Some(RootRecord {
            root,
            archived_at: Some(_),
        }) => roots::archived(connection, &root)?.into(),
        _ => SessionLookupError::Unknown(id.into()),
    }))
}

fn by_name(
    connection: &Connection,
    node: NodeId,
    name: &SessionName,
) -> Result<Lookup, StoreError> {
    if let Some(session) = sessions::named(connection, name)? {
        return Ok(Ok(Located::Here(session)));
    }
    let root = name.segments().next();
    let elsewhere = control::roots_elsewhere(connection, node)?;
    if let Some(held) = elsewhere
        .into_iter()
        .find(|held| Some(held.name.as_str()) == root)
    {
        // The root is not what a name under it names.
        return Ok(if name.is_root() {
            Ok(Located::Elsewhere(held))
        } else {
            Err(SessionLookupError::HeldElsewhere(held))
        });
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
