//! `enco init`: prepare a home, founding its Space with this node as the first member.
use crate::{compose_root, paths::Paths};
use anyhow::{Context, Result, bail, ensure};
use enco_core::{Addresses, NodeName};
use enco_host::{Founder, SqliteStore, secrets::ensure_key_pair};
use enco_link::Keys;
use std::path::Path;
use tokio::io::AsyncWriteExt;

/// The template's timezone line, replaced by the detected zone.
const EXAMPLE_TIMEZONE: &str = "timezone = \"America/New_York\"";

/// The node list of the template's channel examples, replaced by this node's name.
const EXAMPLE_NODES: &str = "nodes = [\"my-node\"]";

/// Prepare the home without replacing existing intent, and found its Space when it is not
/// founded yet, with this node named `name` or, when none is given, after its host.
#[expect(
    clippy::print_stdout,
    reason = "printing the result is this command's interface"
)]
pub(crate) async fn init(paths: &Paths, name: Option<NodeName>) -> Result<()> {
    // The node is named first: a name that cannot be given leaves the home untouched.
    let node = node(paths, name).await?;
    tokio::fs::create_dir_all(paths.workspace()).await?;
    tokio::fs::create_dir_all(paths.profiles()).await?;
    tokio::fs::create_dir_all(paths.node()).await?;
    let template = include_str!("../../../examples/deepseek-gemini.toml");
    ensure!(
        template.matches(EXAMPLE_TIMEZONE).count() == 1,
        "the configuration template must contain `{EXAMPLE_TIMEZONE}` exactly once"
    );
    ensure!(
        template.contains(EXAMPLE_NODES),
        "the configuration template must contain `{EXAMPLE_NODES}`"
    );
    let timezone = iana_time_zone::get_timezone()
        .ok()
        .and_then(|name| name.parse::<enco_core::Tz>().ok());
    let line = timezone.map_or_else(
        || format!("# {EXAMPLE_TIMEZONE}  # Set your IANA time zone before starting Enco."),
        |zone| format!("timezone = \"{zone}\""),
    );
    let config = template
        .replacen(EXAMPLE_TIMEZONE, &line, 1)
        .replace(EXAMPLE_NODES, &format!("nodes = [\"{node}\"]"));
    if create_new(&paths.config(), config.as_bytes()).await? && timezone.is_none() {
        println!(
            "Could not detect an IANA time zone. Set timezone in {} before starting Enco.",
            paths.config().display()
        );
    }
    compose_root::sdk()?.write(&paths.home).await?;
    enco_host::development::Development::initialize(&paths.home).await?;
    println!(
        "Enco home: {}\nThis node: {node}\nEdit {}, then run `enco serve`. Set each secret it names, such as an API key, with `enco secret set <NAME>`; `enco status` lists those still missing. Then run `enco chat`.",
        paths.home.display(),
        paths.config().display()
    );
    Ok(())
}

/// This node's name in the home's Space, founding the Space first when it is not founded.
///
/// Founding names the node, then creates its keys, for receiving secrets and for its link to
/// other members, or takes those a crashed founding left; the founder declares no address. A
/// founded Space keeps the name it was founded with, since nodes are not renamed, and its node
/// is given no new key.
async fn node(paths: &Paths, requested: Option<NodeName>) -> Result<NodeName> {
    let founder = || {
        let name = match &requested {
            Some(name) => name.clone(),
            None => default_name()?,
        };
        let sealing_key = ensure_key_pair(&paths.secrets_key())?;
        let link = Keys::ensure(&paths.link_keys())?;
        anyhow::Ok(Founder {
            name,
            sealing_key,
            identity_key: link.identity_key,
            endpoint: link.endpoint,
            addresses: Addresses::default(),
        })
    };
    let held = SqliteStore::found(&paths.store(), founder).await?.name;
    if let Some(requested) = requested
        && requested != held
    {
        bail!(
            "this home's node is named {held}, and a node cannot be renamed; run `enco init` without --name"
        );
    }
    Ok(held)
}

/// The name of a node whose owner gave none: the one its host name suggests.
fn default_name() -> Result<NodeName> {
    let system = rustix::system::uname();
    let host = system.nodename().to_string_lossy();
    suggested_name(&host).with_context(|| {
        format!(
            "the host name {host} is not a node name; run `enco init --name <NAME>` with a name of {}",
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

/// Create a file unless it exists; return whether it was created.
async fn create_new(path: &Path, bytes: &[u8]) -> Result<bool> {
    match tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .await
    {
        Ok(mut file) => {
            file.write_all(bytes).await?;
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e).with_context(|| format!("create {}", path.display())),
    }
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
