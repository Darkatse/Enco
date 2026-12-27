//! What `enco init` and `enco join` both do with a home: preparing it, naming its node, and
//! creating the node's keys.
use crate::paths::Paths;
use anyhow::{Context, Result};
use enco_core::{Addresses, MemberKind, NodeName};
use enco_host::{Entrant, OpenStoreError, secrets::ensure_key_pair};
use enco_link::Keys;

/// Prepare the directories and bundled SDK of a full node's home, which initializing and joining
/// both need. A witness has none of them.
///
/// The configuration template is not written here: it belongs to founding, which `enco init`
/// does.
pub(crate) async fn prepare(paths: &Paths) -> Result<()> {
    tokio::fs::create_dir_all(paths.workspace()).await?;
    tokio::fs::create_dir_all(paths.profiles()).await?;
    tokio::fs::create_dir_all(paths.node()).await?;
    crate::full_node::sdk()?.write(&paths.home).await?;
    enco_host::development::Development::initialize(&paths.home).await?;
    Ok(())
}

/// What a full node brings to its Space: named `requested` or, when none is given, after its
/// host, with the keys its home holds, and declaring no address.
///
/// The name is resolved first, so a name that cannot be given creates no key file. Each key
/// file already there is used as it is and never replaced, so this can run again after a crash.
pub(crate) fn full_node(paths: &Paths, requested: Option<&NodeName>) -> Result<Entrant> {
    let name = name(requested)?;
    let sealing_key = ensure_key_pair(&paths.secrets_key())?;
    entrant(paths, name, MemberKind::full(sealing_key))
}

/// What a witness brings to its Space: as [`full_node`], without a key pair for receiving secrets,
/// which it never does.
pub(crate) fn witness(paths: &Paths, requested: Option<&NodeName>) -> Result<Entrant> {
    entrant(paths, name(requested)?, MemberKind::Witness)
}

fn entrant(paths: &Paths, name: NodeName, kind: MemberKind) -> Result<Entrant> {
    let link = Keys::ensure(&paths.link_keys())?;
    Ok(Entrant {
        name,
        kind,
        identity_key: link.identity_key,
        endpoint: link.endpoint,
        addresses: Addresses::default(),
    })
}

/// A node is not renamed: fails when `requested` is not the name `held` that the home's node
/// has in its Space.
pub(crate) fn not_renamed(held: &NodeName, requested: &NodeName) -> Result<()> {
    if requested != held {
        anyhow::bail!(
            "this home's node is named {held}, and a node cannot be renamed; run without --name"
        );
    }
    Ok(())
}

/// The error with the step that resolves it, when it is a store error that has one.
pub(crate) fn guided(error: anyhow::Error) -> anyhow::Error {
    let step = match error.downcast_ref::<OpenStoreError>() {
        Some(OpenStoreError::NotFounded) => "run `enco init` to initialize this home first",
        Some(OpenStoreError::JoinUnfinished) => "run `enco join <TICKET>` again",
        Some(OpenStoreError::CreatedToJoin) => "this node joined its Space; run `enco serve`",
        Some(OpenStoreError::CreatedToFound) => {
            "a node joins with a home of its own: set ENCO_HOME to another directory"
        }
        Some(OpenStoreError::Removed) => {
            "to join again, run `enco join` with ENCO_HOME set to another directory"
        }
        _ => return error,
    };
    anyhow::anyhow!("{error}; {step}")
}

/// The name `requested` or, when the owner gave none, the one the host name suggests.
fn name(requested: Option<&NodeName>) -> Result<NodeName> {
    if let Some(name) = requested {
        return Ok(name.clone());
    }
    let system = rustix::system::uname();
    let host = system.nodename().to_string_lossy();
    suggested_name(&host).with_context(|| {
        format!(
            "the host name {host} is not a node name; give this node a name with `--name <NAME>`, of {}",
            NodeName::RULE
        )
    })
}

/// The node name a host name suggests: its part before the first dot, lowercased, when that
/// follows the naming rule.
fn suggested_name(host: &str) -> Option<NodeName> {
    let first = host.split_once('.').map_or(host, |(first, _)| first);
    first.to_lowercase().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_suggests_its_first_label_lowercased() {
        let suggested = |host| suggested_name(host).map(|name| name.to_string());
        assert_eq!(suggested("Studio-Mac.local").as_deref(), Some("studio-mac"));
        assert_eq!(suggested("vps").as_deref(), Some("vps"));
        assert_eq!(suggested("my_box.lan"), None);
        assert_eq!(suggested(""), None);
    }
}
