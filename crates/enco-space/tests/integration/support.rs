//! Fixed identities, times and records: a decision reads them from its command, so tests state
//! them outright instead of drawing them from a clock or a generator.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use enco_core::{
    Creation, DateTime, Initiator, Member, NodeId, Registration, RegistrationId,
    RegistrationRecord, SessionId, SessionRef, Utc, WorkingDir,
};
use enco_space::{Command, CommandBody, Root};
use std::{collections::BTreeMap, fmt::Debug, str::FromStr};

/// The identity numbered `number`, the same on every run.
pub fn id<T>(number: u32) -> T
where
    T: FromStr,
    T::Err: Debug,
{
    format!("{number:026}").parse().unwrap()
}

/// The identity of the Session numbered `number`.
pub fn session(number: u32) -> SessionId {
    id(number)
}

/// The time `seconds` after the epoch.
pub fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap()
}

/// The creation record of Session `session`, created to run on `node`.
pub fn creation(session: u32, name: &str, parent: Option<SessionRef>, node: NodeId) -> Creation {
    Creation {
        id: id(session),
        name: name.parse().unwrap(),
        parent,
        created_at: at(i64::from(session)),
        node,
        profile: "default".parse().unwrap(),
        working_dir: WorkingDir::new(node, "/work".into()).unwrap(),
    }
}

/// The root `session` named `name`, created to run on `node`.
pub fn root(session: u32, name: &str, node: NodeId) -> Root {
    creation(session, name, None, node).try_into().unwrap()
}

/// The command numbered `number`.
pub fn command(number: u32, body: CommandBody) -> Command {
    Command {
        id: id(number),
        body,
    }
}

/// The member that founds the Space in these tests: node 100, named `mac`.
pub fn founder() -> Member {
    Member {
        node: id(100),
        name: "mac".parse().unwrap(),
    }
}

/// A command founding the Space with [`founder`].
pub fn found(number: u32) -> Command {
    let founder = founder();
    command(number, CommandBody::Found { founder })
}

/// A registration numbered `number` that brought no content.
pub fn registration(number: u64) -> Registration {
    let record = RegistrationRecord {
        id: RegistrationId(number),
        initiator: Initiator::Host,
        names: BTreeMap::new(),
        code: BTreeMap::new(),
        created_at: at(0),
    };
    Registration::new(record, Vec::new(), None).unwrap()
}
