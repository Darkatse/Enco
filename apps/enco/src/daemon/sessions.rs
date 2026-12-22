//! The protocol commands that list Sessions and archive one, which also reach the roots other
//! nodes hold.
use super::CommandError;
use enco_core::{EventSource, SessionName, SessionRecord};
use enco_kernel::{Addressed, Kernel, RootElsewhere, SessionStatus};
use serde::Serialize;
use serde_json::{Value, json};

/// One entry of the owner's listing.
#[derive(Serialize)]
#[serde(untagged)]
enum Listed {
    /// A Session this node holds, with how its actor stands.
    Here(ListedSession),
    /// An unarchived root another node holds.
    Elsewhere(RootElsewhere),
}

/// A Session this node holds as the listing shows it: its record, with how its actor stands
/// beside the record's own fields.
#[derive(Serialize)]
struct ListedSession {
    #[serde(flatten)]
    session: SessionRecord,
    running: bool,
    waiting: Option<usize>,
    stopped: Option<String>,
}

impl From<SessionStatus> for ListedSession {
    fn from(status: SessionStatus) -> Self {
        let SessionStatus {
            session,
            running,
            waiting,
            stopped,
        } = status;
        Self {
            session,
            running,
            waiting,
            stopped,
        }
    }
}

impl Listed {
    fn name(&self) -> &SessionName {
        match self {
            Self::Here(listed) => &listed.session.name,
            Self::Elsewhere(root) => &root.name,
        }
    }
}

/// The unarchived Sessions, or the archived ones, in name order.
///
/// The unarchived listing also holds the roots other nodes hold. An archived root is listed
/// only on the node that holds its Log.
pub(super) async fn list(kernel: &Kernel, archived: bool) -> Result<Value, CommandError> {
    let status = kernel.status().await?;
    let here = status
        .sessions
        .into_iter()
        .filter(|status| status.session.archived_at.is_some() == archived)
        .map(|status| Listed::Here(status.into()));
    let elsewhere = status
        .roots_elsewhere
        .into_iter()
        .filter(|_| !archived)
        .map(Listed::Elsewhere);
    let mut listed: Vec<_> = here.chain(elsewhere).collect();
    listed.sort_by(|a, b| a.name().cmp(b.name()));
    Ok(json!(listed))
}

/// Archive the Session `name` addresses.
///
/// A root another node holds is archived by the control plane alone: the answer names the
/// root, and the node that holds it, while it is a member, stops it once it has applied the
/// archive.
pub(super) async fn archive(kernel: &Kernel, name: &str) -> Result<Value, CommandError> {
    Ok(match kernel.address(name).await? {
        Addressed::Here(session) => {
            json!({ "archived": kernel.archive(session.id, EventSource::Cli).await? })
        }
        Addressed::Elsewhere(root) => {
            kernel.archive_elsewhere(&root).await?;
            json!({ "archived_elsewhere": root })
        }
    })
}
