<!-- Generated from rustdoc by `cargo xtask docs`. Do not edit. -->
# crate `enco_space`

`src/lib.rs`

What every node of a Space must compute alike.

That is the commands to the control plane, how each is decided, how a node's own Sessions follow
the decided state, how its copies follow what other nodes tell of trees and channel accounts,
and whose turn it is to serve such an account.

Each function reads only its arguments: no clock, no new identity, no storage. Agreeing on
the order of commands, storing them and writing the rows belong to the host.

- struct `Absences` — The absences that have not ended, each with when a node learned of it.
- struct `AccountRecord` — Who holds a channel account, as the control plane records it: its latest hold alone, for no one asks of an earlier one.
- enum `ArchiveRootRejection` — Why a request to archive a root was rejected.
- enum `Archived` — What accepting a request to archive a root did.
- enum `Attendance` — How a node stands with the rest of its Space, as the one that asks has it.
- enum `BeginAbsenceRejection` — Why a member was not recorded as absent.
- enum `ChangeHolderRejection` — Why a change of a tree's holder was rejected.
- struct `Command` — One request to the control plane, decided once, however often it arrives.
- enum `CommandBody` — What a command asks the control plane to record.
- struct `Control` — The control plane's records, folded from `ControlWrite` rows, as one value.
- enum `ControlWrite` — One row a decision adds to the control plane; the node writes it and folds it as it is.
- enum `CreateRootRejection` — Why a request to create a root was rejected.
- enum `Decided` — How the control plane decided one command, before its rows are folded.
- enum `Decision` — How the control plane decided a command, recorded once under the command's identity.
- enum `EndAbsenceRejection` — Why a member was not recorded as back.
- enum `FollowStep` — What a node does with a commit that another node tells it of.
- enum `ForgetMemoryRejection` — Why a request to forget a memory was rejected.
- enum `FoundRejection` — Why a founding command was rejected.
- struct `HolderChange` — One change of the holder of a tree, which began a new hold of it.
- struct `InvalidControlWrite` — A `ControlWrite` row that breaks what the control plane's tables keep themselves, as `Control::fold` lists it.
- enum `JoinRejection` — Why a node's request to join the Space was rejected.
- enum `Joined` — What accepting a node's request to join the Space did.
- struct `Lease` — How long ago the control plane confirmed a node, which goes on with what it holds for as long as that is recent.
- struct `MemberRecord` — A node that is or was a member of the Space, and how it stands in it.
- enum `MemberState` — How a node stands in the Space.
- struct `Moment` — A moment by the clock of one node, which goes on while the machine sleeps, as the time since some moment of its own.
- struct `NodeSession` — Alignment's view of one Session materialized on a node.
- struct `NodeSessionWrites` — What alignment changes in a node's materialized Sessions; the node writes it as it is.
- struct `NodeSessions` — The Sessions materialized on one node: which exist, in which tree and under which parent, and how far each has come in its archive.
- struct `NotARoot` — A creation record that names a parent, or whose name has more than one segment.
- enum `Outcome` — What deciding one command yields before its rows are folded: an acceptance with rows, or a rejection with none.
- enum `RegisterRejection` — Why a registration offered to the control plane was rejected.
- enum `RelayChange` — What a declaration does to the relay a member runs.
- enum `ReleaseAccountRejection` — Why it was not recorded that a node let go of a channel account.
- struct `Released` — How the hold of a channel account ended, as the node that let go of it said.
- struct `Removal` — The removal of a member.
- enum `RemoveMemberRejection` — Why a request to remove a member was rejected.
- enum `RemoveSecretRejection` — Why a request to remove a Space secret was rejected.
- enum `ResealRejection` — Why the values a change of the members carries, sealed anew, were rejected: the Space changed after they were prepared, so the change is prepared again.
- struct `Resealed` — A secret's value sealed anew for a change of the members: the same value, for other nodes.
- struct `Root` — A root Session's creation record: a `Creation` without a parent, named by one segment.
- struct `RootRecord` — One entry of the root directory: a root, the changes of its tree's holder, and when it was archived.
- enum `SaveMemoryRejection` — Why a request to save a memory was rejected.
- enum `SetSecretRejection` — Why a request to set a Space secret was rejected.
- enum `SetVotersRejection` — Why a list of the members that are to vote was rejected.
- struct `SpaceVersion` — The version of everything the nodes of one Space share: commands, decisions and their effect.
- enum `TakeAccountRejection` — Why a node was not given a channel account.
- struct `Term` — How long what a node holds stays with it once it is out of contact.
- struct `Told` — A commit as one node tells another of it.
- enum `Turn` — What a node that may serve a channel account does to come to hold it.
- enum `UpdateMemberRejection` — Why a change of what a member declares of itself was rejected.
- enum `UpdateMemoryRejection` — Why a request to correct a memory was rejected.
- enum `Violation` — One promise of a Space that the control plane, or a node's Sessions beside it, break.
- fn `align` — The changes that make `sessions`, those of `node`, follow `control`; none when they already do.
- fn `follow` — What `node`, whose copy of something held as `binding` ends at `last`, does as it is `told` of a commit to it.
- fn `gives_way` — Whether `holder`, which holds an account, lets go of it for `node`, which can serve it, by the nodes `listed` for it in the owner's order.
- fn `indispensable_voters` — The `voting_members` that nothing can be decided without, though the others are a majority: without it, no full node among the others reaches enough of them.
- fn `is_majority` — Whether `count` of `voters` are more than half of them.
- fn `turn` — What `node`, one of the nodes `listed` for an account in the owner's order, does to come to hold it as `record` stands, by how each node stands to `attendance`.
- fn `violations` — Every promise the control plane and this node's Sessions break.
- fn `voting_members` — The ones of `members` that are among `voters`, in the order of `members`.
- const `SPACE_VERSION` — The version this code speaks, which founding a Space records.

## struct `Absences`

`src/lease.rs`

```rust
pub struct Absences {
    /* private fields */
}
```

The absences that have not ended, each with when a node learned of it.

A node that starts again has forgotten when, and learns of each anew.

### `Absences::learn`

```rust
pub fn learn(&mut self, open: impl IntoIterator<Item = AbsenceId>, now: Moment)
```

Learn at `now` that exactly `open` have not ended.

### `Absences::of`

```rust
pub fn of(&self, node: NodeId) -> Option<AbsenceId>
```

The absence `node` is in; none when it is in none, as far as this node knows.

### `Absences::runs_out`

```rust
pub fn runs_out(&self, absence: AbsenceId, term: Term) -> Option<Moment>
```

When what an absent node holds for `term` is no longer its own; none when `absence` has
ended, as far as this node knows.

Implements:

```rust
impl Clone for Absences
impl Debug for Absences
impl Default for Absences
impl Eq for Absences
impl Hash for Absences
impl PartialEq for Absences
```

## struct `AccountRecord`

`src/account.rs`

```rust
pub struct AccountRecord {
    pub account: enco_core::ChannelAccount,
    pub hold: enco_core::Binding,
    pub released: Option<Released>,
}
```

Who holds a channel account, as the control plane records it: its latest hold alone, for no one
asks of an earlier one.

- `account` — The account that is held.
- `hold` — Its latest hold.
- `released` — How the node let go of it; none while it holds it.

### `AccountRecord::binding`

```rust
pub fn binding(&self) -> Option<Binding>
```

Who holds the account now; none once the last to hold it let go of it.

### `AccountRecord::holder`

```rust
pub fn holder(&self) -> Option<NodeId>
```

The node that holds the account now, as `Self::binding` says.

Implements:

```rust
impl Clone for AccountRecord
impl Debug for AccountRecord
impl Eq for AccountRecord
impl Hash for AccountRecord
impl PartialEq for AccountRecord
```

## enum `ArchiveRootRejection`

`src/decision.rs`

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

`src/decision.rs`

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

## enum `Attendance`

`src/account.rs`

```rust
pub enum Attendance {
    There {
        steady: bool,
    },
    Away {
        absence: enco_core::AbsenceId,
        gone: bool,
    },
}
```

How a node stands with the rest of its Space, as the one that asks has it.

- `There` — It is in contact with the others.
  - `steady` — Whether it has been for a while, so that it is not likely to be away again at once.
- `Away` — The control plane recorded that the others do not hear from it.
  - `absence` — Which of its absences this is.
  - `gone` — Whether it is for so long that it serves no account any more.

Implements:

```rust
impl Clone for Attendance
impl Copy for Attendance
impl Debug for Attendance
impl Eq for Attendance
impl PartialEq for Attendance
```

## enum `BeginAbsenceRejection`

`src/decision.rs`

```rust
pub enum BeginAbsenceRejection {
    UnknownMember,
    AbsentAlready,
}
```

Why a member was not recorded as absent.

- `UnknownMember` — No member has the identity.
- `AbsentAlready` — The member's latest absence has not ended, so there is nothing to add.

Implements:

```rust
impl Clone for BeginAbsenceRejection
impl Copy for BeginAbsenceRejection
impl Debug for BeginAbsenceRejection
impl<'de> Deserialize<'de> for BeginAbsenceRejection
impl Eq for BeginAbsenceRejection
impl Hash for BeginAbsenceRejection
impl PartialEq for BeginAbsenceRejection
impl Serialize for BeginAbsenceRejection
```

## enum `ChangeHolderRejection`

`src/decision.rs`

```rust
pub enum ChangeHolderRejection {
    UnknownRoot,
    Archived,
    AnotherHold,
    NotFullNode,
    HoldsAlready,
    HolderBack,
}
```

Why a change of a tree's holder was rejected.

- `UnknownRoot` — The root directory holds no entry with the root's identity.
- `Archived` — The root is archived.
- `AnotherHold` — The hold the command was to end is not the one the tree is in.
- `NotFullNode` — The node that was to hold the tree is no full node of the Space.
- `HoldsAlready` — The node that was to hold the tree holds it already.
- `HolderBack` — The node that holds the tree is not in the absence that the takeover goes by: it is back.

Implements:

```rust
impl Clone for ChangeHolderRejection
impl Copy for ChangeHolderRejection
impl Debug for ChangeHolderRejection
impl<'de> Deserialize<'de> for ChangeHolderRejection
impl Eq for ChangeHolderRejection
impl Hash for ChangeHolderRejection
impl PartialEq for ChangeHolderRejection
impl Serialize for ChangeHolderRejection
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
    UpdateMember {
        node: enco_core::NodeId,
        addresses: Option<enco_core::Addresses>,
        relay: RelayChange<enco_core::Relay>,
        uptime: Option<enco_core::Uptime>,
    },
    SetVoters {
        voters: std::collections::BTreeSet<enco_core::NodeId>,
    },
    BeginAbsence {
        node: enco_core::NodeId,
        since: enco_core::DateTime<enco_core::Utc>,
    },
    EndAbsence {
        absence: enco_core::AbsenceId,
        at: enco_core::DateTime<enco_core::Utc>,
    },
    CreateRoot {
        root: crate::Root,
        if_taken: enco_core::IfTaken,
    },
    ArchiveRoot {
        root: enco_core::SessionId,
        at: enco_core::DateTime<enco_core::Utc>,
    },
    ChangeHolder {
        root: enco_core::SessionId,
        held: enco_core::Epoch,
        to: enco_core::NodeId,
        cause: enco_core::HolderChangeCause,
    },
    TakeAccount {
        account: enco_core::ChannelAccount,
        after: Option<enco_core::Epoch>,
        node: enco_core::NodeId,
        absence: Option<enco_core::AbsenceId>,
    },
    ReleaseAccount {
        account: enco_core::ChannelAccount,
        held: enco_core::Epoch,
        end: Option<enco_core::CommitPos>,
    },
    Withdraw,
    Register(enco_core::Registration),
    SetSecret {
        name: enco_core::SecretName,
        sealed: enco_core::Sealed,
    },
    RemoveSecret {
        name: enco_core::SecretName,
    },
    SaveMemory {
        id: enco_core::MemoryId,
        text: enco_core::Statement,
        pinned: bool,
        at: enco_core::DateTime<enco_core::Utc>,
    },
    UpdateMemory {
        id: enco_core::MemoryId,
        text: Option<enco_core::Statement>,
        pinned: Option<bool>,
        at: enco_core::DateTime<enco_core::Utc>,
    },
    ForgetMemory {
        id: enco_core::MemoryId,
    },
}
```

What a command asks the control plane to record.

- `Found` — Found the Space: the first record of its control plane. Accepted while it is unfounded.
  - `founder` — The node that founds it, the Space's first member: a full node.
- `Join` — Make a node a member of the Space.

  Accepted when no member has its name or runs a relay at the URL its record declares, and
  the command carries the secrets as `Resealed` says. A node that is a member under the same
  record has joined already, and nothing is recorded. A node that was removed does not join
  again.
  - `member` — The node's record.
  - `secrets` — The secrets sealed to the full nodes and the node, by the secret's name; none for a
    witness.
- `RemoveMember` — Remove a member from the Space, releasing its name and its relay's URL.

  Accepted for a member that has no vote, when the command carries the secrets as
  `Resealed` says. A node removed before stays as it was removed, and nothing is recorded.

  The node is absent from then on for good, unless it is already: it hears nothing more, so
  the trees it holds are taken over as those of any node that is away.
  - `node` — The member to remove.
  - `at` — The time the removal records.
  - `secrets` — The secrets sealed to the full nodes that remain, by the secret's name; none for a
    witness.
- `UpdateMember` — Change what a member declares of itself: what the command gives takes the place of what the
  member declared before.

  Accepted when the node is a member, no other member runs a relay at the same URL, and an
  uptime is given for a full node alone. What is refused changes nothing at all, and a
  declaration that changes nothing records nothing.
  - `node` — The member whose record changes.
  - `addresses` — Where the other members dial it from now on; none leaves its addresses as they are.
  - `relay` — What becomes of the relay it runs for the Space.
  - `uptime` — Whether its machine is there all the time from now on; none leaves that as it is.
- `SetVoters` — Have these members vote on the order of commands from now on, and no other.

  Accepted when each is a member, their number is odd, and full nodes are more than half of
  them: so whichever of them come to a majority, a full node is among them. A list that names
  those that vote already records nothing.
  - `voters` — Every member that is to vote.
- `BeginAbsence` — Record that a member is out of contact with the rest of the Space.

  Accepted for a member that is not absent already, whoever noticed it.
  - `node` — The member that is out of contact.
  - `since` — Since when nothing was heard from it.
- `EndAbsence` — Record that a member is back, which it says itself. Accepted while it is in that absence.
  - `absence` — The absence that ends.
  - `at` — The time the member was back.
- `CreateRoot` — Give a name a root. Accepted unless the root's identity is already listed.
  - `root` — The root to list when the name is free, or when `if_taken` lets it take another.
  - `if_taken` — What to do when an unarchived root holds the name.
- `ArchiveRoot` — Archive a root, releasing its name. Accepted for every listed root.
  - `root` — The root to archive.
  - `at` — The time the archive records.
- `ChangeHolder` — Have another node hold a tree from now on.

  Accepted for an unarchived root in the hold the command names, when the node is a full node
  and does not hold the tree already. So of two changes prepared in one hold only the first
  takes effect, and one that arrives late takes none. A takeover that goes by an absence is
  accepted only while the holder is in that one.
  - `root` — The root of the tree.
  - `held` — The hold of the tree that this ends.
  - `to` — The node that is to hold it.
  - `cause` — Why the holder changes.
- `TakeAccount` — Have a node hold a channel account from now on.

  Accepted for a full node, in the hold the command names, when no other node holds the
  account or the one that does is in the absence the command goes by. So of several nodes
  that ask at once only the first gets it, and a command that arrives late does nothing.
  - `account` — The account to hold.
  - `after` — The latest hold of the account, which the new one follows; none when no node ever held
    it.
  - `node` — The node that is to hold it.
  - `absence` — The absence of the node that holds it, when the command goes by that.
- `ReleaseAccount` — Record that the node that holds a channel account let go of it.

  Accepted while the account is in the hold the command names.
  - `account` — The account that was let go of.
  - `held` — The hold that ends.
  - `end` — The last commit to the account, which the node makes none after; none when there never
    was one.
- `Withdraw` — Withdraw the command that carries the same identity.

  An identity is decided once, so this leaves nothing for that command to do when it arrives
  later.

  Whoever handed a command over and does not know what came of it reads what the identity was
  decided as: the command itself, when it came first, or this.
- `Register` — Record a registration. Accepted only when its number follows the latest one.
- `SetSecret` — Give a secret's name a new value. Accepted only when the value is sealed to exactly the full
  nodes.
  - `name` — The secret's name.
  - `sealed` — The value, sealed by the node that set it.
- `RemoveSecret` — Remove a secret's value. Accepted only while the name holds one.
  - `name` — The secret's name.
- `SaveMemory` — Save a memory. Accepted unless there is one with its identity.
  - `id` — The identity it is to have.
  - `text` — What it says.
  - `pinned` — Whether every Round is to be offered it.
  - `at` — The time it records.
- `UpdateMemory` — Correct a memory: what the command gives takes the place of what the memory had.

  Accepted while there is a memory with the identity. A correction that changes nothing
  records nothing.
  - `id` — The memory to correct.
  - `text` — What it says from now on; none leaves its text as it is.
  - `pinned` — Whether every Round is offered it from now on; none leaves that as it is.
  - `at` — The time the correction records.
- `ForgetMemory` — Forget a memory, which deletes its record. Accepted while there is one with the identity.
  - `id` — The memory to forget.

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
row; unique node identities, unique names and relay URLs among the members now, only a
member given a vote, only one without a vote removed, only a full node with an uptime, and
only a member with an absence that begins or ends, one at a time;
unique root identities, each archived at most once, whose trees' holds follow one another
without a gap and are held by nodes with a record, as channel accounts are; registrations in
rising number order;
secret versions above zero; values sealed only to members, and sealed anew only while they
are held; memory revisions above zero, and only a memory with a record forgotten. A row that
breaks one of these fails with `InvalidControlWrite`. The Space's other promises are the
decisions' to keep, and `violations` states them.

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

### `Control::full_nodes`

```rust
pub fn full_nodes(&self) -> BTreeSet<NodeId>
```

The members that are full nodes now; none before the Space is founded.

### `Control::voters`

```rust
pub fn voters(&self) -> BTreeSet<NodeId>
```

The members that are to vote on the order of commands; none before the Space is founded.

### `Control::member_records`

```rust
pub fn member_records(&self) -> impl Iterator<Item = &MemberRecord>
```

The record of every node that is or was a member, in node-identity order; none before the
Space is founded.

### `Control::member_record`

```rust
pub fn member_record(&self, node: NodeId) -> Option<&MemberRecord>
```

The record of `node`; none unless it is or was a member.

### `Control::accounts`

```rust
pub fn accounts(&self) -> impl Iterator<Item = &AccountRecord>
```

Who holds each channel account that a node ever held, in the accounts' order; none before
the Space is founded.

### `Control::account`

```rust
pub fn account(&self, account: &ChannelAccount) -> Option<&AccountRecord>
```

Who holds `account`; none when no node ever did.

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

### `Control::memories`

```rust
pub fn memories(&self) -> impl Iterator<Item = &Memory>
```

Every memory, in identity order; none before the Space is founded.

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
pub fn founded_writes(version: SpaceVersion, members: impl IntoIterator<Item = MemberRecord>, roots: impl IntoIterator<Item = RootRecord>, accounts: impl IntoIterator<Item = AccountRecord>, registrations: impl IntoIterator<Item = Registration>, secrets: impl IntoIterator<Item = SecretRecord>, memories: impl IntoIterator<Item = Memory>) -> Vec<ControlWrite>
```

The rows that rebuild a Space founded at `version` with these records, in the order
`Control::from_writes` takes them.

The version comes first, then the members, each root followed by the changes of its tree's
holder and its archive, who holds the channel accounts, the registrations, the secrets, and
the memories, each in the order given.

### `Control::writes`

```rust
pub fn writes(&self) -> Vec<ControlWrite>
```

The rows that rebuild this value when folded in order into `Control::default`; none
while unfounded.

What a member declared since it joined and its removal, a secret's reseals, and a memory's
corrections are in their records.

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
    Uptime {
        node: enco_core::NodeId,
        uptime: enco_core::Uptime,
    },
    Vote {
        node: enco_core::NodeId,
        votes: bool,
    },
    BeginAbsence {
        node: enco_core::NodeId,
        since: enco_core::DateTime<enco_core::Utc>,
    },
    EndAbsence {
        node: enco_core::NodeId,
        at: enco_core::DateTime<enco_core::Utc>,
    },
    Root(crate::Root),
    ChangeHolder {
        root: enco_core::SessionId,
        change: crate::HolderChange,
    },
    ArchiveRoot {
        root: enco_core::SessionId,
        at: enco_core::DateTime<enco_core::Utc>,
    },
    Account(crate::AccountRecord),
    Registration(enco_core::Registration),
    Secret(enco_core::SecretRecord),
    ResealSecret {
        name: enco_core::SecretName,
        sealed: enco_core::Sealed,
    },
    Memory(enco_core::Memory),
    ForgetMemory(enco_core::MemoryId),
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
- `Uptime` — Whether the machine of a full node is there all the time from now on, in place of what it
  declared.
  - `node` — The full node whose record changes.
  - `uptime` — What it declared.
- `Vote` — Whether a member votes from now on.
  - `node` — The member whose record changes.
  - `votes` — Whether it votes.
- `BeginAbsence` — The next absence of a member that is not absent.
  - `node` — The member.
  - `since` — Since when nothing was heard from it.
- `EndAbsence` — The end of the absence a member is in.
  - `node` — The member.
  - `at` — The time it was back.
- `Root` — A new entry of the root directory, not archived, held by the node it was created to run on.
- `ChangeHolder` — The next hold of a listed root's tree.
  - `root` — The root of the tree.
  - `change` — The change that begins the hold.
- `ArchiveRoot` — The archive of a listed root.
  - `root` — The archived root.
  - `at` — The time the archive records.
- `Account` — Who holds a channel account, in place of the account's earlier record.
- `Registration` — A registration, now the latest.
- `Secret` — A secret's new value or its removal, in place of the name's earlier record.
- `ResealSecret` — A secret's value sealed anew, in place of the sealed value its record holds; the record
  keeps its version.
  - `name` — The secret's name.
  - `sealed` — The value, sealed to the full nodes as the command leaves them.
- `Memory` — A memory as it was saved or corrected, in place of its earlier record.
- `ForgetMemory` — The end of a memory's record, which is deleted; no other row takes a record away.

Implements:

```rust
impl Clone for ControlWrite
impl Debug for ControlWrite
impl Eq for ControlWrite
impl Hash for ControlWrite
impl PartialEq for ControlWrite
```

## enum `CreateRootRejection`

`src/decision.rs`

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

`src/decision.rs`

```rust
pub enum Decided {
    NotFounded,
    Found(Outcome<(), FoundRejection>),
    CreateRoot(Outcome<enco_core::SessionId, CreateRootRejection>),
    ArchiveRoot(Outcome<Archived, ArchiveRootRejection>),
    ChangeHolder(Outcome<(), ChangeHolderRejection>),
    TakeAccount(Outcome<enco_core::Epoch, TakeAccountRejection>),
    ReleaseAccount(Outcome<(), ReleaseAccountRejection>),
    Withdrawn,
    Register(Outcome<enco_core::RegistrationId, RegisterRejection>),
    Join(Outcome<Joined, JoinRejection>),
    RemoveMember(Outcome<(), RemoveMemberRejection>),
    UpdateMember(Outcome<(), UpdateMemberRejection>),
    SetVoters(Outcome<(), SetVotersRejection>),
    BeginAbsence(Outcome<enco_core::AbsenceId, BeginAbsenceRejection>),
    EndAbsence(Outcome<(), EndAbsenceRejection>),
    SetSecret(Outcome<u64, SetSecretRejection>),
    RemoveSecret(Outcome<(), RemoveSecretRejection>),
    SaveMemory(Outcome<enco_core::MemoryId, SaveMemoryRejection>),
    UpdateMemory(Outcome<(), UpdateMemoryRejection>),
    ForgetMemory(Outcome<(), ForgetMemoryRejection>),
}
```

How the control plane decided one command, before its rows are folded.

Only `Outcome::Accepted` carries rows to write; `Self::NotFounded`, `Self::Withdrawn` and
every rejection carry none in their types.

- `NotFounded` — A command other than founding arrived before the Space was founded.
- `Found` — Founding the Space, with the rows of its version and of the founder as its first member.
- `CreateRoot` — Creating a root: the root to use, with the row that lists it when the command listed one.
- `ArchiveRoot` — Archiving a root, with the row of its archive when that was recorded now.
- `ChangeHolder` — Changing a tree's holder, with the row that records the change.
- `TakeAccount` — Giving a node a channel account: the hold it began, with the account's new record.
- `ReleaseAccount` — A node letting go of a channel account, with the account's new record.
- `Withdrawn` — Withdrawing a command that was not decided.
- `Register` — Offering a registration: the number it is recorded under, with the row that records it.
- `Join` — A node joining the Space, with its member row and every value sealed anew when it joined
  now.
- `RemoveMember` — Removing a member, with its removal and every value sealed anew when it was removed now.
- `UpdateMember` — Changing what a member declares of itself, with a row for where it is reached and one for
  its uptime, each when the declaration changes it.
- `SetVoters` — Naming the members that vote, with a row for each that votes now or no longer does.
- `BeginAbsence` — Recording a member as absent: the absence, with the row that begins it.
- `EndAbsence` — Recording a member as back, with the row that ends its absence.
- `SetSecret` — Setting a Space secret: the version the value has, with the name's new record.
- `RemoveSecret` — Removing a Space secret's value, with the name's record that holds none.
- `SaveMemory` — Saving a memory: its identity, with its record.
- `UpdateMemory` — Correcting a memory, with its new record when the correction changes anything.
- `ForgetMemory` — Forgetting a memory, with the end of its record.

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

`src/decision.rs`

```rust
pub enum Decision {
    NotFounded,
    Found(Result<(), FoundRejection>),
    CreateRoot(Result<enco_core::SessionId, CreateRootRejection>),
    ArchiveRoot(Result<Archived, ArchiveRootRejection>),
    ChangeHolder(Result<(), ChangeHolderRejection>),
    TakeAccount(Result<enco_core::Epoch, TakeAccountRejection>),
    ReleaseAccount(Result<(), ReleaseAccountRejection>),
    Withdrawn,
    Register(Result<enco_core::RegistrationId, RegisterRejection>),
    Join(Result<Joined, JoinRejection>),
    RemoveMember(Result<(), RemoveMemberRejection>),
    UpdateMember(Result<(), UpdateMemberRejection>),
    SetVoters(Result<(), SetVotersRejection>),
    BeginAbsence(Result<enco_core::AbsenceId, BeginAbsenceRejection>),
    EndAbsence(Result<(), EndAbsenceRejection>),
    SetSecret(Result<u64, SetSecretRejection>),
    RemoveSecret(Result<(), RemoveSecretRejection>),
    SaveMemory(Result<enco_core::MemoryId, SaveMemoryRejection>),
    UpdateMemory(Result<(), UpdateMemoryRejection>),
    ForgetMemory(Result<(), ForgetMemoryRejection>),
}
```

How the control plane decided a command, recorded once under the command's identity.

A command that arrives again changes nothing, and its sender reads the first decision.

- `NotFounded` — A command other than founding arrived before the Space was founded.
- `Found` — Founding the Space, which exists from this record on.
- `CreateRoot` — Creating a root: the root to use, which is the one the command listed, under its name or
  a numbered one, or the root that already held the name.
- `ArchiveRoot` — Archiving a root.
- `ChangeHolder` — Changing a tree's holder.
- `TakeAccount` — Giving a node a channel account: the hold it began.
- `ReleaseAccount` — A node letting go of a channel account.
- `Withdrawn` — Withdrawing the command that carries the identity, which was not decided and never will be.
- `Register` — Offering a registration: the number it was recorded under, the one it carried.
- `Join` — A node joining the Space.
- `RemoveMember` — Removing a member, which is none from this record on or was none before.
- `UpdateMember` — Changing what a member declares of itself.
- `SetVoters` — Naming the members that vote, which may have changed nothing.
- `BeginAbsence` — Recording a member as absent: the absence.
- `EndAbsence` — Recording a member as back.
- `SetSecret` — Setting a Space secret: the version the value has, one more than the name's latest,
  starting at one.
- `RemoveSecret` — Removing a Space secret's value; the name keeps counting its versions.
- `SaveMemory` — Saving a memory: its identity.
- `UpdateMemory` — Correcting a memory, which may have changed nothing.
- `ForgetMemory` — Forgetting a memory.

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

## enum `EndAbsenceRejection`

`src/decision.rs`

```rust
pub enum EndAbsenceRejection {
    UnknownMember,
    NotAbsent,
}
```

Why a member was not recorded as back.

- `UnknownMember` — No member has the identity.
- `NotAbsent` — It is not in that absence, which has ended or never was.

Implements:

```rust
impl Clone for EndAbsenceRejection
impl Copy for EndAbsenceRejection
impl Debug for EndAbsenceRejection
impl<'de> Deserialize<'de> for EndAbsenceRejection
impl Eq for EndAbsenceRejection
impl Hash for EndAbsenceRejection
impl PartialEq for EndAbsenceRejection
impl Serialize for EndAbsenceRejection
```

## enum `FollowStep`

`src/follow.rs`

```rust
pub enum FollowStep {
    Pass,
    GoOn {
        kept: Option<enco_core::CommitPos>,
        is_next: bool,
    },
}
```

What a node does with a commit that another node tells it of.

- `Pass` — Nothing: its copy has the commit or has gone past it, or the node is the holder.
- `GoOn` — Cut what its copy has after `kept`, if anything, and go on from there.
  - `kept` — The last commit that stays; none when none does. What comes after it in the copy is a
    fork: a takeover left it out of the line.
  - `is_next` — Whether the told commit is the next one. When it is not, others come before it, and the
    copy asks for what comes after `kept`.

Implements:

```rust
impl Clone for FollowStep
impl Copy for FollowStep
impl Debug for FollowStep
impl Eq for FollowStep
impl PartialEq for FollowStep
```

## enum `ForgetMemoryRejection`

`src/decision.rs`

```rust
pub enum ForgetMemoryRejection {
    UnknownMemory,
}
```

Why a request to forget a memory was rejected.

- `UnknownMemory` — No memory has the identity: none was saved with it, or it was forgotten before.

Implements:

```rust
impl Clone for ForgetMemoryRejection
impl Copy for ForgetMemoryRejection
impl Debug for ForgetMemoryRejection
impl<'de> Deserialize<'de> for ForgetMemoryRejection
impl Eq for ForgetMemoryRejection
impl Hash for ForgetMemoryRejection
impl PartialEq for ForgetMemoryRejection
impl Serialize for ForgetMemoryRejection
```

## enum `FoundRejection`

`src/decision.rs`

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

## struct `HolderChange`

`src/root.rs`

```rust
pub struct HolderChange {
    pub binding: enco_core::Binding,
    pub cause: enco_core::HolderChangeCause,
}
```

One change of the holder of a tree, which began a new hold of it.

- `binding` — The hold it began: the node that holds the tree from then on, and which hold that is.
- `cause` — Why the holder changed.

Implements:

```rust
impl Clone for HolderChange
impl Debug for HolderChange
impl Eq for HolderChange
impl Hash for HolderChange
impl PartialEq for HolderChange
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

`src/decision.rs`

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

`src/decision.rs`

```rust
pub enum Joined {
    Now,
    Already,
}
```

What accepting a node's request to join the Space did.

- `Now` — The node is a member from this record on, and when it is a full node, every secret that
  holds a value is sealed to it as well.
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

## struct `Lease`

`src/lease.rs`

```rust
pub struct Lease {
    /* private fields */
}
```

How long ago the control plane confirmed a node, which goes on with what it holds for as long as
that is recent.

A node that starts has no confirmation, for it does not know how long it was gone.

### `Lease::renew`

```rust
pub fn renew(&mut self, asked: Moment)
```

The control plane confirmed what the node asked at `asked`: the node has read every decision
made before.

### `Lease::renewed`

```rust
pub fn renewed(&self) -> Option<Moment>
```

When it asked for the confirmation it got last; none since it started.

### `Lease::runs_out`

```rust
pub fn runs_out(&self, absent: Option<AbsenceId>, term: Term) -> Option<Moment>
```

Until when the node goes on with what stays with it for `term`, unless it is confirmed
again; none when it goes on with nothing.

That is so while it reads that it is `absent`: the others count from that record, whatever
it declared since of how long it is there.

### `Lease::lasts`

```rust
pub fn lasts(&self, absent: Option<AbsenceId>, term: Term, now: Moment) -> bool
```

Whether the node still goes on at `now` with what stays with it for `term`, as
`Self::runs_out` says.

Implements:

```rust
impl Clone for Lease
impl Copy for Lease
impl Debug for Lease
impl Default for Lease
impl Eq for Lease
impl Hash for Lease
impl PartialEq for Lease
```

## struct `MemberRecord`

`src/member.rs`

```rust
pub struct MemberRecord {
    pub member: enco_core::Member,
    pub state: MemberState,
    pub absences: Vec<enco_core::Absence>,
}
```

A node that is or was a member of the Space, and how it stands in it.

Records are never dropped, since roots and registrations name the nodes they came from. A
removed node keeps its record and gives up its name and its relay's URL.

- `member` — What the node brought to the Space, with where it last declared to be reached.
- `state` — How it stands in the Space.
- `absences` — Every time it was out of contact with the rest of the Space, in order. Only the last may not
  have ended, and that of a removed node never does.

### `MemberRecord::current`

```rust
pub fn current(&self) -> Option<&Member>
```

The node as a member; none once it was removed.

### `MemberRecord::absent`

```rust
pub fn absent(&self) -> Option<AbsenceId>
```

The absence the node is in; none while it is there.

### `MemberRecord::absence`

```rust
pub fn absence(&self, absence: AbsenceId) -> Option<&Absence>
```

The record of `absence`; none when the node was never in it.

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

- `Voting` — A member that votes on the order of commands, as the founder does until others are named.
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

## struct `Moment`

`src/lease.rs`

```rust
pub struct Moment(pub std::time::Duration);
```

A moment by the clock of one node, which goes on while the machine sleeps, as the time since
some moment of its own.

It means nothing to another node, nor after that machine starts again.

### `Moment::plus`

```rust
pub fn plus(self, after: Duration) -> Self
```

The moment `after` this one.

Implements:

```rust
impl Clone for Moment
impl Copy for Moment
impl Debug for Moment
impl Eq for Moment
impl Hash for Moment
impl Ord for Moment
impl PartialEq for Moment
impl PartialOrd for Moment
```

## struct `NodeSession`

`src/sessions.rs`

```rust
pub struct NodeSession {
    pub root: enco_core::SessionId,
    pub parent: Option<enco_core::SessionId>,
    pub archived_with_child: Option<enco_core::Archive>,
    pub log_ended: bool,
    pub waiting_halts: Vec<enco_core::Event>,
}
```

Alignment's view of one Session materialized on a node.

- `root` — The root of the tree this Session is in, itself for a root.
- `parent` — The parent Session; absent for a root.
- `archived_with_child` — The archive of a child that took this Session, itself or one it is under. That a root is
  archived, and its tree with it, only the control plane says.
- `log_ended` — Whether its Log has ended: it took the halt its archive brings, and takes no input after it.
- `waiting_halts` — The halts that wait for it in the node's Inbox.

Implements:

```rust
impl Clone for NodeSession
impl Debug for NodeSession
impl PartialEq for NodeSession
```

## struct `NodeSessionWrites`

`src/sessions.rs`

```rust
pub struct NodeSessionWrites {
    pub roots: Vec<crate::Root>,
    pub halts: Vec<enco_core::Event>,
}
```

What alignment changes in a node's materialized Sessions; the node writes it as it is.

- `roots` — The unarchived roots that get their rows from their records.
- `halts` — The halts that Sessions this node holds are to have, each for one Session: those that
  archives bring, and those passed down from above.

  One the Session has already is among them; its Inbox takes it once.

Implements:

```rust
impl Clone for NodeSessionWrites
impl Debug for NodeSessionWrites
impl Default for NodeSessionWrites
impl PartialEq for NodeSessionWrites
```

## struct `NodeSessions`

`src/sessions.rs`

```rust
pub struct NodeSessions(/* private field */);
```

The Sessions materialized on one node: which exist, in which tree and under which parent, and
how far each has come in its archive.

Each entry reflects one row of the node's `sessions` table, where a parent is another entry
on the same node and a root has none.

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

The Sessions of `NodeSessions::subtree` that no child's archive took; none when one took
`top`.

They are those a halt or an archive of `top` takes.

### `NodeSessions::archived_with_child`

```rust
pub fn archived_with_child(&self, root: SessionId) -> impl Iterator<Item = (SessionId, Option<&Archive>)>
```

Every Session of the tree of `root`, with the archive of a child that took it, if one did.

### `NodeSessions::passed_down`

```rust
pub fn passed_down(&self, halt: &Event) -> Vec<Event>
```

The halts that `halt`, which halts a subtree, brings the unarchived Sessions under the one
it was given to, each its own.

Implements:

```rust
impl Clone for NodeSessions
impl Debug for NodeSessions
impl FromIterator<(SessionId, NodeSession)> for NodeSessions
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

`src/decision.rs`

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

`src/decision.rs`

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

## enum `RelayChange`

`src/command.rs`

```rust
pub enum RelayChange<R> {
    Keep,
    Run(R),
    Stop,
}
```

What a declaration does to the relay a member runs.

`R` is what is known of the relay to run: its URL when the owner asks for it, and its record,
with the certificate, once the member has issued one.

- `Keep` — Keep the relay it runs, or keep running none.
- `Run` — Run this one, in place of the one before.
- `Stop` — Run no relay.

Implements:

```rust
impl<R: Clone> Clone for RelayChange<R>
impl<R: Debug> Debug for RelayChange<R>
impl<R> Default for RelayChange<R>
impl<'de, R> Deserialize<'de> for RelayChange<R> where R: Deserialize<'de>
impl<R: Eq> Eq for RelayChange<R>
impl<R: Hash> Hash for RelayChange<R>
impl<R: PartialEq> PartialEq for RelayChange<R>
impl<R> Serialize for RelayChange<R> where R: Serialize
```

## enum `ReleaseAccountRejection`

`src/decision.rs`

```rust
pub enum ReleaseAccountRejection {
    NotHeld,
}
```

Why it was not recorded that a node let go of a channel account.

- `NotHeld` — The account is not in that hold, which has ended or never was.

Implements:

```rust
impl Clone for ReleaseAccountRejection
impl Copy for ReleaseAccountRejection
impl Debug for ReleaseAccountRejection
impl<'de> Deserialize<'de> for ReleaseAccountRejection
impl Eq for ReleaseAccountRejection
impl Hash for ReleaseAccountRejection
impl PartialEq for ReleaseAccountRejection
impl Serialize for ReleaseAccountRejection
```

## struct `Released`

`src/account.rs`

```rust
pub struct Released {
    pub end: Option<enco_core::CommitPos>,
}
```

How the hold of a channel account ended, as the node that let go of it said.

- `end` — The last commit to the account; none when there never was one. A node whose copy goes as far
  has all there is.

Implements:

```rust
impl Clone for Released
impl Copy for Released
impl Debug for Released
impl Eq for Released
impl Hash for Released
impl PartialEq for Released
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
- `secrets` — Every Space secret whose value the node could open then, with the value's version: no later
  record takes that back.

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

`src/decision.rs`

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

`src/decision.rs`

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

`src/decision.rs`

```rust
pub enum ResealRejection {
    SecretsChanged,
    RecipientsMismatch,
}
```

Why the values a change of the members carries, sealed anew, were rejected: the Space changed
after they were prepared, so the change is prepared again.

- `SecretsChanged` — The secrets the command carries, with their versions, are not those it is to seal anew: a
  secret was set or removed after the command read them.
- `RecipientsMismatch` — A value is not sealed to exactly the full nodes the change leaves.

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
    pub sealed: enco_core::Sealed,
}
```

A secret's value sealed anew for a change of the members: the same value, for other nodes.

A command that changes who the full nodes are carries every secret that holds a value. The node
that prepares it opens each value and seals it to the full nodes the change leaves, so exactly
those can open every secret from the record that changes them. A command that leaves the full
nodes as they are carries none.

- `version` — The version of the value that was sealed. Sealing a value anew does not change it.
- `sealed` — The value, sealed to the full nodes the command leaves.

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
    pub holder_changes: Vec<HolderChange>,
    pub archived_at: Option<enco_core::DateTime<enco_core::Utc>>,
}
```

One entry of the root directory: a root, the changes of its tree's holder, and when it was
archived.

Entries are never removed, and what one holds is only added to. An archived root keeps its entry
and gives up its name.

- `root` — The root's creation record.
- `holder_changes` — Every change of the holder of its tree, in order; none while the node it was created to run
  on holds it.
- `archived_at` — The time its archive recorded; absent while it holds its name.

### `RootRecord::binding`

```rust
pub fn binding(&self) -> Binding
```

Who holds the root, with every Session under it: whom its latest change of holder names, or
the node it was created to run on.

### `RootRecord::held_by`

```rust
pub fn held_by(&self, node: NodeId) -> bool
```

Whether `node` holds the root, with every Session under it.

### `RootRecord::holder_in`

```rust
pub fn holder_in(&self, epoch: Epoch) -> Option<NodeId>
```

The node that held the tree in the hold `epoch`; none when it had no such hold yet.

### `RootRecord::arrival`

```rust
pub fn arrival(&self, written_in: Epoch) -> Option<&HolderChange>
```

The change that brought the tree to its holder, for a Session whose Log was last written in
the hold `written_in`; none when that is the hold the tree is in.

It is the latest one, or the latest takeover when there was one since: what the node it took
the tree from had done may be missing from the Log then, wherever the tree went after that.

### `RootRecord::archive`

```rust
pub fn archive(&self) -> Option<Archive>
```

The root's archive, which takes its whole tree; none while it is not archived.

Implements:

```rust
impl Clone for RootRecord
impl Debug for RootRecord
impl Eq for RootRecord
impl Hash for RootRecord
impl PartialEq for RootRecord
```

## enum `SaveMemoryRejection`

`src/decision.rs`

```rust
pub enum SaveMemoryRejection {
    AlreadyExists,
}
```

Why a request to save a memory was rejected.

- `AlreadyExists` — There is a memory with this identity.

Implements:

```rust
impl Clone for SaveMemoryRejection
impl Copy for SaveMemoryRejection
impl Debug for SaveMemoryRejection
impl<'de> Deserialize<'de> for SaveMemoryRejection
impl Eq for SaveMemoryRejection
impl Hash for SaveMemoryRejection
impl PartialEq for SaveMemoryRejection
impl Serialize for SaveMemoryRejection
```

## enum `SetSecretRejection`

`src/decision.rs`

```rust
pub enum SetSecretRejection {
    RecipientsMismatch,
}
```

Why a request to set a Space secret was rejected.

- `RecipientsMismatch` — The value's recipients are not exactly the Space's full nodes now.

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

## enum `SetVotersRejection`

`src/decision.rs`

```rust
pub enum SetVotersRejection {
    NotMembers {
        nodes: std::collections::BTreeSet<enco_core::NodeId>,
    },
    Even,
    TooManyWitnesses,
}
```

Why a list of the members that are to vote was rejected.

- `NotMembers` — These nodes on the list are no members.
  - `nodes` — The nodes, at least one.
- `Even` — The list names an even number of members, or none.
- `TooManyWitnesses` — Half of the list or more only vote.

Implements:

```rust
impl Clone for SetVotersRejection
impl Debug for SetVotersRejection
impl<'de> Deserialize<'de> for SetVotersRejection
impl Eq for SetVotersRejection
impl Hash for SetVotersRejection
impl PartialEq for SetVotersRejection
impl Serialize for SetVotersRejection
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

## enum `TakeAccountRejection`

`src/decision.rs`

```rust
pub enum TakeAccountRejection {
    AnotherHold,
    NotFullNode,
    HeldElsewhere,
}
```

Why a node was not given a channel account.

- `AnotherHold` — The hold the command was to follow is not the latest: another began since.
- `NotFullNode` — The node that was to hold the account is no full node of the Space.
- `HeldElsewhere` — Another node holds the account, and is not in the absence that the command goes by.

Implements:

```rust
impl Clone for TakeAccountRejection
impl Copy for TakeAccountRejection
impl Debug for TakeAccountRejection
impl<'de> Deserialize<'de> for TakeAccountRejection
impl Eq for TakeAccountRejection
impl Hash for TakeAccountRejection
impl PartialEq for TakeAccountRejection
impl Serialize for TakeAccountRejection
```

## struct `Term`

`src/lease.rs`

```rust
pub struct Term {
    pub goes_on: std::time::Duration,
    pub waited: std::time::Duration,
}
```

How long what a node holds stays with it once it is out of contact.

- `goes_on` — How long the node goes on after it asked for the confirmation it got last.
- `waited` — How long the others wait after they learned that it is absent.

  It is longer, by more than two clocks drift apart meanwhile.

### `Term::shorter`

```rust
pub fn shorter(self, other: Self) -> Self
```

The one of the two in which the node goes on for less long.

### `Term::of_trees`

```rust
pub const fn of_trees(uptime: Uptime) -> Self
```

How long the trees a full node holds stay with it, by whether its machine is there all the
time.

One that is gets the time to be brought back, by its own Agent if need be. One that is not
was most likely closed, and its work is to go on soon.

### `Term::of_channels`

```rust
pub const fn of_channels() -> Self
```

How long the channel accounts a full node holds stay with it, whichever node it is.

No one knows whether the owner writes while no node reads, so they are not left waiting. It
is longer than the control plane takes to have another node order its commands, so a node
that is there keeps its accounts meanwhile.

Implements:

```rust
impl Clone for Term
impl Copy for Term
impl Debug for Term
impl Eq for Term
impl PartialEq for Term
```

## struct `Told`

`src/follow.rs`

```rust
pub struct Told {
    pub pos: enco_core::CommitPos,
    pub previous: Option<enco_core::CommitPos>,
}
```

A commit as one node tells another of it.

Its number says how many commits come before it, and not which: after a takeover two nodes may
each have a commit of their own under one number. So whoever tells of a commit says which one is
right before it. Two nodes that have a commit at the same position have the same one, and the
same before it, for a hold has one writer who only adds at the end.

- `pos` — Where the commit stands.
- `previous` — The commit right before it, where whoever tells of it read it; none for the first.

Implements:

```rust
impl Clone for Told
impl Copy for Told
impl Debug for Told
impl Eq for Told
impl PartialEq for Told
```

## enum `Turn`

`src/account.rs`

```rust
pub enum Turn {
    Take {
        after: std::time::Duration,
        absence: Option<enco_core::AbsenceId>,
    },
    Ask(enco_core::NodeId),
    Wait,
}
```

What a node that may serve a channel account does to come to hold it.

- `Take` — It takes the account, unless another has by then.
  - `after` — How long it lets the others go first, from when it found that no one serves the account.
  - `absence` — The absence it goes by, when the node that holds the account is gone.
- `Ask` — It asks this node, which holds the account, to let go of it.
- `Wait` — It waits. The node that holds the account is there and is to keep it, or may still serve it.

Implements:

```rust
impl Clone for Turn
impl Copy for Turn
impl Debug for Turn
impl Eq for Turn
impl PartialEq for Turn
```

## enum `UpdateMemberRejection`

`src/decision.rs`

```rust
pub enum UpdateMemberRejection {
    UnknownMember,
    RelayTaken {
        url: enco_core::RelayUrl,
    },
    Witness,
}
```

Why a change of what a member declares of itself was rejected.

- `UnknownMember` — No member has the identity.
- `RelayTaken` — Another member already runs a relay there.
  - `url` — Where the member would have run its relay.
- `Witness` — An uptime was given for a witness, which is expected to be there all the time.

Implements:

```rust
impl Clone for UpdateMemberRejection
impl Debug for UpdateMemberRejection
impl<'de> Deserialize<'de> for UpdateMemberRejection
impl Eq for UpdateMemberRejection
impl Hash for UpdateMemberRejection
impl PartialEq for UpdateMemberRejection
impl Serialize for UpdateMemberRejection
```

## enum `UpdateMemoryRejection`

`src/decision.rs`

```rust
pub enum UpdateMemoryRejection {
    UnknownMemory,
}
```

Why a request to correct a memory was rejected.

- `UnknownMemory` — No memory has the identity: none was saved with it, or it was forgotten.

Implements:

```rust
impl Clone for UpdateMemoryRejection
impl Copy for UpdateMemoryRejection
impl Debug for UpdateMemoryRejection
impl<'de> Deserialize<'de> for UpdateMemoryRejection
impl Eq for UpdateMemoryRejection
impl Hash for UpdateMemoryRejection
impl PartialEq for UpdateMemoryRejection
impl Serialize for UpdateMemoryRejection
```

## enum `Violation`

`src/invariant.rs`

```rust
pub enum Violation {
    NameShared {
        name: enco_core::SessionName,
        roots: [enco_core::SessionId; 2],
    },
    Misplaced {
        session: enco_core::SessionId,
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
    ArchivedWithoutHalt {
        session: enco_core::SessionId,
    },
    UnarchivedUnder {
        session: enco_core::SessionId,
        parent: enco_core::SessionId,
    },
    SecretRecipientsMismatch {
        name: enco_core::SecretName,
    },
    EvenVoters {
        voters: std::collections::BTreeSet<enco_core::NodeId>,
    },
    RemovedNotAbsent {
        node: enco_core::NodeId,
    },
    TooManyWitnesses {
        voters: std::collections::BTreeSet<enco_core::NodeId>,
    },
}
```

One promise of a Space that the control plane, or a node's Sessions beside it, break.

- `NameShared` — Two unarchived roots hold one name.
  - `name` — What both roots are called.
  - `roots` — The two roots, in identity order.
- `Misplaced` — A Session has a row on this node, which has no trees: it is no member yet, or a witness.
  - `session` — The Session with the row.
- `Unmaterialized` — An unarchived root has no row on this node, which is or was a full node.
  - `root` — The root without a row.
- `Unlisted` — The node has a root row the directory does not list.
  - `root` — The unlisted row.
- `RootUnderParent` — The row of a listed root has a parent, so the rows under it need not form a tree.
  - `root` — The listed root.
  - `parent` — The parent its row names.
- `ArchivedWithoutHalt` — This node holds an archived Session that was not given the halt its archive brings.
  - `session` — The Session without its halt.
- `UnarchivedUnder` — The archive of a child took a Session's parent, and not the Session.
  - `session` — The Session it did not take.
  - `parent` — Its archived parent.
- `SecretRecipientsMismatch` — A secret holds a value whose recipients are not exactly the full nodes now.

  A value is sealed to the full nodes when it is set, and a command that changes who they are
  carries every value sealed anew to those it leaves.
  - `name` — The secret's name.
- `EvenVoters` — The Space is founded, and an even number of members votes, or none.

  An even number can spare no more of them than one fewer could, and with none no further
  command is ever decided.
  - `voters` — Those that vote.
- `RemovedNotAbsent` — A node was removed and is not absent, so the trees it holds are never taken over by
  themselves.
  - `node` — The removed node.
- `TooManyWitnesses` — Half of the members that vote or more only vote, so a majority need not have a full node.
  - `voters` — Those that vote.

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
pub fn align(control: &crate::Control, node: enco_core::NodeId, sessions: &NodeSessions) -> NodeSessionWrites
```

The changes that make `sessions`, those of `node`, follow `control`; none when they already do.

It compares the two states and never asks which command changed them, so a node that applies
commands in batches or installs a snapshot misses nothing they leave.

A full node has a row for every unarchived root once it is a member, and none before; a witness
never has any. One that joins applies the log from its start: if it took rows on the way, how
the log came in batches would decide which archived roots it has. A root archived before it had
a row gets none, for it never runs again; so does one whose creation and archive come in one
batch.

The archive of a root changes no row: the control plane says it for the whole tree.

Of a tree the node holds, every Session that is to stop gets its own halt: one that is archived,
with its root or with a child, and one under a Session for which a halt waits. The node may have
come to hold the tree only now, so who has its halt already is not asked.

## fn `follow`

`src/follow.rs`

```rust
pub fn follow(node: enco_core::NodeId, binding: enco_core::Binding, last: Option<enco_core::CommitPos>, shared: Option<enco_core::CommitPos>, told: Told) -> FollowStep
```

What `node`, whose copy of something held as `binding` ends at `last`, does as it is `told` of a
commit to it.

`shared` is the last commit of the copy that does not stand after the one right before the told
commit.

## fn `gives_way`

`src/account.rs`

```rust
pub fn gives_way(holder: enco_core::NodeId, node: enco_core::NodeId, listed: &[enco_core::NodeId], attendance: impl Fn(enco_core::NodeId) -> Attendance) -> bool
```

Whether `holder`, which holds an account, lets go of it for `node`, which can serve it, by the
nodes `listed` for it in the owner's order.

It does when the other comes first and has been there for a while. Both go by this: the one that
asks, and the one that is asked, by the list it serves the account under.

## fn `indispensable_voters`

`src/voting.rs`

```rust
pub fn indispensable_voters<'a>(members: &'a [enco_core::Member], voters: &std::collections::BTreeSet<enco_core::NodeId>) -> impl Iterator<Item = &'a enco_core::Member>
```

The `voting_members` that nothing can be decided without, though the others are a majority:
without it, no full node among the others reaches enough of them.

It judges by what `members`, the Space's members, declare: two nodes reach each other when one
of them declares an address, or a member that is there runs a relay. Whether what is declared
works is not known here. A voter that is alone on the list is none of these, for no other one
was ever to go on without it.

## fn `is_majority`

`src/voting.rs`

```rust
pub fn is_majority(count: usize, voters: &std::collections::BTreeSet<enco_core::NodeId>) -> bool
```

Whether `count` of `voters` are more than half of them.

## fn `turn`

`src/account.rs`

```rust
pub fn turn(node: enco_core::NodeId, listed: &[enco_core::NodeId], record: Option<&AccountRecord>, attendance: impl Fn(enco_core::NodeId) -> Attendance, others_first: bool) -> Turn
```

What `node`, one of the nodes `listed` for an account in the owner's order, does to come to hold
it as `record` stands, by how each node stands to `attendance`.

An account that the node holds by the record is one it held before it started again. It takes
that one anew, so whatever it had on its way then comes to nothing.

With `others_first` it goes after every other, wherever it is listed, and asks none to let go.
The others do not know of that, and those after it still let it go first: so it waits through
the whole list, its own place included.

## fn `violations`

`src/invariant.rs`

```rust
pub fn violations(control: &crate::Control, node: enco_core::NodeId, sessions: &crate::NodeSessions) -> Vec<Violation>
```

Every promise the control plane and this node's Sessions break.

It is empty after every batch the node applied and aligned. It is the one
statement of these promises, for whatever checks a node; what the control plane's tables keep
themselves, `Control::fold` keeps.

## fn `voting_members`

`src/voting.rs`

```rust
pub fn voting_members<'a>(members: &'a [enco_core::Member], voters: &std::collections::BTreeSet<enco_core::NodeId>) -> impl Iterator<Item = &'a enco_core::Member>
```

The ones of `members` that are among `voters`, in the order of `members`.

## const `SPACE_VERSION`

`src/version.rs`

```rust
pub const SPACE_VERSION: SpaceVersion = _;
```

The version this code speaks, which founding a Space records.
