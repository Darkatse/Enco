use crate::{DateTime, Epoch, NodeId, SessionId, Utc};
use serde::{Deserialize, Serialize};

/// Profile selected when a Session is created; every node configuration must define it.
pub const DEFAULT_PROFILE: &str = "default";

/// Name of the root Session that the owner's messages go to when they name no other.
pub const MAIN_SESSION: &str = "main";

/// A Session's stable identity with its resolved name for inspection.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionRef {
    /// Identity used by the Session's durable records.
    pub id: SessionId,
    /// Human-readable name resolved by the record owner.
    pub name: crate::SessionName,
}

/// Persistent Session identity, execution binding, selected profile and working directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRecord {
    /// Identity joining the Session’s Inbox, Log and execution binding.
    pub id: SessionId,
    /// Human-readable full name, unique among unarchived Sessions.
    pub name: crate::SessionName,
    /// The root of the tree it is in, itself for a root.
    pub root: SessionId,
    /// Parent fixed at creation; absent for a root Session.
    pub parent: Option<SessionRef>,
    /// Creation time in UTC.
    pub created_at: DateTime<Utc>,
    /// The hold of the tree it was created in.
    pub created_in: Epoch,
    /// Time this Session stopped accepting inputs; absent while unarchived.
    pub archived_at: Option<DateTime<Utc>>,
    /// Whether the Log has ended: the Session took the halt of its archive, and nothing is
    /// appended after that.
    pub log_ended: bool,
    /// Who executes this Session: the Binding of its root, which holds for the whole tree.
    pub binding: Binding,
    /// Name of the configuration selected at the next Round boundary.
    pub profile: crate::ProfileName,
    /// Working directory sampled at the next Round boundary.
    pub working_dir: crate::WorkingDir,
}

/// What the authority over a Session's name records when it creates the Session: its identity
/// and where it starts.
///
/// A root's authority is the root directory; a child's is its parent's Log. The same authority
/// records its archive, and every other change is a fact of the Session's own Log.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Creation {
    /// Identity joining the Session's Inbox, Log and execution binding.
    pub id: SessionId,
    /// Full name, unique among unarchived Sessions when it was created.
    pub name: crate::SessionName,
    /// The parent, absent for a root.
    pub parent: Option<SessionRef>,
    /// Creation time in UTC.
    pub created_at: DateTime<Utc>,
    /// Who held its tree then, and so executes it first.
    pub binding: Binding,
    /// The profile it starts with.
    pub profile: crate::ProfileName,
    /// The working directory it starts with.
    pub working_dir: crate::WorkingDir,
}

/// What creating a root does when an unarchived root already holds its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IfTaken {
    /// Use the root that holds the name; nothing is listed.
    Reuse,
    /// List the new root under the first of `name-2`, `name-3`, … that is free.
    Suffix,
}

impl SessionRecord {
    /// The Session's identity with its name, as other records name it.
    pub fn reference(&self) -> SessionRef {
        SessionRef {
            id: self.id,
            name: self.name.clone(),
        }
    }

    /// Apply one input the Session consumed, or will consume: only a command acting on the
    /// Session changes its row.
    ///
    /// The same function folds the Log into the committed view and the pending Inbox into the
    /// effective view, so the two views cannot disagree about what a command does.
    pub fn consume(&mut self, event: &crate::EventBody) {
        match event {
            crate::EventBody::SetProfile { profile } => self.profile = profile.clone(),
            crate::EventBody::SetWorkingDir { working_dir } => {
                self.working_dir = working_dir.clone();
            }
            crate::EventBody::CancelSchedule { .. }
            | crate::EventBody::PluginRolledBack { .. }
            | crate::EventBody::UserMessage { .. }
            | crate::EventBody::Reminder { .. }
            | crate::EventBody::Backtrack { .. }
            | crate::EventBody::SessionMessage(..)
            | crate::EventBody::ChildRunEnded { .. }
            | crate::EventBody::Fork(..)
            | crate::EventBody::WorkCutOff { .. }
            | crate::EventBody::Contact(..)
            | crate::EventBody::Compact
            | crate::EventBody::Halt(..)
            | crate::EventBody::Roam { .. } => {}
        }
    }

    /// Apply one fact of the Session's own Log.
    pub fn apply(&mut self, body: &crate::EntryBody) {
        match body {
            crate::EntryBody::EventConsumed { event } => self.consume(&event.body),
            crate::EntryBody::HolderChanged { working_dir, .. } => {
                self.working_dir = working_dir.clone();
            }
            _ => {}
        }
        self.log_ended |= body.ends_log();
    }

    /// The materialized row: the creation record, the recorded archive and the Session's own Log,
    /// in the tree of `root`, executed as `binding` says.
    pub fn fold<'a>(
        creation: &Creation,
        root: SessionId,
        binding: Binding,
        archived_at: Option<DateTime<Utc>>,
        log: impl IntoIterator<Item = &'a crate::EntryBody>,
    ) -> Self {
        let mut row = Self {
            id: creation.id,
            name: creation.name.clone(),
            root,
            parent: creation.parent.clone(),
            created_at: creation.created_at,
            created_in: creation.binding.epoch,
            archived_at,
            log_ended: false,
            binding,
            profile: creation.profile.clone(),
            working_dir: creation.working_dir.clone(),
        };
        for body in log {
            row.apply(body);
        }
        row
    }
}

/// Who executes a root with every Session under it: the node that holds the tree, and which of the
/// tree's holds this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Binding {
    /// The node that holds the tree: it alone appends to the Logs of its Sessions.
    pub node: NodeId,
    /// Which hold of the tree this is, which every Log position the node appends carries.
    pub epoch: Epoch,
}

impl Binding {
    /// The Binding a root starts with: held by `node`, which it was created to run on, at epoch
    /// one.
    pub fn first(node: NodeId) -> Self {
        Self {
            node,
            epoch: Epoch(1),
        }
    }

    /// The Binding that follows this one: held by `node`.
    pub fn next(self, node: NodeId) -> Self {
        Self {
            node,
            epoch: Epoch(self.epoch.0 + 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntryBody, Event, EventBody, EventId, EventSource, ProfileName, WorkingDir};

    fn creation() -> Creation {
        let node = NodeId::new();
        Creation {
            id: SessionId::new(),
            name: "main".parse().unwrap(),
            parent: None,
            created_at: Utc::now(),
            binding: Binding::first(node),
            profile: "default".parse().unwrap(),
            working_dir: WorkingDir::new(node, "/start".into()).unwrap(),
        }
    }

    fn event(session: SessionId, body: EventBody) -> Event {
        Event {
            id: EventId::new(),
            session,
            source: EventSource::Cli,
            body,
            received_at: Utc::now(),
        }
    }

    fn profile(name: &str) -> EventBody {
        EventBody::SetProfile {
            profile: name.parse::<ProfileName>().unwrap(),
        }
    }

    fn directory(node: NodeId, path: &str) -> EventBody {
        EventBody::SetWorkingDir {
            working_dir: WorkingDir::new(node, path.into()).unwrap(),
        }
    }

    fn message() -> EventBody {
        EventBody::UserMessage {
            text: "hello".into(),
            attachments: vec![],
            unviewable: vec![],
            earlier: vec![],
            quote: None,
        }
    }

    /// The effective view is the committed fold continued over the pending Inbox, and consuming
    /// the pending Inbox makes the committed view what the effective view was, at every split.
    #[test]
    fn consuming_the_pending_inbox_commits_exactly_the_effective_view() {
        let creation = creation();
        let (binding, root) = (creation.binding, creation.id);
        let node = binding.node;
        let inputs: Vec<_> = [
            profile("research"),
            message(),
            directory(node, "/project"),
            profile("default"),
            message(),
            directory(node, "/other"),
        ]
        .into_iter()
        .map(|body| event(creation.id, body))
        .collect();
        for split in 0..=inputs.len() {
            let (consumed, pending) = inputs.split_at(split);
            let log: Vec<_> = consumed
                .iter()
                .map(|event| EntryBody::EventConsumed {
                    event: event.clone(),
                })
                .collect();
            let committed = SessionRecord::fold(&creation, root, binding, None, &log);
            let mut effective = committed.clone();
            for event in pending {
                effective.consume(&event.body);
            }
            let all: Vec<_> = inputs
                .iter()
                .map(|event| EntryBody::EventConsumed {
                    event: event.clone(),
                })
                .collect();
            assert_eq!(
                SessionRecord::fold(&creation, root, binding, None, &all),
                effective
            );
        }
        let last = SessionRecord::fold(
            &creation,
            root,
            binding,
            None,
            &inputs
                .iter()
                .map(|event| EntryBody::EventConsumed {
                    event: event.clone(),
                })
                .collect::<Vec<_>>(),
        );
        assert_eq!(last.profile.as_str(), "default");
        assert_eq!(last.working_dir.path(), std::path::Path::new("/other"));
    }

    /// The Log ends with the halt of the Session's archive, not with any other halt, and not
    /// before the Session took it.
    #[test]
    fn a_log_ends_once_its_session_took_the_halt_of_its_archive() {
        let creation = creation();
        let (binding, root) = (creation.binding, creation.id);
        let top = SessionRef {
            id: SessionId::new(),
            name: "main".parse().unwrap(),
        };
        let halt = |id| Event {
            id,
            ..event(
                creation.id,
                EventBody::Halt(crate::Halt {
                    root: top.clone(),
                    by: None,
                }),
            )
        };
        let owners = halt(EventId::new());
        let archives = EventId::halt_at(EventId::archive_halt(top.id), top.id, creation.id);
        let archives = halt(archives);
        let row = |events: &[&Event]| {
            let log: Vec<_> = events
                .iter()
                .map(|event| EntryBody::EventConsumed {
                    event: (*event).clone(),
                })
                .collect();
            SessionRecord::fold(&creation, root, binding, None, &log)
        };
        let mut halted = row(&[&owners]);
        assert!(!halted.log_ended);
        halted.consume(&archives.body);
        assert!(!halted.log_ended);
        assert!(row(&[&owners, &archives]).log_ended);
    }
}
