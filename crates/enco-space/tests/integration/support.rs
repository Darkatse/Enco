//! Fixed identities, times and records: a decision reads them from its command, so tests state
//! them outright instead of drawing them from a clock or a generator.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use enco_core::{
    AbsenceId, Addresses, Binding, Creation, DateTime, EndpointId, Epoch, HolderChangeCause,
    IdentityKey, Initiator, Member, MemberKind, NodeId, Registration, RegistrationId, Relay,
    RelayCertificate, Sealed, SealingKey, SecretName, SessionId, SessionRef, TakeoverBy, Uptime,
    Utc, WorkingDir,
};
use enco_space::{Command, CommandBody, MemberRecord, MemberState, RelayChange, Resealed, Root};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Debug,
    str::FromStr,
};

/// The identity numbered `number`, the same on every run.
pub fn id<T>(number: u32) -> T
where
    T: FromStr,
    T::Err: Debug,
{
    // The models ask for identities in every state, and `format!` would be a fifth of their work.
    let mut digits = [b'0'; 26];
    let mut rest = number;
    for digit in digits.iter_mut().rev() {
        *digit += u8::try_from(rest % 10).unwrap();
        rest /= 10;
    }
    std::str::from_utf8(&digits).unwrap().parse().unwrap()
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
        binding: Binding::first(node),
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
    member(100, "mac")
}

/// The record of `member` while it votes, as the founder does.
pub fn voting(member: Member) -> MemberRecord {
    MemberRecord {
        member,
        state: MemberState::Voting,
        absences: Vec::new(),
    }
}

/// The record of `member` while it follows, as a node that joined does.
pub fn following(member: Member) -> MemberRecord {
    MemberRecord {
        member,
        state: MemberState::Following,
        absences: Vec::new(),
    }
}

/// The member `node` named `name`; its keys are text no decision reads, and it declares no
/// address.
pub fn member(node: u32, name: &str) -> Member {
    Member {
        node: id(node),
        name: name.parse().unwrap(),
        kind: MemberKind::full(SealingKey::new(format!("key of {name}"))),
        identity_key: IdentityKey::new(format!("identity key of {name}")),
        endpoint: EndpointId::new(format!("endpoint of {name}")),
        addresses: Default::default(),
        relay: None,
    }
}

/// The witness `node` named `name`, otherwise as [`member`] gives one.
pub fn witness(node: u32, name: &str) -> Member {
    Member {
        kind: MemberKind::Witness,
        ..member(node, name)
    }
}

/// A relay at `url` with a deterministic text certificate.
pub fn relay(url: &str) -> Relay {
    Relay {
        url: url.parse().unwrap(),
        certificate: RelayCertificate::new(format!("cert of {url}")),
    }
}

/// A command numbered `number` naming `voters` as those that vote.
pub fn set_voters(number: u32, voters: &[u32]) -> Command {
    let voters = voters.iter().map(|voter| id(*voter)).collect();
    command(number, CommandBody::SetVoters { voters })
}

/// A command numbered `number` having `node` declare `addresses`, `relay` and `uptime` of itself.
pub fn update_member(
    number: u32,
    node: u32,
    addresses: Option<&[&str]>,
    relay: RelayChange<Relay>,
    uptime: Option<Uptime>,
) -> Command {
    let node = id(node);
    let addresses = addresses.map(self::addresses);
    command(
        number,
        CommandBody::UpdateMember {
            node,
            addresses,
            relay,
            uptime,
        },
    )
}

/// The addresses `texts` spell.
pub fn addresses(texts: &[&str]) -> Addresses {
    Addresses::new(texts.iter().map(|address| address.parse().unwrap())).unwrap()
}

/// The value command `number` sets, sealed to `nodes`.
pub fn sealed(number: u32, nodes: &[u32]) -> Sealed {
    Sealed {
        to: nodes
            .iter()
            .map(|node| id(*node))
            .collect::<BTreeSet<NodeId>>(),
        ciphertext: format!("sealed by command {number}"),
    }
}

/// A command numbered `number` setting the secret `name` to [`sealed`]`(number, nodes)`.
pub fn set_secret(number: u32, name: &str, nodes: &[u32]) -> Command {
    let (name, sealed) = (secret(name), sealed(number, nodes));
    command(number, CommandBody::SetSecret { name, sealed })
}

/// A command numbered `number` removing the secret `name`.
pub fn remove_secret(number: u32, name: &str) -> Command {
    let name = secret(name);
    command(number, CommandBody::RemoveSecret { name })
}

/// Each of `secrets`, a name and the version of its value, as command `number` carries it
/// sealed anew to `nodes`.
fn resealed(number: u32, secrets: &[(&str, u64)], nodes: &[u32]) -> BTreeMap<SecretName, Resealed> {
    let resealed = |(name, version): &(&str, u64)| {
        let sealed = sealed(number, nodes);
        (
            secret(name),
            Resealed {
                version: *version,
                sealed,
            },
        )
    };
    secrets.iter().map(resealed).collect()
}

/// A command numbered `number` having `member` join, with each of `secrets`, a name and the
/// version of its value, sealed anew to `nodes`.
pub fn join(number: u32, member: Member, secrets: &[(&str, u64)], nodes: &[u32]) -> Command {
    let secrets = resealed(number, secrets, nodes);
    command(number, CommandBody::Join { member, secrets })
}

/// A command numbered `number` removing member `node`, with each of `secrets`, a name and the
/// version of its value, sealed anew to `nodes`.
pub fn remove_member(number: u32, node: u32, secrets: &[(&str, u64)], nodes: &[u32]) -> Command {
    let body = CommandBody::RemoveMember {
        node: id(node),
        at: at(i64::from(number)),
        secrets: resealed(number, secrets, nodes),
    };
    command(number, body)
}

/// Record that nothing was heard from `node`.
pub fn begin_absence(number: u32, node: u32) -> Command {
    let (node, since) = (id(node), at(i64::from(number)));
    command(number, CommandBody::BeginAbsence { node, since })
}

/// The absence of `node` that is its `which`th.
pub fn absence(node: u32, which: u64) -> AbsenceId {
    AbsenceId {
        node: id(node),
        number: which,
    }
}

pub fn end_absence(number: u32, absence: AbsenceId) -> Command {
    let at = at(i64::from(number));
    command(number, CommandBody::EndAbsence { absence, at })
}

/// Take the tree of the root 10 over at `to` from the hold `held`, whose node is in `absence`.
pub fn take_over(number: u32, held: u64, to: u32, absence: AbsenceId) -> Command {
    let body = CommandBody::ChangeHolder {
        root: session(10),
        held: Epoch(held),
        to: id(to),
        cause: HolderChangeCause::Takeover {
            by: TakeoverBy::Absence { absence },
        },
    };
    command(number, body)
}

/// The secret name `name`.
pub fn secret(name: &str) -> SecretName {
    name.parse().unwrap()
}

/// A command founding the Space with [`founder`].
pub fn found(number: u32) -> Command {
    let founder = founder();
    command(number, CommandBody::Found { founder })
}

/// A registration numbered `number` that the founder offered and that changes nothing.
pub fn registration(number: u64) -> Registration {
    Registration {
        id: RegistrationId(number),
        node: founder().node,
        initiator: Initiator::Host,
        plugins: BTreeMap::new(),
        configuration: None,
        instructions: BTreeMap::new(),
        created_at: at(0),
    }
}
