<!-- Generated from rustdoc by `cargo xtask docs`. Do not edit. -->
# crate `enco_space`

`src/lib.rs`

What every node of a Space must compute alike: the commands to the control plane, how each
is decided, and how a node's own rows follow the decided state.

Each function reads only its arguments: no clock, no new identity, no storage. Agreeing on
the order of commands, storing them and writing the rows belong to the host.

- struct `ArchivedWithRoot` — One Session that a root's archive takes: the fact its halt and its row's archive time derive from.
- struct `Command` — One request to the control plane, decided once, however often it arrives.
- enum `CommandBody` — What a command asks the control plane to record.
- struct `Control` — The control-plane facts that decisions read, as one value.
- enum `ControlWrite` — One row a decision adds to the control plane; the node writes it as it is.
- struct `Decided` — What applying a command for the first time gives a node to write.
- enum `Decision` — How the control plane decided a command: what accepting it recorded, or why it was rejected.
- struct `Listing` — One entry of the root directory: a root, and when it was archived.
- struct `Local` — The skeleton of one node's Session rows: which exist, under which parent, and which are archived.
- enum `LocalWrite` — One change alignment makes to a node's own rows; the node writes it as it is.
- struct `NotARoot` — A creation record that names a parent, or whose name has more than one segment.
- enum `Rejection` — What in the records so far stood against a command.
- struct `Resealed` — A secret's value sealed anew for a change of the members: the same value, for other nodes.
- struct `Root` — A root Session's creation record: a `Creation` without a parent, named by one segment.
- struct `Row` — What alignment reads of one Session's row.
- struct `Sealed` — A value sealed to members of the Space: one ciphertext each of them can open.
- struct `SecretRecord` — A secret's name as it is recorded: the Space's by the control plane, a node's own by that node.
- struct `SpaceVersion` — The version of everything the nodes of one Space share: commands, decisions and their effect.
- enum `Violation` — One promise of a Space that the control plane, or a node's rows beside it, break.
- fn `align` — The changes that make `local` follow `control`; none when it already does.
- fn `violations` — Every promise the control plane and this node's rows break.
- const `SPACE_VERSION` — The version this code speaks, which founding a Space records.

## struct `ArchivedWithRoot`

`src/local.rs`

```rust
pub struct ArchivedWithRoot {
    pub session: enco_core::SessionId,
    pub root: enco_core::SessionRef,
    pub at: enco_core::DateTime<enco_core::Utc>,
}
```

One Session that a root's archive takes: the fact its halt and its row's archive time
derive from.

- `session` — The Session: the root, or one of its descendants on this node.
- `root` — The root whose archive the control plane recorded.
- `at` — The time that archive records.

### `ArchivedWithRoot::halt`

```rust
pub fn halt(&self) -> Event
```

The halt this Session receives, at the time the archive records.

The root's comes from the control plane and a descendant's from its parent, as a halt
passed down the tree does. Its identity derives from the root and the Session, so the
Inbox takes it once however often a node derives it.

Implements:

```rust
impl Clone for ArchivedWithRoot
impl Debug for ArchivedWithRoot
impl Eq for ArchivedWithRoot
impl PartialEq for ArchivedWithRoot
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

  Accepted when no member has its name and the command carries every secret that holds a
  value, sealed anew to the members and the node. A node that is a member under the same
  record has joined already, and nothing is recorded.
  - `member` — The node's record.
  - `secrets` — The value of every secret that holds one, by the secret's name.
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

The control-plane facts that decisions read, as one value.

A node loads it from its tables before applying a batch of commands, applies them in log
order, and writes what each one returns.

### `Control::unfounded`

```rust
pub fn unfounded(decided: impl IntoIterator<Item = CommandId>) -> Self
```

The value of a node whose Space is not founded yet.

`decided` are the commands already decided. It may hold only those among the commands
about to be applied: a decision reads no other.

### `Control::founded`

```rust
pub fn founded(members: impl IntoIterator<Item = Member>, roots: impl IntoIterator<Item = Listing>, latest_registration: Option<RegistrationId>, secrets: impl IntoIterator<Item = SecretRecord>, decided: impl IntoIterator<Item = CommandId>) -> Self
```

The value of a node in a founded Space, with `decided` as for `Control::unfounded`.

It takes the members' records, the whole root directory, the latest registration's number
and every secret's record.

### `Control::apply`

```rust
pub fn apply(&mut self, command: &Command) -> Option<Decided>
```

Decide `command` against these facts and record the decision in them.

Returns nothing for a command decided before: it changes nothing, and its first decision
stands.

Implements:

```rust
impl Clone for Control
impl Debug for Control
impl Eq for Control
impl PartialEq for Control
```

## enum `ControlWrite`

`src/control.rs`

```rust
pub enum ControlWrite {
    Version(crate::SpaceVersion),
    Member(enco_core::Member),
    Root(crate::Root),
    Archive {
        root: enco_core::SessionId,
        at: enco_core::DateTime<enco_core::Utc>,
    },
    Registration(enco_core::Registration),
    Secret(SecretRecord),
    Reseal {
        name: enco_core::SecretName,
        sealed: crate::Sealed,
    },
}
```

One row a decision adds to the control plane; the node writes it as it is.

- `Version` — The Space's version, written once when it is founded.
- `Member` — A new member of the Space: the founder, or a node that joined.
- `Root` — A new entry of the root directory, not archived.
- `Archive` — The archive of a listed root.
  - `root` — The archived root.
  - `at` — The time the archive records.
- `Registration` — A registration and the content it brought, now the latest.
- `Secret` — A secret's new value or its removal, in place of the name's earlier record.
- `Reseal` — A secret's value sealed anew, in place of the sealed value its record holds; the record
  keeps its version.
  - `name` — The secret's name.
  - `sealed` — The value, sealed to the members as the command leaves them.

Implements:

```rust
impl Clone for ControlWrite
impl Debug for ControlWrite
impl PartialEq for ControlWrite
```

## struct `Decided`

`src/control.rs`

```rust
pub struct Decided {
    pub decision: crate::Decision,
    pub writes: Vec<ControlWrite>,
}
```

What applying a command for the first time gives a node to write.

- `decision` — The command's decision, to record under its identity.
- `writes` — The rows the decision adds, in the order to write them; none for a rejection.

Implements:

```rust
impl Clone for Decided
impl Debug for Decided
impl PartialEq for Decided
```

## enum `Decision`

`src/command.rs`

```rust
pub enum Decision {
    Founded,
    Root {
        root: enco_core::SessionId,
    },
    Archived,
    AlreadyArchived,
    Registered {
        registration: enco_core::RegistrationId,
    },
    Joined,
    AlreadyJoined,
    SecretSet {
        version: u64,
    },
    SecretRemoved,
    Rejected {
        reason: Rejection,
    },
}
```

How the control plane decided a command: what accepting it recorded, or why it was rejected.

The decision is recorded with the command's identity. A command that arrives again changes
nothing, and its sender reads the first decision.

- `Founded` — The Space exists from this record on.
- `Root` — The root to use: the one the command listed, under its name or a numbered one, or the
  root that already held the name.
  - `root` — The root's identity; the directory has its record.
- `Archived` — The root's archive was recorded.
- `AlreadyArchived` — The root was archived before; nothing was recorded.
- `Registered` — The registration was recorded under the number it carried.
  - `registration` — The registration's number.
- `Joined` — The node is a member from this record on, and every secret is sealed to it as well.
- `AlreadyJoined` — The node was a member under the same record; nothing was recorded.
- `SecretSet` — The secret's value was recorded.
  - `version` — The version the value has: one more than the name's latest, starting at one.
- `SecretRemoved` — The secret's value was removed; the name keeps counting its versions.
- `Rejected` — Nothing but this decision was recorded.
  - `reason` — What stood against the command.

Implements:

```rust
impl Clone for Decision
impl Debug for Decision
impl<'de> Deserialize<'de> for Decision
impl Eq for Decision
impl From<Rejection> for Decision
impl Hash for Decision
impl PartialEq for Decision
impl Serialize for Decision
```

## struct `Listing`

`src/root.rs`

```rust
pub struct Listing {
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
impl Clone for Listing
impl Debug for Listing
impl Eq for Listing
impl Hash for Listing
impl PartialEq for Listing
```

## struct `Local`

`src/local.rs`

```rust
pub struct Local {
    /* private fields */
}
```

The skeleton of one node's Session rows: which exist, under which parent, and which are
archived.

The rows are those of one node's table of Sessions, where a parent is a row of the same
table and a root's row has none.

### `Local::new`

```rust
pub fn new(node: NodeId, rows: impl IntoIterator<Item = (SessionId, Row)>) -> Self
```

The rows of the node `node`, each by its Session's identity.

Implements:

```rust
impl Clone for Local
impl Debug for Local
impl Eq for Local
impl PartialEq for Local
```

## enum `LocalWrite`

`src/local.rs`

```rust
pub enum LocalWrite {
    Archive(ArchivedWithRoot),
    Materialize(crate::Root),
}
```

One change alignment makes to a node's own rows; the node writes it as it is.

- `Archive` — A Session archived with its root gets the root's halt, and its row is archived.
- `Materialize` — An unarchived root created to run on this node gets its row from its record.

Implements:

```rust
impl Clone for LocalWrite
impl Debug for LocalWrite
impl Eq for LocalWrite
impl PartialEq for LocalWrite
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

## enum `Rejection`

`src/command.rs`

```rust
pub enum Rejection {
    AlreadyFounded,
    NotFounded,
    RootListed,
    UnknownRoot,
    NotNext {
        latest: Option<enco_core::RegistrationId>,
    },
    MemberDiffers,
    NameTaken,
    SecretsChanged,
    SealedToOthers,
    NoSecret,
}
```

What in the records so far stood against a command.

- `AlreadyFounded` — A Space is founded once.
- `NotFounded` — Nothing is accepted before the Space is founded.
- `RootListed` — A root with this identity is already listed.
- `UnknownRoot` — The directory lists no such root.
- `NotNext` — The registration's number does not follow the latest one.
  - `latest` — The latest registration when the command was decided; absent before the first.
- `MemberDiffers` — The node is a member under another record.
- `NameTaken` — Another member has the name.
- `SecretsChanged` — The secrets the command carries, with their versions, are not those that hold a value: a
  secret was set or removed after the command read them.
- `SealedToOthers` — A value is not sealed to exactly the members as the command would leave them.
- `NoSecret` — The name holds no value: it was never set, or its value was removed.

Implements:

```rust
impl Clone for Rejection
impl Debug for Rejection
impl<'de> Deserialize<'de> for Rejection
impl Eq for Rejection
impl From<Rejection> for Decision
impl Hash for Rejection
impl PartialEq for Rejection
impl Serialize for Rejection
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
leaves, so the new member set can open every secret from the record that changes it.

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

## struct `Row`

`src/local.rs`

```rust
pub struct Row {
    pub parent: Option<enco_core::SessionId>,
    pub archived: bool,
}
```

What alignment reads of one Session's row.

- `parent` — The parent's row; absent for a root.
- `archived` — Whether the row is archived.

Implements:

```rust
impl Clone for Row
impl Copy for Row
impl Debug for Row
impl Eq for Row
impl Hash for Row
impl PartialEq for Row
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
    MemberNameShared {
        name: enco_core::NodeName,
        nodes: [enco_core::NodeId; 2],
    },
    SecretSealedToOthers {
        name: enco_core::SecretName,
    },
}
```

One promise of a Space that the control plane, or a node's rows beside it, break.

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
- `MemberNameShared` — Two members have one name.
  - `name` — What both members are called.
  - `nodes` — The two members, in identity order.
- `SecretSealedToOthers` — A secret holds a value whose recipients are not exactly the members now.

  A value is sealed to the members when it is set, and a command that changes the members
  carries every value sealed anew to the members it leaves.
  - `name` — The secret's name.

Implements:

```rust
impl Clone for Violation
impl Debug for Violation
impl Eq for Violation
impl PartialEq for Violation
```

## fn `align`

`src/local.rs`

```rust
pub fn align(control: &crate::Control, local: &Local) -> Vec<LocalWrite>
```

The changes that make `local` follow `control`; none when it already does.

It compares the two states and never asks which command changed them, so a node reaches the
same rows whether it applied the commands one by one, in batches, or installed a snapshot.
A root the control plane archived takes its unarchived subtree here with it. An unarchived
root created to run on this node gets a row; one archived before it had a row gets none, for
it never runs.

Every archive comes before any new row, so a name is released before another root takes it
and no two unarchived rows ever share one. The archives go root by root in identity order:
the root first, then its subtree depth first with siblings in identity order. The new rows
follow in identity order.

## fn `violations`

`src/invariant.rs`

```rust
pub fn violations(control: &crate::Control, local: &crate::Local) -> Vec<Violation>
```

Every promise the control plane and this node's rows break.

On a founded node it is empty after every batch the node applied and aligned. It is the one
statement of these promises, for whatever checks a node.

## const `SPACE_VERSION`

`src/version.rs`

```rust
pub const SPACE_VERSION: SpaceVersion = _;
```

The version this code speaks, which founding a Space records.
