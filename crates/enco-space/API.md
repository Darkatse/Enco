<!-- Generated from rustdoc by `cargo xtask docs`. Do not edit. -->
# crate `enco_space`

`src/lib.rs`

What every node of a Space must compute alike: the commands to the control plane, how each
is decided, and how a node's own Sessions follow the decided state.

Each function reads only its arguments: no clock, no new identity, no storage. Agreeing on
the order of commands, storing them and writing the rows belong to the host.

- struct `Archive` — An archive as it was recorded: every halt it brings follows from it.
- enum `ArchiveRootRejection` — Why a request to archive a root was rejected.
- enum `Archived` — What accepting a request to archive a root did.
- struct `Command` — One request to the control plane, decided once, however often it arrives.
- enum `CommandBody` — What a command asks the control plane to record.
- struct `Control` — The control plane's records, folded from `ControlWrite` rows, as one value.
- enum `ControlWrite` — One row a decision adds to the control plane; the node writes it and folds it as it is.
- enum `CreateRootRejection` — Why a request to create a root was rejected.
- enum `Decided` — How the control plane decided one command, before its rows are folded.
- enum `Decision` — How the control plane decided a command, recorded once under the command's identity.
- enum `FoundRejection` — Why a founding command was rejected.
- struct `InvalidControlWrite` — A `ControlWrite` row that breaks what the control plane's tables keep themselves, as `Control::fold` lists it.
- enum `JoinRejection` — Why a node's request to join the Space was rejected.
- enum `Joined` — What accepting a node's request to join the Space did.
- struct `MemberRecord` — A node that is or was a member of the Space, and how it stands in it.
- enum `MemberState` — How a node stands in the Space.
- struct `NodeSession` — Alignment's view of one Session materialized on a node.
- enum `NodeSessionWrite` — One change alignment makes to a node's materialized Sessions; the node writes it as it is.
- struct `NodeSessions` — The Sessions materialized on one node: which exist, under which parent, and whether archived.
- struct `NotARoot` — A creation record that names a parent, or whose name has more than one segment.
- enum `Outcome` — What deciding one command yields before its rows are folded: an acceptance with rows, or a rejection with none.
- enum `RegisterRejection` — Why a registration offered to the control plane was rejected.
- struct `Removal` — The removal of a member.
- enum `RemoveMemberRejection` — Why a request to remove a member was rejected.
- enum `RemoveSecretRejection` — Why a request to remove a Space secret was rejected.
- enum `ResealRejection` — Why the values a change of the members carries, sealed anew, were rejected: the Space changed after they were prepared, so the change is prepared again.
- struct `Resealed` — A secret's value sealed anew for a change of the members: the same value, for other nodes.
- struct `Root` — A root Session's creation record: a `Creation` without a parent, named by one segment.
- struct `RootRecord` — One entry of the root directory: a root, and when it was archived.
- struct `Sealed` — A value sealed to members of the Space: one ciphertext each of them can open.
- struct `SecretRecord` — A secret's name as it is recorded: the Space's by the control plane, a node's own by that node.
- enum `SetReachabilityRejection` — Why a member's declaration of where it is reached was rejected.
- enum `SetSecretRejection` — Why a request to set a Space secret was rejected.
- struct `SpaceVersion` — The version of everything the nodes of one Space share: commands, decisions and their effect.
- enum `Violation` — One promise of a Space that the control plane, or a node's Sessions beside it, break.
- fn `align` — The changes that make `sessions` follow `control`; none when they already do.
- fn `violations` — Every promise the control plane and this node's Sessions break.
- const `SPACE_VERSION` — The version this code speaks, which founding a Space records.

## struct `Archive`

`src/sessions.rs`

```rust
pub struct Archive {
    pub top: enco_core::SessionRef,
    pub by: Option<enco_core::SessionRef>,
    pub at: enco_core::DateTime<enco_core::Utc>,
}
```

An archive as it was recorded: every halt it brings follows from it.

It is recorded where the archived Session's name was given out: a root's by the control plane,
a child's by the node that holds its parent.

- `top` — The archived Session, which takes its unarchived subtree with it.
- `by` — The Session that asked for it; absent when the owner did, who alone archives a root.
- `at` — The time it records.

### `Archive::halt`

```rust
pub fn halt(&self, session: SessionId) -> Event
```

The halt it brings to `session`, which is `top` or lies under it.

The halt comes from whoever recorded the archive, not from whoever asked for it: a root's
from the control plane, a child's from its parent. Under `top` it comes from the parent,
as a halt passed down the tree does. Its identity derives from `top` and the Session, so
the Inbox takes it once however often a node derives it.

Implements:

```rust
impl Clone for Archive
impl Debug for Archive
impl Eq for Archive
impl PartialEq for Archive
```

## enum `ArchiveRootRejection`

`src/command.rs`

```rust
pub enum ArchiveRootRejection {
    UnknownRoot,
}
```

Why a request to archive a root was rejected.

- `UnknownRoot` — The root directory holds no entry with this identity.

Implements:

```rust
impl Clone for ArchiveRootRejection
impl Copy for ArchiveRootRejection
impl Debug for ArchiveRootRejection
impl<'de> Deserialize<'de> for ArchiveRootRejection
impl Eq for ArchiveRootRejection
impl Hash for ArchiveRootRejection
impl PartialEq for ArchiveRootRejection
impl Serialize for ArchiveRootRejection
```

## enum `Archived`

`src/command.rs`

```rust
pub enum Archived {
    Now,
    Already,
}
```

What accepting a request to archive a root did.

- `Now` — The root's archive was recorded now.
- `Already` — The root was archived before; nothing was recorded.

Implements:

```rust
impl Clone for Archived
impl Copy for Archived
impl Debug for Archived
impl<'de> Deserialize<'de> for Archived
impl Eq for Archived
impl Hash for Archived
impl PartialEq for Archived
impl Serialize for Archived
```

## struct `Command`

`src/command.rs`

```rust
pub struct Command {
    pub id: enco_core::CommandId,
    pub body: CommandBody,
}
```

One request to the control plane, decided once, however often it arrives.

A command carries every time and identity its effect needs, so each node writes the same
records for it. What it carries agrees with itself by construction; a decision judges it only
against the records so far.

- `id` — Derived from what caused the command, or taken once per request and kept across retries.
- `body` — What it asks for.

### `Command::found`

```rust
pub fn found(founder: Member) -> Self
```

The command that founds a Space with `founder` as its first member, under the identity
every founding carries.

Implements:

```rust
impl Clone for Command
impl Debug for Command
impl<'de> Deserialize<'de> for Command
impl Eq for Command
impl Hash for Command
impl PartialEq for Command
impl Serialize for Command
```

## enum `CommandBody`

`src/command.rs`

```rust
pub enum CommandBody {
    Found {
        founder: enco_core::Member,
    },
    Join {
        member: enco_core::Member,
        secrets: std::collections::BTreeMap<enco_core::SecretName, Resealed>,
    },
    RemoveMember {
        node: enco_core::NodeId,
        at: enco_core::DateTime<enco_core::Utc>,
        secrets: std::collections::BTreeMap<enco_core::SecretName, Resealed>,
    },
    SetReachability {
        node: enco_core::NodeId,
        addresses: enco_core::Addresses,
        relay: Option<enco_core::Relay>,
    },
    CreateRoot {
        root: crate::Root,
        if_taken: enco_core::IfTaken,
    },
    ArchiveRoot {
        root: enco_core::SessionId,
        at: enco_core::DateTime<enco_core::Utc>,
    },
    Register(enco_core::Registration),
    SetSecret {
        name: enco_core::SecretName,
        sealed: Sealed,
    },
    RemoveSecret {
        name: enco_core::SecretName,
    },
}
```

What a command asks the control plane to record.

- `Found` — Found the Space: the first record of its control plane. Accepted while it is unfounded.
  - `founder` — The node that founds it, the Space's first member.
- `Join` — Make a node a member of the Space.

  Accepted when no member has its name or runs a relay at the URL its record declares, and
  the command carries every secret that holds a value, sealed anew to the members and the
  node. A node that is a member under the same record has joined already, and nothing is
  recorded. A node that was removed does not join again.
  - `member` — The node's record.
  - `secrets` — The value of every secret that holds one, by the secret's name.
- `RemoveMember` — Remove a member from the Space, releasing its name and its relay's URL.

  Accepted for a member that has no vote, when the command carries every secret that holds
  a value, sealed anew to the members that remain. A node removed before stays as it was
  removed, and nothing is recorded.
  - `node` — The member to remove.
  - `at` — The time the removal records.
  - `secrets` — The value of every secret that holds one, by the secret's name.
- `SetReachability` — Have a member declare where the others reach it: the addresses they dial, and the relay
  it runs.

  Accepted when the node is a member and no other member runs a relay at the same URL. A
  declaration that changes nothing records nothing.
  - `node` — The member whose record changes.
  - `addresses` — Where the other members dial it, in place of what it declared before.
  - `relay` — The relay it runs for the Space, in place of the one before; none when it runs none.
- `CreateRoot` — Give a name a root. Accepted unless the root's identity is already listed.
  - `root` — The root to list when the name is free, or when `if_taken` lets it take another.
  - `if_taken` — What to do when an unarchived root holds the name.
- `ArchiveRoot` — Archive a root, releasing its name. Accepted for every listed root.
  - `root` — The root to archive.
  - `at` — The time the archive records.
- `Register` — Record a registration. Accepted only when its number follows the latest one.
- `SetSecret` — Give a secret's name a new value. Accepted only when the value is sealed to exactly the
  members.
  - `name` — The secret's name.
  - `sealed` — The value, sealed by the node that set it.
- `RemoveSecret` — Remove a secret's value. Accepted only while the name holds one.
  - `name` — The secret's name.

Implements:

```rust
impl Clone for CommandBody
impl Debug for CommandBody
impl<'de> Deserialize<'de> for CommandBody
impl Eq for CommandBody
impl Hash for CommandBody
impl PartialEq for CommandBody
impl Serialize for CommandBody
```

## struct `Control`

`src/control.rs`

```rust
pub struct Control {
    /* private fields */
}
```

The control plane's records, folded from `ControlWrite` rows, as one value.

Unfounded until a `ControlWrite::Version` row is folded into `Control::default`. Commands
are decided against `&self` without mutation, and every state change enters through
`Control::fold`. Which commands were decided is not part of it: a batch takes that as input.

### `Control::from_writes`

`src/control/fold.rs`

```rust
pub fn from_writes(writes: impl IntoIterator<Item = ControlWrite>) -> Result<Self, InvalidControlWrite>
```

Fold `writes` in order into `Control::default`.

### `Control::fold`

`src/control/fold.rs`

```rust
pub fn fold(&mut self, write: ControlWrite) -> Result<(), InvalidControlWrite>
```

Fold one `ControlWrite` into `self`: the sole mutator of `Control`.

It keeps what the control plane's tables keep themselves: one founding, before every other
row; unique node identities, unique names and relay URLs among the members now, and only a
member without a vote removed; unique root identities, each archived at most once;
registrations in rising number order; secret versions above zero; values sealed only to
members, and sealed anew only while they are held. A row that breaks one of these fails
with `InvalidControlWrite`. The Space's other promises are the decisions' to keep, and
`violations` states them.

### `Control::is_founded`

```rust
pub fn is_founded(&self) -> bool
```

Whether the Space has been founded.

### `Control::roots`

```rust
pub fn roots(&self) -> impl Iterator<Item = &RootRecord>
```

The root directory, in identity order; empty before the Space is founded.

### `Control::root`

```rust
pub fn root(&self, root: SessionId) -> Option<&RootRecord>
```

One entry of the root directory; none when absent or before the Space is founded.

### `Control::members`

```rust
pub fn members(&self) -> impl Iterator<Item = &Member>
```

The Space's members now, in node-identity order; none before the Space is founded.

### `Control::member_records`

```rust
pub fn member_records(&self) -> impl Iterator<Item = &MemberRecord>
```

The record of every node that is or was a member, in node-identity order; none before the
Space is founded.

### `Control::registrations`

```rust
pub fn registrations(&self) -> &[Registration]
```

The accepted registrations, in registration-number order; empty before the first.

### `Control::latest_registration`

```rust
pub fn latest_registration(&self) -> Option<RegistrationId>
```

The latest accepted registration's number; none before the first.

### `Control::secrets`

```rust
pub fn secrets(&self) -> impl Iterator<Item = &SecretRecord>
```

Every secret's record, in name order; none before the Space is founded.

### `Control::secret`

```rust
pub fn secret(&self, name: &SecretName) -> Option<&SecretRecord>
```

One secret's record; none when never set or before the Space is founded.

### `Control::decide`

```rust
pub fn decide(&self, body: &CommandBody) -> Decided
```

Decide `body` against the records so far without mutating `self`.

### `Control::apply`

```rust
pub fn apply<'a>(&mut self, commands: impl IntoIterator<Item = &'a Command>, decided: &BTreeSet<CommandId>) -> Result<Vec<(CommandId, Decision, Vec<ControlWrite>)>, InvalidControlWrite>
```

Apply `commands` in order: decide each against the records as they then are, and fold
the rows its acceptance adds before deciding the next.

Returns each newly decided command's identity, decision and rows, in the order of
`commands`. A command in `decided`, or earlier in `commands`, is skipped: `decided` needs
to hold only the commands of this batch that were decided before. Fails only when a
decision adds a row that `Control::fold` refuses, which is a fault of this crate.

### `Control::founded_writes`

```rust
pub fn founded_writes(version: SpaceVersion, members: impl IntoIterator<Item = MemberRecord>, roots: impl IntoIterator<Item = RootRecord>, registrations: impl IntoIterator<Item = Registration>, secrets: impl IntoIterator<Item = SecretRecord>) -> Vec<ControlWrite>
```

The rows that rebuild a Space founded at `version` with these records, in the order
`Control::from_writes` takes them.

The version comes first, then the members, each root followed by its archive, the
registrations, and the secrets, each in the order given.

### `Control::writes`

```rust
pub fn writes(&self) -> Vec<ControlWrite>
```

The rows that rebuild this value when folded in order into `Control::default`; none
while unfounded.

A member's reachability changes and its removal, and a secret's reseals, are in their
records.

Implements:

```rust
impl Clone for Control
impl Debug for Control
impl Default for Control
impl Eq for Control
impl Hash for Control
impl PartialEq for Control
```

## enum `ControlWrite`

`src/control.rs`

```rust
pub enum ControlWrite {
    Version(crate::SpaceVersion),
    Member(crate::MemberRecord),
    RemoveMember {
        node: enco_core::NodeId,
        removal: crate::Removal,
    },
    Reachability {
        node: enco_core::NodeId,
        addresses: enco_core::Addresses,
        relay: Option<enco_core::Relay>,
    },
    Root(crate::Root),
    ArchiveRoot {
        root: enco_core::SessionId,
        at: enco_core::DateTime<enco_core::Utc>,
    },
    Registration(enco_core::Registration),
    Secret(SecretRecord),
    ResealSecret {
        name: enco_core::SecretName,
        sealed: crate::Sealed,
    },
}
```

One row a decision adds to the control plane; the node writes it and folds it as it is.

- `Version` — The Space's version, written once when it is founded.
- `Member` — The record of a new member: the founder, which votes, or a node that joined, which has no
  vote.

  Among the rows that rebuild a Space, every record as it is, a removed node's included.
- `RemoveMember` — The removal of a member without a vote, whose record stays and says so from now on.
  - `node` — The removed node.
  - `removal` — When, and the values it could open.
- `Reachability` — Where a member is reached from now on, in place of the addresses and relay it declared.
  - `node` — The member whose record changes.
  - `addresses` — Where the other members dial it.
  - `relay` — The relay it runs for the Space; none when it runs none.
- `Root` — A new entry of the root directory, not archived.
- `ArchiveRoot` — The archive of a listed root.
  - `root` — The archived root.
  - `at` — The time the archive records.
- `Registration` — A registration and the content it brought, now the latest.
- `Secret` — A secret's new value or its removal, in place of the name's earlier record.
- `ResealSecret` — A secret's value sealed anew, in place of the sealed value its record holds; the record
  keeps its version.
  - `name` — The secret's name.
  - `sealed` — The value, sealed to the members as the command leaves them.

Implements:

```rust
impl Clone for ControlWrite
impl Debug for ControlWrite
impl Eq for ControlWrite
impl Hash for ControlWrite
impl PartialEq for ControlWrite
```

## enum `CreateRootRejection`

`src/command.rs`

```rust
pub enum CreateRootRejection {
    AlreadyExists,
}
```

Why a request to create a root was rejected.

- `AlreadyExists` — A root with this identity is already in the root directory.

Implements:

```rust
impl Clone for CreateRootRejection
impl Copy for CreateRootRejection
impl Debug for CreateRootRejection
impl<'de> Deserialize<'de> for CreateRootRejection
impl Eq for CreateRootRejection
impl Hash for CreateRootRejection
impl PartialEq for CreateRootRejection
impl Serialize for CreateRootRejection
```

## enum `Decided`

`src/command.rs`

```rust
pub enum Decided {
    NotFounded,
    Found(Outcome<(), FoundRejection>),
    CreateRoot(Outcome<enco_core::SessionId, CreateRootRejection>),
    ArchiveRoot(Outcome<Archived, ArchiveRootRejection>),
    Register(Outcome<enco_core::RegistrationId, RegisterRejection>),
    Join(Outcome<Joined, JoinRejection>),
    RemoveMember(Outcome<(), RemoveMemberRejection>),
    SetReachability(Outcome<(), SetReachabilityRejection>),
    SetSecret(Outcome<u64, SetSecretRejection>),
    RemoveSecret(Outcome<(), RemoveSecretRejection>),
}
```

How the control plane decided one command, before its rows are folded.

Only `Outcome::Accepted` carries rows to write; `Self::NotFounded` and every rejection
carry none in their types.

- `NotFounded` — A command other than founding arrived before the Space was founded.
- `Found` — Founding the Space, with the rows of its version and of the founder as its first member.
- `CreateRoot` — Creating a root: the root to use, with the row that lists it when the command listed one.
- `ArchiveRoot` — Archiving a root, with the row of its archive when that was recorded now.
- `Register` — Offering a registration: the number it is recorded under, with the row that records it.
- `Join` — A node joining the Space, with its member row and every value sealed anew when it joined
  now.
- `RemoveMember` — Removing a member, with its removal and every value sealed anew when it was removed now.
- `SetReachability` — A member declaring where it is reached, with the row that records it when the declaration
  changes anything.
- `SetSecret` — Setting a Space secret: the version the value has, with the name's new record.
- `RemoveSecret` — Removing a Space secret's value, with the name's record that holds none.

### `Decided::into_parts`

```rust
pub fn into_parts(self) -> (Decision, Vec<ControlWrite>)
```

Split into the recorded `Decision` and the rows to write and fold.

Implements:

```rust
impl Clone for Decided
impl Debug for Decided
impl Eq for Decided
impl Hash for Decided
impl PartialEq for Decided
```

## enum `Decision`

`src/command.rs`

```rust
pub enum Decision {
    NotFounded,
    Found(Result<(), FoundRejection>),
    CreateRoot(Result<enco_core::SessionId, CreateRootRejection>),
    ArchiveRoot(Result<Archived, ArchiveRootRejection>),
    Register(Result<enco_core::RegistrationId, RegisterRejection>),
    Join(Result<Joined, JoinRejection>),
    RemoveMember(Result<(), RemoveMemberRejection>),
    SetReachability(Result<(), SetReachabilityRejection>),
    SetSecret(Result<u64, SetSecretRejection>),
    RemoveSecret(Result<(), RemoveSecretRejection>),
}
```

How the control plane decided a command, recorded once under the command's identity.

A command that arrives again changes nothing, and its sender reads the first decision.

- `NotFounded` — A command other than founding arrived before the Space was founded.
- `Found` — Founding the Space, which exists from this record on.
- `CreateRoot` — Creating a root: the root to use, which is the one the command listed, under its name or
  a numbered one, or the root that already held the name.
- `ArchiveRoot` — Archiving a root.
- `Register` — Offering a registration: the number it was recorded under, the one it carried.
- `Join` — A node joining the Space.
- `RemoveMember` — Removing a member, which is none from this record on or was none before.
- `SetReachability` — A member declaring where it is reached.
- `SetSecret` — Setting a Space secret: the version the value has, one more than the name's latest,
  starting at one.
- `RemoveSecret` — Removing a Space secret's value; the name keeps counting its versions.

Implements:

```rust
impl Clone for Decision
impl Debug for Decision
impl<'de> Deserialize<'de> for Decision
impl Eq for Decision
impl Hash for Decision
impl PartialEq for Decision
impl Serialize for Decision
```

## enum `FoundRejection`

`src/command.rs`

```rust
pub enum FoundRejection {
    AlreadyFounded,
}
```

Why a founding command was rejected.

- `AlreadyFounded` — A Space is founded once, and an earlier command already founded this one.

Implements:

```rust
impl Clone for FoundRejection
impl Copy for FoundRejection
impl Debug for FoundRejection
impl<'de> Deserialize<'de> for FoundRejection
impl Eq for FoundRejection
impl Hash for FoundRejection
impl PartialEq for FoundRejection
impl Serialize for FoundRejection
```

## struct `InvalidControlWrite`

`src/control.rs`

```rust
pub struct InvalidControlWrite(/* private field */);
```

A `ControlWrite` row that breaks what the control plane's tables keep themselves, as
`Control::fold` lists it.

Implements:

```rust
impl Clone for InvalidControlWrite
impl Debug for InvalidControlWrite
impl Display for InvalidControlWrite
impl Eq for InvalidControlWrite
impl Error for InvalidControlWrite
impl PartialEq for InvalidControlWrite
```

## enum `JoinRejection`

`src/command.rs`

```rust
pub enum JoinRejection {
    Removed,
    MemberDiffers,
    NameTaken,
    RelayTaken,
    Reseal(ResealRejection),
}
```

Why a node's request to join the Space was rejected.

- `Removed` — The node was removed from the Space, which nothing takes back.
- `MemberDiffers` — The node is already a member under a different record.
- `NameTaken` — Another member already holds the requested name.
- `RelayTaken` — Another member already runs a relay at the URL the record declares.
- `Reseal` — The values the command carries do not fit the Space as it is now.

Implements:

```rust
impl Clone for JoinRejection
impl Copy for JoinRejection
impl Debug for JoinRejection
impl<'de> Deserialize<'de> for JoinRejection
impl Eq for JoinRejection
impl Hash for JoinRejection
impl PartialEq for JoinRejection
impl Serialize for JoinRejection
```

## enum `Joined`

`src/command.rs`

```rust
pub enum Joined {
    Now,
    Already,
}
```

What accepting a node's request to join the Space did.

- `Now` — The node is a member from this record on, and every secret that holds a value is sealed
  to it as well.
- `Already` — The node was a member under the same record before; nothing was recorded.

Implements:

```rust
impl Clone for Joined
impl Copy for Joined
impl Debug for Joined
impl<'de> Deserialize<'de> for Joined
impl Eq for Joined
impl Hash for Joined
impl PartialEq for Joined
impl Serialize for Joined
```

## struct `MemberRecord`

`src/member.rs`

```rust
pub struct MemberRecord {
    pub member: enco_core::Member,
    pub state: MemberState,
}
```

A node that is or was a member of the Space, and how it stands in it.

Records are never dropped, since roots and registrations name the nodes they came from. A
removed node keeps its record and gives up its name and its relay's URL.

- `member` — What the node brought to the Space, with where it last declared to be reached.
- `state` — How it stands in the Space.

### `MemberRecord::current`

```rust
pub fn current(&self) -> Option<&Member>
```

The node as a member; none once it was removed.

Implements:

```rust
impl Clone for MemberRecord
impl Debug for MemberRecord
impl<'de> Deserialize<'de> for MemberRecord
impl Eq for MemberRecord
impl Hash for MemberRecord
impl PartialEq for MemberRecord
impl Serialize for MemberRecord
```

## enum `MemberState`

`src/member.rs`

```rust
pub enum MemberState {
    Voting,
    Following,
    Removed(Removal),
}
```

How a node stands in the Space.

- `Voting` — A member that votes on the order of commands, as the founder does.
- `Following` — A member that takes the commands in their order and has no vote, as a node that joins
  does.
- `Removed` — No member any more. It does not become one again: its machine joins as another node.

Implements:

```rust
impl Clone for MemberState
impl Debug for MemberState
impl<'de> Deserialize<'de> for MemberState
impl Eq for MemberState
impl Hash for MemberState
impl PartialEq for MemberState
impl Serialize for MemberState
```

## struct `NodeSession`

`src/sessions.rs`

```rust
pub struct NodeSession {
    pub parent: Option<enco_core::SessionId>,
    pub archived: bool,
}
```

Alignment's view of one Session materialized on a node.

- `parent` — The parent Session; absent for a root.
- `archived` — Whether this Session is archived.

Implements:

```rust
impl Clone for NodeSession
impl Copy for NodeSession
impl Debug for NodeSession
impl Eq for NodeSession
impl Hash for NodeSession
impl PartialEq for NodeSession
```

## enum `NodeSessionWrite`

`src/sessions.rs`

```rust
pub enum NodeSessionWrite {
    Archive {
        archive: Archive,
        sessions: Vec<enco_core::SessionId>,
    },
    Materialize(crate::Root),
}
```

One change alignment makes to a node's materialized Sessions; the node writes it as it is.

- `Archive` — The control plane archived a root: each Session the archive takes on this node gets the
  halt it brings, and its row is archived.
  - `archive` — The archive as the control plane recorded it.
  - `sessions` — The Sessions it takes, the root first.
- `Materialize` — An unarchived root created to run on this node gets its row from its record.

Implements:

```rust
impl Clone for NodeSessionWrite
impl Debug for NodeSessionWrite
impl Eq for NodeSessionWrite
impl PartialEq for NodeSessionWrite
```

## struct `NodeSessions`

`src/sessions.rs`

```rust
pub struct NodeSessions {
    /* private fields */
}
```

The Sessions materialized on one node: which exist, under which parent, and whether archived.

Each entry reflects one row of the node's `sessions` table, where a parent is another entry
on the same node and a root has none.

### `NodeSessions::new`

```rust
pub fn new(node: NodeId, sessions: impl IntoIterator<Item = (SessionId, NodeSession)>) -> Self
```

The Sessions materialized on `node`, each keyed by its identity.

### `NodeSessions::subtree`

```rust
pub fn subtree(&self, top: SessionId) -> Vec<SessionId>
```

`top` and every Session under it on this node, `top` first, depth first with siblings in
identity order; none when the node has no such Session.

### `NodeSessions::unarchived_subtree`

```rust
pub fn unarchived_subtree(&self, top: SessionId) -> Vec<SessionId>
```

The Sessions of `NodeSessions::subtree` that are not archived, which are those a halt or
an archive of `top` takes; none when `top` is archived.

Implements:

```rust
impl Clone for NodeSessions
impl Debug for NodeSessions
impl Eq for NodeSessions
impl PartialEq for NodeSessions
```

## struct `NotARoot`

`src/root.rs`

```rust
pub struct NotARoot(/* private field */);
```

A creation record that names a parent, or whose name has more than one segment.

Implements:

```rust
impl Debug for NotARoot
impl Display for NotARoot
impl Error for NotARoot
```

## enum `Outcome`

`src/command.rs`

```rust
pub enum Outcome<A, R> {
    Accepted {
        value: A,
        writes: Vec<crate::ControlWrite>,
    },
    Rejected(R),
}
```

What deciding one command yields before its rows are folded: an acceptance with rows, or a
rejection with none.

- `Accepted` — The command was accepted with decision `value` and rows `writes` to record and fold.
  - `value` — What accepting the command decided.
  - `writes` — The rows the acceptance adds to the control plane, in write order.
- `Rejected` — The command was rejected and changes no control-plane record.

### `Outcome::into_parts`

```rust
pub fn into_parts(self) -> (Result<A, R>, Vec<ControlWrite>)
```

Split into the recorded `Result<A, R>` decision and the rows to write; empty on rejection.

Implements:

```rust
impl<A: Clone, R: Clone> Clone for Outcome<A, R>
impl<A: Debug, R: Debug> Debug for Outcome<A, R>
impl<A: Eq, R: Eq> Eq for Outcome<A, R>
impl<A: Hash, R: Hash> Hash for Outcome<A, R>
impl<A: PartialEq, R: PartialEq> PartialEq for Outcome<A, R>
```

## enum `RegisterRejection`

`src/command.rs`

```rust
pub enum RegisterRejection {
    NotNext {
        latest: Option<enco_core::RegistrationId>,
    },
}
```

Why a registration offered to the control plane was rejected.

- `NotNext` — The registration's number does not follow the latest recorded one.
  - `latest` — The latest registration when the command was decided; absent before the first.

Implements:

```rust
impl Clone for RegisterRejection
impl Copy for RegisterRejection
impl Debug for RegisterRejection
impl<'de> Deserialize<'de> for RegisterRejection
impl Eq for RegisterRejection
impl Hash for RegisterRejection
impl PartialEq for RegisterRejection
impl Serialize for RegisterRejection
```

## struct `Removal`

`src/member.rs`

```rust
pub struct Removal {
    pub at: enco_core::DateTime<enco_core::Utc>,
    pub secrets: std::collections::BTreeMap<enco_core::SecretName, u64>,
}
```

The removal of a member.

- `at` — The time the removal records.
- `secrets` — Every Space secret that held a value then, with the value's version: the node could open
  it, and no later record takes that back.

### `Removal::still_known`

```rust
pub fn still_known<'a>(&self, secrets: impl IntoIterator<Item = &'a SecretRecord>) -> impl Iterator<Item = &'a SecretName>
```

The names among `secrets`, the Space's records, that still hold a value the removed node
could open: one neither replaced nor removed since.

Implements:

```rust
impl Clone for Removal
impl Debug for Removal
impl<'de> Deserialize<'de> for Removal
impl Eq for Removal
impl Hash for Removal
impl PartialEq for Removal
impl Serialize for Removal
```

## enum `RemoveMemberRejection`

`src/command.rs`

```rust
pub enum RemoveMemberRejection {
    UnknownMember,
    Votes,
    Reseal(ResealRejection),
}
```

Why a request to remove a member was rejected.

- `UnknownMember` — The Space has no record of a node with the identity.
- `Votes` — The member votes on the order of commands, and only one without a vote is removed.
- `Reseal` — The values the command carries do not fit the Space as it is now.

Implements:

```rust
impl Clone for RemoveMemberRejection
impl Copy for RemoveMemberRejection
impl Debug for RemoveMemberRejection
impl<'de> Deserialize<'de> for RemoveMemberRejection
impl Eq for RemoveMemberRejection
impl Hash for RemoveMemberRejection
impl PartialEq for RemoveMemberRejection
impl Serialize for RemoveMemberRejection
```

## enum `RemoveSecretRejection`

`src/command.rs`

```rust
pub enum RemoveSecretRejection {
    NoSecret,
}
```

Why a request to remove a Space secret was rejected.

- `NoSecret` — The secret holds no active value: it was never set or was already removed.

Implements:

```rust
impl Clone for RemoveSecretRejection
impl Copy for RemoveSecretRejection
impl Debug for RemoveSecretRejection
impl<'de> Deserialize<'de> for RemoveSecretRejection
impl Eq for RemoveSecretRejection
impl Hash for RemoveSecretRejection
impl PartialEq for RemoveSecretRejection
impl Serialize for RemoveSecretRejection
```

## enum `ResealRejection`

`src/command.rs`

```rust
pub enum ResealRejection {
    SecretsChanged,
    RecipientsMismatch,
}
```

Why the values a change of the members carries, sealed anew, were rejected: the Space changed
after they were prepared, so the change is prepared again.

- `SecretsChanged` — The secrets the command carries, with their versions, are not those that hold a value: a
  secret was set or removed after the command read them.
- `RecipientsMismatch` — A value is not sealed to exactly the members the change leaves.

Implements:

```rust
impl Clone for ResealRejection
impl Copy for ResealRejection
impl Debug for ResealRejection
impl<'de> Deserialize<'de> for ResealRejection
impl Eq for ResealRejection
impl Hash for ResealRejection
impl PartialEq for ResealRejection
impl Serialize for ResealRejection
```

## struct `Resealed`

`src/command.rs`

```rust
pub struct Resealed {
    pub version: u64,
    pub sealed: Sealed,
}
```

A secret's value sealed anew for a change of the members: the same value, for other nodes.

The node that prepares the change opens each value and seals it to the members the change
leaves, so exactly those can open every secret from the record that changes them.

- `version` — The version of the value that was sealed. Sealing a value anew does not change it.
- `sealed` — The value, sealed to the members the command leaves.

Implements:

```rust
impl Clone for Resealed
impl Debug for Resealed
impl<'de> Deserialize<'de> for Resealed
impl Eq for Resealed
impl Hash for Resealed
impl PartialEq for Resealed
impl Serialize for Resealed
```

## struct `Root`

`src/root.rs`

```rust
pub struct Root(/* private field */);
```

A root Session's creation record: a `Creation` without a parent, named by one segment.

The root directory holds nothing else, so no decision has to ask whether an entry is a root.

### `Root::id`

```rust
pub fn id(&self) -> SessionId
```

The root's identity.

### `Root::name`

```rust
pub fn name(&self) -> &SessionName
```

The root's name, one segment.

### `Root::creation`

```rust
pub fn creation(&self) -> &Creation
```

The record itself: where the root starts, and the node it was created to run on.

### `Root::reference`

```rust
pub fn reference(&self) -> SessionRef
```

The root's identity with its name, as its halt names it.

Implements:

```rust
impl Clone for Root
impl Debug for Root
impl<'de> Deserialize<'de> for Root
impl Eq for Root
impl Hash for Root
impl PartialEq for Root
impl Serialize for Root
impl TryFrom<Creation> for Root
```

## struct `RootRecord`

`src/root.rs`

```rust
pub struct RootRecord {
    pub root: Root,
    pub archived_at: Option<enco_core::DateTime<enco_core::Utc>>,
}
```

One entry of the root directory: a root, and when it was archived.

Entries are never removed. An archived root keeps its entry and gives up its name.

- `root` — The root's creation record.
- `archived_at` — The time its archive recorded; absent while it holds its name.

Implements:

```rust
impl Clone for RootRecord
impl Debug for RootRecord
impl Eq for RootRecord
impl Hash for RootRecord
impl PartialEq for RootRecord
```

## struct `Sealed`

`src/command.rs`

```rust
pub struct Sealed {
    pub to: std::collections::BTreeSet<enco_core::NodeId>,
    pub ciphertext: String,
}
```

A value sealed to members of the Space: one ciphertext each of them can open.

The node that sets the value seals it once, and every node keeps the ciphertext as it is.
Sealing is randomized, so two sealings of one value differ.

- `to` — The members that can open it.
- `ciphertext` — The sealed value, in the text form only a secrets store reads.

Implements:

```rust
impl Clone for Sealed
impl Debug for Sealed
impl<'de> Deserialize<'de> for Sealed
impl Eq for Sealed
impl Hash for Sealed
impl PartialEq for Sealed
impl Serialize for Sealed
```

## struct `SecretRecord`

`src/control.rs`

```rust
pub struct SecretRecord {
    pub name: enco_core::SecretName,
    pub version: u64,
    pub sealed: Option<crate::Sealed>,
}
```

A secret's name as it is recorded: the Space's by the control plane, a node's own by that node.

The name holds a value while `sealed` is present.

- `name` — The secret's name.
- `version` — How often the name was set or removed, so a version never repeats; one after the first set.
- `sealed` — The value, sealed to the nodes that can open it; none once it was removed.

Implements:

```rust
impl Clone for SecretRecord
impl Debug for SecretRecord
impl Eq for SecretRecord
impl Hash for SecretRecord
impl PartialEq for SecretRecord
```

## enum `SetReachabilityRejection`

`src/command.rs`

```rust
pub enum SetReachabilityRejection {
    UnknownMember,
    RelayTaken,
}
```

Why a member's declaration of where it is reached was rejected.

- `UnknownMember` — No member has the identity.
- `RelayTaken` — Another member already runs a relay at the URL.

Implements:

```rust
impl Clone for SetReachabilityRejection
impl Copy for SetReachabilityRejection
impl Debug for SetReachabilityRejection
impl<'de> Deserialize<'de> for SetReachabilityRejection
impl Eq for SetReachabilityRejection
impl Hash for SetReachabilityRejection
impl PartialEq for SetReachabilityRejection
impl Serialize for SetReachabilityRejection
```

## enum `SetSecretRejection`

`src/command.rs`

```rust
pub enum SetSecretRejection {
    RecipientsMismatch,
}
```

Why a request to set a Space secret was rejected.

- `RecipientsMismatch` — The value's recipients are not exactly the Space's current members.

Implements:

```rust
impl Clone for SetSecretRejection
impl Copy for SetSecretRejection
impl Debug for SetSecretRejection
impl<'de> Deserialize<'de> for SetSecretRejection
impl Eq for SetSecretRejection
impl Hash for SetSecretRejection
impl PartialEq for SetSecretRejection
impl Serialize for SetSecretRejection
```

## struct `SpaceVersion`

`src/version.rs`

```rust
pub struct SpaceVersion(pub u32);
```

The version of everything the nodes of one Space share: commands, decisions and their effect.

A host speaks one version, so commands and the values decisions read carry none; a Space
records the version of the host that founded it. It advances whenever a shared format or a
decision changes.

Implements:

```rust
impl Clone for SpaceVersion
impl Copy for SpaceVersion
impl Debug for SpaceVersion
impl Eq for SpaceVersion
impl Hash for SpaceVersion
impl PartialEq for SpaceVersion
impl Serialize for SpaceVersion
```

## enum `Violation`

`src/invariant.rs`

```rust
pub enum Violation {
    NameShared {
        name: enco_core::SessionName,
        roots: [enco_core::SessionId; 2],
    },
    Unmaterialized {
        root: enco_core::SessionId,
    },
    Unlisted {
        root: enco_core::SessionId,
    },
    RootUnderParent {
        root: enco_core::SessionId,
        parent: enco_core::SessionId,
    },
    ArchiveNotFollowed {
        root: enco_core::SessionId,
    },
    ArchivedWithoutRecord {
        root: enco_core::SessionId,
    },
    UnarchivedUnder {
        session: enco_core::SessionId,
        parent: enco_core::SessionId,
    },
    SecretRecipientsMismatch {
        name: enco_core::SecretName,
    },
    NoVoter,
}
```

One promise of a Space that the control plane, or a node's Sessions beside it, break.

- `NameShared` — Two unarchived roots hold one name.
  - `name` — What both roots are called.
  - `roots` — The two roots, in identity order.
- `Unmaterialized` — An unarchived root was created to run on this node, and the node has no row for it.
  - `root` — The root without a row.
- `Unlisted` — The node has a root row the directory does not list.
  - `root` — The unlisted row.
- `RootUnderParent` — The row of a listed root has a parent, so the rows under it need not form a tree.
  - `root` — The listed root.
  - `parent` — The parent its row names.
- `ArchiveNotFollowed` — The control plane archived a root, and its row on this node is not archived.
  - `root` — The archived root.
- `ArchivedWithoutRecord` — A root's row on this node is archived, and the control plane holds no archive of it.
  - `root` — The root archived only here.
- `UnarchivedUnder` — A Session's row is not archived while its parent's is.
  - `session` — The unarchived Session.
  - `parent` — Its archived parent.
- `SecretRecipientsMismatch` — A secret holds a value whose recipients are not exactly the members now.

  A value is sealed to the members when it is set, and a command that changes the members
  carries every value sealed anew to the members it leaves.
  - `name` — The secret's name.
- `NoVoter` — The Space is founded and no member votes, so no further command is ever decided.

Implements:

```rust
impl Clone for Violation
impl Debug for Violation
impl Eq for Violation
impl PartialEq for Violation
```

## fn `align`

`src/sessions.rs`

```rust
pub fn align(control: &crate::Control, sessions: &NodeSessions) -> Vec<NodeSessionWrite>
```

The changes that make `sessions` follow `control`; none when they already do.

It compares the two states and never asks which command changed them, so a node reaches the
same rows whether it applied the commands one by one, in batches, or installed a snapshot.
A root the control plane archived takes its unarchived subtree here with it. An unarchived
root created to run on this node gets a row; one archived before it had a row gets none, for
it never runs.

Every archive comes before any new row, so a name is released before another root takes it
and no two unarchived rows ever share one. Archives and new rows each go in the identity order
of their roots.

## fn `violations`

`src/invariant.rs`

```rust
pub fn violations(control: &crate::Control, sessions: &crate::NodeSessions) -> Vec<Violation>
```

Every promise the control plane and this node's Sessions break.

On a founded node it is empty after every batch the node applied and aligned. It is the one
statement of these promises, for whatever checks a node; what the control plane's tables keep
themselves, `Control::fold` keeps.

## const `SPACE_VERSION`

`src/version.rs`

```rust
pub const SPACE_VERSION: SpaceVersion = _;
```

The version this code speaks, which founding a Space records.
