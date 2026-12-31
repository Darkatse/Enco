<!-- Generated from rustdoc by `cargo xtask docs`. Do not edit. -->
# crate `enco_host`

`src/lib.rs`

Native storage, tools and context policies.

- module `channel` — Connections between a messaging protocol and Sessions.
- module `development` — Turns the plugin sources, `config.toml`, standing instructions and the node's own intent in a home into registrations, and registered versions back into files.
- module `key_file` — A node's private key files: each keeps one key as text, readable by this user alone, and is created once and never replaced.
- module `link` — The link between this node and the other members of its Space, as the host sees it.
- module `membership` — Changing who the Space's members are, and what this node declares of itself.
- module `memory` — The owner's memories: the control plane decides them, the store holds them, and a derived index finds them.
- module `secrets` — This node's secrets store: the one owner that seals, opens and publishes secrets.
- module `stand_in` — The `rm` that a command finds before the real one, and that only gives way to it when nothing protected would be lost.
- module `status` — Enco's state as `self_status` and `enco status` report it, what in it needs attention, what to do next, and the operational documents rendered from those facts.
- struct `BackgroundCommands` — This node's commands in the background.
- enum `CreatedTo` — What a store's database was created to do, recorded once by the first command that founds or joins a Space with it.
- struct `Entrant` — What a node brings to a Space besides its identity, whether it founds the Space or joins it.
- struct `Following` — Keeps a follower in step with what it follows until shutdown.
- struct `FullNodeStore` — The store of a full node: what every member keeps of the Space, and beside it the trees of Sessions.
- enum `InvalidManifest` — Bytes that are not an encoded `Manifest`.
- struct `InvalidSourcePath` — Text that is not a `SourcePath`: an empty, `.` or `..` part, a `\\`, or an absolute path.
- enum `Join` — How far a store created to join a Space has come.
- enum `JoinAs` — What a node joins a Space as: the kind of member it is to be, before it has the keys that kind takes.
- struct `Joining` — The store of a node that joins a Space, with its database open and its replica not started.
- struct `KnownNodes` — The nodes the Space has records of, and which of them vote, as of a position in its log.
- struct `MachineClock` — The steady clock of the machine the host runs on.
- struct `Manifest` — A stored source tree: each file's canonical relative path and the address of its bytes.
- struct `Memories` — The owner's memories on this node: what changes them and what recalls them.
- struct `MemoryContextSource` — Offers the pinned memories, and the memories recalled for a new message, to each Round.
- enum `MemoryError` — Why the memories could not be listed or recalled.
- struct `MemoryList` — Every memory, and which of them this node's index does not cover yet.
- struct `OngoingBackgroundCommand` — A command in the background that has not ended yet, as far as this node knows.
- enum `OpenStoreError` — Why opening, founding or joining a store's database could not proceed.
- struct `Opened` — The store of a member, with its database open and its replica not started.
- struct `Quorums` — The lists of voters in force in the Raft group, of each of which a majority is needed.
- struct `Recall` — Every memory, ranked for a query.
- struct `SourcePath` — A canonical UTF-8 path relative to a file tree, with `/` as its separator.
- struct `SpaceStore` — The store of a member of a Space: its database, and its replica of the Space's control plane, whose log and records live there.
- struct `StorePaths` — Files owned by the persistence adapter.
- struct `SystemClock` — Host wall clock; Log order is assigned independently by the Session.
- trait `SteadyClock` — A clock of this machine that goes on while the machine sleeps, and that is not set.
- fn `answer_questions` — Answer the other nodes' questions about Sessions to this node's host, side by side, until shutdown.
- fn `blob_path` — Address a blob without opening the store.
- fn `development_tool_specs` — The development tools' declarations, available before their handlers exist.
- fn `development_tools` — The development tools, running the same operations as the CLI.
- fn `memory_tool_specs` — The memory tools' declarations, available before their handlers exist.
- fn `memory_tools` — The memory tools, `memory_save`, `memory_update`, `memory_forget` and `memory_search`, acting on `memories`.
- fn `native_tool_specs` — The native tools' declarations, available before their handlers exist.
- fn `native_tools` — The native tools of `node`, whose home is `home`: the file tools, `message_send`, `shell_exec` and `shell_stop`.
- fn `self_status_spec` — The declaration of `self_status`, available before its handler is bound.
- fn `this_machine` — The machine this node runs on, read once as Enco starts.
- const `CONTENT_MAX_BYTES` — The most bytes one piece of registered content may have: a source file, a configuration original or a built artifact.
- const `LIFELINE` — The repair tools that every reply must offer, unless its profile sets `requires_lifeline = false`.
- const `TABLE_OWNERS` — Configuration ownership for the host components assembled by the application.

## struct `BackgroundCommands`

`src/background.rs`

```rust
pub struct BackgroundCommands {
    /* private fields */
}
```

This node's commands in the background.

It keeps the commands running that calls wait for no longer, tells their Sessions how they
ended, and stops them. It also says which have not ended yet, here and on the other nodes.

### `BackgroundCommands::start`

```rust
pub fn start(store: Arc<FullNodeStore>, home: Home, clock: Arc<dyn Clock>) -> Arc<Self>
```

Start the owner of the commands of `store`'s node, whose home is `home`.

It first tells the Sessions of those that ran here when Enco stopped.

### `BackgroundCommands::shutdown`

```rust
pub async fn shutdown(&self) -> Result<(), JoinError>
```

Stop every command that still runs here, and wait until each has ended.

Their Sessions are told once Enco has started again. No call may leave a command running
here any more.

## enum `CreatedTo`

`src/store/database.rs`

```rust
pub enum CreatedTo {
    Found,
    Join(JoinAs),
}
```

What a store's database was created to do, recorded once by the first command that founds
or joins a Space with it.

It decides what the node's replica may do before it has heard from another: only the replica
of a database created to found a Space forms the Space's Raft group by itself.

- `Found` — Found a Space, whose first member its node is.
- `Join` — Join a Space that exists, whose log its node takes from the members.

Implements:

```rust
impl Clone for CreatedTo
impl Copy for CreatedTo
impl Debug for CreatedTo
impl Eq for CreatedTo
impl PartialEq for CreatedTo
```

## struct `Entrant`

`src/store/membership.rs`

```rust
pub struct Entrant {
    pub name: enco_core::NodeName,
    pub kind: enco_core::MemberKind,
    pub identity_key: enco_core::IdentityKey,
    pub endpoint: enco_core::EndpointId,
    pub addresses: enco_core::Addresses,
}
```

What a node brings to a Space besides its identity, whether it founds the Space or joins
it.

- `name` — The node's name in the Space.
- `kind` — What it is to be a member for; a node that founds a Space is a full node.
- `identity_key` — The public half of the key pair the node proves itself with to other members.
- `endpoint` — What other members address the node's end of a connection by.
- `addresses` — Where other members can dial the node.

### `Entrant::member`

```rust
pub fn member(self, node: NodeId) -> Member
```

The record of `node` that brings this; it runs no relay until it declares one.

Implements:

```rust
impl Clone for Entrant
impl Debug for Entrant
```

## struct `Following`

`src/following.rs`

```rust
pub struct Following {
    /* private fields */
}
```

Keeps a follower in step with what it follows until shutdown.

### `Following::shutdown`

```rust
pub async fn shutdown(&self) -> Result<(), JoinError>
```

Stop following, after the step in progress finishes.

Implements:

```rust
impl Drop for Following
```

## struct `FullNodeStore`

`src/store.rs`

```rust
pub struct FullNodeStore {
    /* private fields */
}
```

The store of a full node: what every member keeps of the Space, and beside it the trees of
Sessions.

They are in one database: the trees this node holds, and its copies of those that others hold.

### `FullNodeStore::take_account`

`src/store/accounts.rs`

```rust
pub async fn take_account(&self, account: &ChannelAccount, absence: Option<AbsenceId>) -> Result<Option<HeldAccount>, SubmitError>
```

Have the control plane give `account` to this node, where `turn` said it may take it; none
when another node has it by then.

The connection goes on from the state this node has of it.

### `FullNodeStore::connection_state`

`src/store/connections.rs`

```rust
pub async fn connection_state(&self, account: &ChannelAccount) -> Result<Option<serde_json::Value>, StoreError>
```

The state of the connection of `account`, as this node has it; none before the first.

### `FullNodeStore::connection_update_seen`

`src/store/connections.rs`

```rust
pub async fn connection_update_seen(&self, account: &ChannelAccount, update: &str) -> Result<bool, StoreError>
```

Whether the connection of `account` accepted `update` before, by what this node has.

### `FullNodeStore::sessions_to_follow`

`src/store/connections.rs`

```rust
pub async fn sessions_to_follow(&self, account: &ChannelAccount, among: SessionChange) -> Result<Vec<SessionId>, StoreError>
```

The Sessions that the connection of `account` delivers for, as far as `among` names them.

They took an input from the account, by their Logs here, whichever node gave it to them. One
whose Log has ended is among them until the connection is done with it, through that end.

### `FullNodeStore::over`

```rust
pub async fn over(space: Arc<SpaceStore>, workspace: PathBuf) -> Result<Self, StoreError>
```

The store of the full node of `space`; a root created through it starts in `workspace`.

From then on it answers what the other nodes ask of trees, follows those they hold, and
hands them the inputs for their Sessions. Fails for a witness, which has no trees.

### `FullNodeStore::space`

```rust
pub fn space(&self) -> &Arc<SpaceStore>
```

What this node keeps of the Space, as every member does.

### `FullNodeStore::member`

```rust
pub fn member(&self) -> &Member
```

This node's member record, as it was when the store opened.

### `FullNodeStore::close`

```rust
pub async fn close(&self) -> Result<(), StoreError>
```

Stop what goes on between this node and the others for their trees, then close `space`.

It returns once every task of each has ended and let go of the database. Call it last, once
everything that writes to the store has stopped. The database can be opened again as soon as
this store is then dropped. Fails when one of them had panicked, after the same wait.

Implements:

```rust
impl RemoteNodes for crate::store::FullNodeStore
impl Store for super::FullNodeStore
```

## enum `InvalidManifest`

`src/store/manifest.rs`

```rust
pub enum InvalidManifest {
    Malformed(serde_json::Error),
    NotCanonical,
}
```

Bytes that are not an encoded `Manifest`.

- `Malformed` — Not a JSON object that maps canonical paths to content addresses.
- `NotCanonical` — A manifest written in other bytes than `Manifest::encode` gives it, whose address would
  therefore not be the tree's.

Implements:

```rust
impl Debug for InvalidManifest
impl Display for InvalidManifest
impl Error for InvalidManifest
impl From<Error> for InvalidManifest
```

## struct `InvalidSourcePath`

`src/store/manifest.rs`

```rust
pub struct InvalidSourcePath(/* private field */);
```

Text that is not a `SourcePath`: an empty, `.` or `..` part, a `\\`, or an absolute path.

Implements:

```rust
impl Clone for InvalidSourcePath
impl Debug for InvalidSourcePath
impl Display for InvalidSourcePath
impl Eq for InvalidSourcePath
impl Error for InvalidSourcePath
impl From<InvalidSourcePath> for HostFault
impl PartialEq for InvalidSourcePath
```

## enum `Join`

`src/store/opening.rs`

```rust
pub enum Join {
    Joined(Member),
    Underway(Joining),
}
```

How far a store created to join a Space has come.

- `Joined` — The node has joined: the database holds its record.
- `Underway` — The node has not joined yet; its store takes the Space's log.

## enum `JoinAs`

`src/store/database.rs`

```rust
pub enum JoinAs {
    FullNode,
    Witness,
}
```

What a node joins a Space as: the kind of member it is to be, before it has the keys that kind
takes.

It is recorded before the node first asks to join, and holds for every later try. The Space's
secrets are sealed to a full node as it asks, and the log keeps them even when the join is
refused, so a node that asked as a full node never becomes a witness.

- `FullNode` — To run Sessions: it asks with a key that the Space's secrets are sealed to.
- `Witness` — To vote alone: it has no such key, and gets no secret.

Implements:

```rust
impl Clone for JoinAs
impl Copy for JoinAs
impl Debug for JoinAs
impl Eq for JoinAs
impl PartialEq for JoinAs
```

## struct `Joining`

`src/store/opening.rs`

```rust
pub struct Joining {
    /* private fields */
}
```

The store of a node that joins a Space, with its database open and its replica not started.

### `Joining::own`

```rust
pub fn own(&self) -> &Member
```

The record this node asks the Space to hold.

### `Joining::follow`

```rust
pub async fn follow(self, link: Arc<dyn Link>, give_up: &CancellationToken) -> Result<Option<Member>, OpenStoreError>
```

Take the Space's log over `link` until this node's database holds the node's own
record, and return that record; none when `give_up` is cancelled first.

The replica has stopped and let go of the database when this returns. What it took
stays: a join given up is taken up again by calling this on the store once more. Fails
with `OpenStoreError::Removed` when the node learns first that it was removed again, and
with `OpenStoreError::Store`, carrying the replica's own reason, when the replica stops
before the record is held.

## struct `KnownNodes`

`src/store/consensus/published.rs`

```rust
pub struct KnownNodes {
    pub as_of: Option<u64>,
    pub members: Vec<enco_core::Member>,
    pub voters: std::collections::BTreeSet<enco_core::NodeId>,
    pub quorums: super::quorums::Quorums,
    pub removed: Vec<enco_core::Member>,
    pub absent: std::collections::BTreeMap<enco_core::NodeId, enco_core::AbsenceId>,
}
```

The nodes the Space has records of, and which of them vote, as of a position in its log.

- `as_of` — The index of a log entry that they are the state after; none before the first. Of two, the
  one with the later entry is the newer.
- `members` — The Space's members, in node-identity order; none before the Space is founded.
- `voters` — The members that are to vote on the order of commands, as the owner named them.
- `quorums` — Whose votes count, which follows the change to `voters` a moment later.
- `removed` — The nodes that were removed from the Space, each with the record it had, in node-identity
  order.
- `absent` — The absence each node is in that is recorded as out of contact, a removed one's included.

### `KnownNodes::member`

```rust
pub fn member(&self, node: NodeId) -> Option<&Member>
```

The record of `node`; none when it is no member.

Implements:

```rust
impl Clone for KnownNodes
impl Debug for KnownNodes
impl Default for KnownNodes
impl<'de> Deserialize<'de> for KnownNodes
impl Eq for KnownNodes
impl PartialEq for KnownNodes
impl Serialize for KnownNodes
```

## struct `MachineClock`

`src/clock.rs`

```rust
pub struct MachineClock;
```

The steady clock of the machine the host runs on.

Implements:

```rust
impl SteadyClock for MachineClock
```

## struct `Manifest`

`src/store/manifest.rs`

```rust
pub struct Manifest(/* private field */);
```

A stored source tree: each file's canonical relative path and the address of its bytes.

A tree's registered address is `Manifest::hash`, the address of its only byte form: a compact
JSON object with one key per file in UTF-8 byte order.

### `Manifest::decode`

```rust
pub fn decode(bytes: &[u8]) -> Result<Self, InvalidManifest>
```

The manifest `bytes` encode.

Fails unless they are exactly what `Manifest::encode` gives for it, so the address of
the bytes read is the `Manifest::hash` of what they decode to.

### `Manifest::encode`

```rust
pub fn encode(&self) -> Vec<u8>
```

The only byte form of this manifest, whose `ContentHash` addresses the tree.

### `Manifest::hash`

```rust
pub fn hash(&self) -> ContentHash
```

Content address of the encoded manifest, which registers the tree as a whole.

### `Manifest::files`

```rust
pub fn files(&self) -> &BTreeMap<SourcePath, ContentHash>
```

Every file in the tree, ordered by canonical path.

### `Manifest::into_files`

```rust
pub fn into_files(self) -> BTreeMap<SourcePath, ContentHash>
```

Consume the manifest into its path-to-address map.

### `Manifest::get`

```rust
pub fn get(&self, path: &SourcePath) -> Option<ContentHash>
```

The file address recorded at `path`, when the tree holds that path.

### `Manifest::addresses`

```rust
pub fn addresses(&self) -> impl Iterator<Item = ContentHash> + '_
```

The address of each file, in path order; it repeats when several files hold the same bytes.

### `Manifest::changes`

```rust
pub fn changes<'a>(&'a self, other: &'a Self) -> BTreeSet<&'a SourcePath>
```

Paths whose presence or file address differs between this manifest and `other`.

Implements:

```rust
impl Clone for Manifest
impl Debug for Manifest
impl Default for Manifest
impl Eq for Manifest
impl FromIterator<(SourcePath, ContentHash)> for Manifest
impl PartialEq for Manifest
```

## struct `Memories`

`src/memory.rs`

```rust
pub struct Memories {
    /* private fields */
}
```

The owner's memories on this node: what changes them and what recalls them.

### `Memories::recall`

`src/memory/recall.rs`

```rust
pub async fn recall(&self, query: &str, cancel: &CancellationToken) -> Result<Recall, MemoryError>
```

Rank every memory for `query`, the closest first; those that do not match it follow, the
latest changed first.

Meaning and keywords rank them together. That takes a vector for each memory, so those that
have none are embedded first; when the embedding service cannot, keywords alone rank all of
them.

### `Memories::open`

```rust
pub async fn open(store: Arc<FullNodeStore>, registry: Arc<Registry>, clock: Arc<dyn Clock>, index_path: PathBuf) -> Result<Arc<Self>, MemoryError>
```

The memories in `store`, with the index in the directory `index_path` in step with them.

Those the index does not cover are embedded when something is recalled.

### `Memories::save`

```rust
pub async fn save(&self, command: CommandId, text: Statement, pinned: bool) -> Result<MemoryId, SubmitError>
```

Save a memory that says `text`, as the command `command`; the identity it has.

The command is derived from what asks for the change, so a request made again is decided
once. This node holds the change when it returns, and the other nodes do as they hear of it.

### `Memories::update`

```rust
pub async fn update(&self, command: CommandId, id: MemoryId, text: Option<Statement>, pinned: Option<bool>) -> Result<bool, SubmitError>
```

Correct the memory `id`, as the command `command`, in what is given; whether there is such a
memory.

### `Memories::forget`

```rust
pub async fn forget(&self, command: CommandId, id: MemoryId) -> Result<bool, SubmitError>
```

Forget the memory `id`, as the command `command`; whether there was such a memory.

### `Memories::pinned`

```rust
pub async fn pinned(&self) -> Result<Vec<Memory>, MemoryError>
```

Every pinned memory, in identity order: the same order on every node, whichever node it was
pinned on.

### `Memories::list`

```rust
pub async fn list(&self) -> Result<MemoryList, MemoryError>
```

Every memory and what the index lacks of them, without contacting the embedding service.

## struct `MemoryContextSource`

`src/memory/context.rs`

```rust
pub struct MemoryContextSource {
    /* private fields */
}
```

Offers the pinned memories, and the memories recalled for a new message, to each Round.

### `MemoryContextSource::new`

```rust
pub fn new(memories: Arc<Memories>) -> Self
```

Offer what `memories` holds.

Implements:

```rust
impl ContextSource for MemoryContextSource
```

## enum `MemoryError`

`src/memory.rs`

```rust
pub enum MemoryError {
    Registry(enco_kernel::RegistryError),
    Store(enco_kernel::StoreError),
    Index(String),
    Cancelled,
}
```

Why the memories could not be listed or recalled.

- `Registry` — The registry failed while the embedding plugin's result was reported to it.
- `Store` — The store could not read them.
- `Index` — The index cannot be read or written; deleting it while Enco is stopped rebuilds it.
- `Cancelled` — The caller cancelled the operation.

Implements:

```rust
impl Debug for MemoryError
impl Display for MemoryError
impl Error for MemoryError
impl From<RegistryError> for MemoryError
impl From<StoreError> for MemoryError
```

## struct `MemoryList`

`src/memory.rs`

```rust
pub struct MemoryList {
    pub memories: Vec<Memory>,
    pub unindexed: Vec<MemoryId>,
}
```

Every memory, and which of them this node's index does not cover yet.

- `memories` — Every memory, the pinned ones first and the latest changed leading.
- `unindexed` — The memories the index does not cover yet.

Implements:

```rust
impl<'de> Deserialize<'de> for MemoryList
impl Serialize for MemoryList
```

## struct `OngoingBackgroundCommand`

`src/store/background.rs`

```rust
pub struct OngoingBackgroundCommand {
    pub session: SessionRef,
    pub call: CallId,
    pub command: BackgroundCommand,
}
```

A command in the background that has not ended yet, as far as this node knows.

- `session` — The Session it belongs to.
- `call` — The call that started it, whose ID is the ID of the command.
- `command` — Its command line, where it runs, since when, and where its output goes; in JSON its fields
  sit beside the others.

Implements:

```rust
impl Clone for OngoingBackgroundCommand
impl Debug for OngoingBackgroundCommand
impl PartialEq for OngoingBackgroundCommand
impl Serialize for OngoingBackgroundCommand
```

## enum `OpenStoreError`

`src/store/error.rs`

```rust
pub enum OpenStoreError {
    SchemaVersion {
        found: u32,
        expected: u32,
    },
    InUse,
    SpaceVersion {
        found: u32,
        expected: u32,
    },
    NotFounded,
    JoinUnfinished,
    CreatedToFound,
    CreatedToJoin,
    Removed,
    Store(enco_kernel::StoreError),
}
```

Why opening, founding or joining a store's database could not proceed.

- `SchemaVersion` — The authority uses another schema version; opening it never deletes or migrates data.
  - `found` — Version recorded in the database.
  - `expected` — Version understood by this binary.
- `InUse` — Another store has the database open; a database is used by one at a time.
- `SpaceVersion` — The Space was founded at another version than this host speaks; nothing was changed.
  - `found` — Version the Space records.
  - `expected` — Version this binary speaks.
- `NotFounded` — The store's Space has not been founded, and the store opens only a founded one.
- `JoinUnfinished` — The store was created to join a Space, and this node's own record has not reached it.
- `CreatedToFound` — The store was created to found a Space of its own; a node joins one with a new store.
- `CreatedToJoin` — The store was created to join a Space; a node founds one with a new store.
- `Removed` — The store's node was removed from its Space, which nothing takes back; its machine joins
  again as another node, with a new store.
- `Store` — This node's own store failed.

Implements:

```rust
impl Clone for OpenStoreError
impl Debug for OpenStoreError
impl Display for OpenStoreError
impl Error for OpenStoreError
impl From<StoreError> for OpenStoreError
```

## struct `Opened`

`src/store/opening.rs`

```rust
pub struct Opened {
    /* private fields */
}
```

The store of a member, with its database open and its replica not started.

It gives what the node's link to the other members is bound from; `Opened::serve` then
starts the replica over that link.

### `Opened::member`

```rust
pub fn member(&self) -> &Member
```

This node's record in the Space, as the database holds it.

### `Opened::newest_nodes`

```rust
pub fn newest_nodes(&self) -> watch::Receiver<Arc<KnownNodes>>
```

The newest records of the Space's nodes that this node has, for its link to go by.

They are those the store goes on applying, or later ones that another member gave this node
while it heard from no one that sends it the log.

### `Opened::serve`

```rust
pub async fn serve(self, link: Arc<dyn Link>, clock: Arc<dyn SteadyClock>) -> Result<Arc<SpaceStore>, StoreError>
```

Start this node's replica of the Space's control plane, which reaches the other members
over `link`; how long the node was out of contact goes by `clock`.

On a node that votes alone this returns once the database reflects everything decided
before. On any other it waits for no one: the database may lag behind what the Space has
decided, and catches up as the log reaches the node.

## struct `Quorums`

`src/store/consensus/quorums.rs`

```rust
pub struct Quorums(/* private field */);
```

The lists of voters in force in the Raft group, of each of which a majority is needed.

There is one, or while who votes is being changed, the one before beside the new one. Of the
replica of a node that has joined no Space yet there is none.

Implements:

```rust
impl Clone for Quorums
impl Debug for Quorums
impl Default for Quorums
impl<'de> Deserialize<'de> for Quorums
impl Eq for Quorums
impl PartialEq for Quorums
impl Serialize for Quorums
```

## struct `Recall`

`src/memory/recall.rs`

```rust
pub struct Recall {
    pub memories: Vec<Memory>,
    pub keywords_only: Option<Failure>,
}
```

Every memory, ranked for a query.

- `memories` — Every memory as the store holds it now, the closest to the query first.
- `keywords_only` — Why keywords alone ranked them, when they did; callers must say so.

## struct `SourcePath`

`src/store/manifest.rs`

```rust
pub struct SourcePath(/* private field */);
```

A canonical UTF-8 path relative to a file tree, with `/` as its separator.

### `SourcePath::as_str`

```rust
pub fn as_str(&self) -> &str
```

The path as text, with `/` between its parts.

Implements:

```rust
impl AsRef<Path> for SourcePath
impl Borrow<str> for SourcePath
impl Clone for SourcePath
impl Debug for SourcePath
impl<'de> Deserialize<'de> for SourcePath
impl Display for SourcePath
impl Eq for SourcePath
impl FromStr for SourcePath
impl Ord for SourcePath
impl PartialEq for SourcePath
impl PartialOrd for SourcePath
impl Serialize for SourcePath
```

## struct `SpaceStore`

`src/store/space.rs`

```rust
pub struct SpaceStore {
    /* private fields */
}
```

The store of a member of a Space: its database, and its replica of the Space's control plane,
whose log and records live there.

### `SpaceStore::unavailable`

`src/store/consensus.rs`

```rust
pub fn unavailable(&self) -> Option<Unavailable>
```

Why the control plane takes no command from this node now; none while it takes them.

It says how things stand now. A command waits a while for them to change, as when the voters
are electing another leader.

### `SpaceStore::open`

`src/store/opening.rs`

```rust
pub async fn open(paths: StorePaths) -> Result<Opened, OpenStoreError>
```

Open the database of a store whose node is a member of its Space.

Nothing is written. Fails with `OpenStoreError::NotFounded` when the store has no
database or its Space was never founded, which `SpaceStore::found` does and recovers,
and with `OpenStoreError::JoinUnfinished` when the database was created to join a Space
and does not hold its node's record yet. Fails with `OpenStoreError::Removed` once the
node knows that it was removed from its Space. Fails as well when another store has the
database open, or when the database has another schema version, or its Space another
version, than this host speaks.

### `SpaceStore::found`

`src/store/opening.rs`

```rust
pub async fn found<E: From<OpenStoreError>>(paths: &StorePaths, entrant: impl FnOnce() -> Result<Entrant, E>) -> Result<Member, E>
```

Make sure the Space of the store at `paths` is founded; returns this node's member
record as the Space holds it.

A founded Space is left as it is: no replica runs, nothing is written and `entrant` is
not asked, so the record may differ from what `entrant` would give. Otherwise this node
founds the Space as its first member with what `entrant` gives, and the replica has
stopped when this returns. A new database is created only once `entrant` has given its
answer, and a founding that a crash left committed is recovered, not repeated. Fails like
`SpaceStore::open` when the database is in use or of another version, with
`OpenStoreError::JoinUnfinished` when it was created to join a Space it has not finished
joining, and with `OpenStoreError::CreatedToJoin` when it has: a store created to join is
not founded.

### `SpaceStore::joining`

`src/store/opening.rs`

```rust
pub async fn joining<E: From<OpenStoreError>>(paths: &StorePaths, join_as: JoinAs, entrant: impl FnOnce(JoinAs) -> Result<Entrant, E>) -> Result<Join, E>
```

Open the database of a store whose node joins a Space, creating it with a new node
identity when the store has none; how far the join has come.

A new database is created to join as `join_as`; one that is there goes on as it was created,
under the identity it holds. `entrant` gives what the node brings as what it joins as. It is
asked first when the store has no database, and nothing is created when it cannot answer;
it is asked again while the join is under way. It is not asked at all when the database was
created to found a Space, which fails with `OpenStoreError::CreatedToFound`, nor when the
database already holds the node's record, which is then the answer. Fails like
`SpaceStore::open` when the database is in use or of another version.

### `SpaceStore::member`

```rust
pub fn member(&self) -> &Member
```

This node's member record, as it was when the store opened.

### `SpaceStore::created_to`

```rust
pub fn created_to(&self) -> CreatedTo
```

What this store's database was created to do: found a Space or join one.

### `SpaceStore::control_plane`

```rust
pub async fn control_plane(&self) -> Result<ControlPlane, StoreError>
```

The Space's control plane as this node has applied it.

### `SpaceStore::removed`

```rust
pub async fn removed(&self)
```

Wait until this node knows that it was removed from its Space.

It learns so from its own log, or from a member that says so over the link. Its store is
then not opened again: every later try fails with
`OpenStoreError::Removed`.

### `SpaceStore::close`

```rust
pub async fn close(&self) -> Result<(), StoreError>
```

Stop this node's replica, and wait until its tasks have let go of the database.

Call it last, once everything that writes to the store has stopped. The database can be
opened again as soon as this store is then dropped. Fails when the replica, or an answer to
another member, had panicked, after the same wait.

## struct `StorePaths`

`src/store/opening.rs`

```rust
pub struct StorePaths {
    pub home: Home,
    pub db: std::path::PathBuf,
    pub blobs: std::path::PathBuf,
    pub artifacts: std::path::PathBuf,
}
```

Files owned by the persistence adapter.

- `home` — The home of the node, by which a file in it is named in text.
- `db` — SQLite authority.
- `blobs` — Content-addressed files the Agent and the owner read by path; removable history.
- `artifacts` — Retained content-addressed components.

## struct `SystemClock`

`src/clock.rs`

```rust
pub struct SystemClock;
```

Host wall clock; Log order is assigned independently by the Session.

Implements:

```rust
impl Clock for SystemClock
```

## trait `SteadyClock`

`src/clock.rs`

```rust
pub trait SteadyClock: Send + Sync + 'static
```

A clock of this machine that goes on while the machine sleeps, and that is not set.

What a node promised of a time holds by it: the timers of a process stand still while the
machine sleeps, and the wall clock may be set to any time.

### `SteadyClock::now`

```rust
fn now(&self) -> Moment
```

The moment it is.

## fn `answer_questions`

`src/questions.rs`

```rust
pub fn answer_questions(kernel: std::sync::Arc<enco_kernel::Kernel>, store: &crate::store::FullNodeStore) -> crate::following::Following
```

Answer the other nodes' questions about Sessions to this node's host, side by side, until
shutdown.

The questions are taken from `store` from now on, and each is answered by `kernel` as it is
then. One that this node fails to answer is let go of, and the node that asked finds no answer.

A call runs until its tool has ended, which it is told to once no one waits for the outcome any
more or this node shuts down.

## fn `blob_path`

`src/store/content.rs`

```rust
pub fn blob_path(blobs: &std::path::Path, hash: &enco_core::ContentHash) -> std::path::PathBuf
```

Address a blob without opening the store.

## fn `development_tool_specs`

`src/tools/development.rs`

```rust
pub fn development_tool_specs() -> Result<Vec<ToolSpec>, SchemaError>
```

The development tools' declarations, available before their handlers exist.

The registry needs the names before it binds the handlers.

## fn `development_tools`

`src/tools/development.rs`

```rust
pub fn development_tools(development: std::sync::Arc<crate::development::Development>, registry: std::sync::Arc<enco_kernel::Registry>) -> Result<Vec<std::sync::Arc<dyn Tool>>, SchemaError>
```

The development tools, running the same operations as the CLI.

## fn `memory_tool_specs`

`src/memory/tools.rs`

```rust
pub fn memory_tool_specs() -> Result<Vec<ToolSpec>, SchemaError>
```

The memory tools' declarations, available before their handlers exist.

## fn `memory_tools`

`src/memory/tools.rs`

```rust
pub fn memory_tools(memories: std::sync::Arc<super::Memories>) -> Result<Vec<std::sync::Arc<dyn Tool>>, SchemaError>
```

The memory tools, `memory_save`, `memory_update`, `memory_forget` and `memory_search`, acting
on `memories`.

## fn `native_tool_specs`

`src/tools.rs`

```rust
pub fn native_tool_specs() -> Result<Vec<enco_core::ToolSpec>, enco_core::SchemaError>
```

The native tools' declarations, available before their handlers exist.

## fn `native_tools`

`src/tools.rs`

```rust
pub fn native_tools(node: enco_core::NodeId, home: enco_core::Home, secrets: std::sync::Arc<dyn Secrets>, background: std::sync::Arc<crate::background::BackgroundCommands>) -> Result<Vec<std::sync::Arc<dyn Tool>>, enco_core::SchemaError>
```

The native tools of `node`, whose home is `home`: the file tools, `message_send`, `shell_exec`
and `shell_stop`.

A relative path is resolved against each Round's working directory. The tools share the
working-directory checks and ordinary Tool dispatch. `shell_exec` gives its command the
registered variables, reading the secrets among them from `secrets`. A command that takes longer
than its call waits is kept running by `background`, and `shell_stop` stops it there.

## fn `self_status_spec`

`src/status/tool.rs`

```rust
pub fn self_status_spec() -> enco_core::ToolSpec
```

The declaration of `self_status`, available before its handler is bound.

## fn `this_machine`

`src/machine.rs`

```rust
pub async fn this_machine() -> enco_core::Machine
```

The machine this node runs on, read once as Enco starts.

A machine that does not say how much memory it has is described without it.

## const `CONTENT_MAX_BYTES`

`src/store/content.rs`

```rust
pub const CONTENT_MAX_BYTES: usize = super::consensus::COMMAND_MAX_BYTES;
```

The most bytes one piece of registered content may have: a source file, a configuration
original or a built artifact.

It is the most a command to the control plane may take, so content crosses to another member
in one message as a command does. Whoever prepares a registration checks it.

## const `LIFELINE`

`src/tools.rs`

```rust
pub const LIFELINE: [&str; 9] = _;
```

The repair tools that every reply must offer, unless its profile sets
`requires_lifeline = false`.

They are the minimum the Agent needs to repair Enco, in safe mode and in ordinary operation.

## const `TABLE_OWNERS`

`src/lib.rs`

```rust
pub const TABLE_OWNERS: [enco_kernel::TableOwner; 2] = _;
```

Configuration ownership for the host components assembled by the application.

# module `enco_host::channel`

`src/channel.rs`

Connections between a messaging protocol and Sessions.

A connection owns its routing state; adapters own only protocol interpretation. An account has a
connection on the node that holds it, and the nodes the owner lists for it take turns at that.

- struct `channel::Channel` — The connection of an account that this node holds.
- struct `channel::ChannelDeps` — What every connection of this node works with.
- enum `channel::ChannelError` — Why a connection stopped or could not start.
- struct `channel::ChannelFailure` — Why a connection failed, and the recorded mapper call responsible, when one exists.
- enum `channel::ChannelState` — Where a configured connection is in its life.
- struct `channel::ChannelStatus` — A connection's state, and the deliveries that failed for good.
- struct `channel::ChannelSupervisor` — Maintains the configured connections, and waits until one has stopped before it replaces it.
- struct `channel::ConnectionSettings` — One configured account and its host routing policy.
- struct `channel::DeliveryFailure` — A delivery that failed for good, and whose reply it was.
- struct `channel::HeldAccount` — A channel account that this node took, and holds until it lets go of it or another node takes it over.
- const `channel::TABLE_OWNER` — Named connection tables, interpreted by the host and admitted by the registry.

## struct `channel::Channel`

`src/channel.rs`

```rust
pub struct Channel {
    /* private fields */
}
```

The connection of an account that this node holds.

Shutdown signals the connection actor and all its helpers, then waits for them.

### `channel::Channel::start`

```rust
pub fn start(deps: ChannelDeps, identified: Arc<dyn IdentifiedChannel>, held: HeldAccount, settings: ConnectionSettings, code: CodeRef, stop: &CancellationToken) -> Self
```

Start the connection of the `identified` account in the hold `held`.

It carries addressed messages to Sessions and their replies back until shutdown, until
`stop` is cancelled, or until the hold ends.

### `channel::Channel::status`

```rust
pub async fn status(&self) -> Result<ChannelStatus, KernelError>
```

The connection's state and its latest failed deliveries.

### `channel::Channel::shutdown`

```rust
pub async fn shutdown(&self) -> Result<(), ChannelError>
```

Stop the connection and wait until it and its helpers have stopped.

Implements:

```rust
impl Drop for Channel
```

## struct `channel::ChannelDeps`

`src/channel.rs`

```rust
pub struct ChannelDeps {
    pub kernel: std::sync::Arc<enco_kernel::Kernel>,
    pub store: std::sync::Arc<crate::store::FullNodeStore>,
    pub clock: std::sync::Arc<dyn Clock>,
    pub node_overview: crate::status::NodeOverview,
}
```

What every connection of this node works with.

- `kernel` — Takes the input, and gives what the Sessions say.
- `store` — Holds the accounts, and keeps what their connections commit.
- `clock` — Gives an input the time it arrived.
- `node_overview` — Says what `/status` and the receipts show of this node beside a Session.

Implements:

```rust
impl Clone for ChannelDeps
```

## enum `channel::ChannelError`

`src/channel.rs`

```rust
pub enum ChannelError {
    Kernel(enco_kernel::KernelError),
    Store(enco_kernel::StoreError),
    Registry(enco_kernel::RegistryError),
    State(serde_json::Error),
    Protocol(enco_kernel::ChannelCallError),
    Task(String),
    Unjoined(tokio::task::JoinError),
    Config(String),
}
```

Why a connection stopped or could not start.

- `Kernel` — The kernel failed to accept input or report Session facts.
- `Store` — What the store has of the account could not be read or written.
- `Registry` — The registry failed while reporting a mapper call's result.
- `State` — The stored connection state cannot be read.
- `Protocol` — The protocol failed in a way that stops the connection.
- `Task` — A task of the connection stopped unexpectedly.
- `Unjoined` — The connection's task did not complete its cleanup, so its helpers may still be running.
- `Config` — The channel's configuration is invalid, such as a malformed bot token.

Implements:

```rust
impl Debug for ChannelError
impl Display for ChannelError
impl Error for ChannelError
impl From<&ChannelError> for ChannelFailure
impl From<ChannelCallError> for ChannelError
impl From<Error> for ChannelError
impl From<KernelError> for ChannelError
impl From<RegistryError> for ChannelError
impl From<StoreError> for ChannelError
```

## struct `channel::ChannelFailure`

`src/channel.rs`

```rust
pub struct ChannelFailure {
    pub reason: String,
    pub origin: Option<MappingOrigin>,
}
```

Why a connection failed, and the recorded mapper call responsible, when one exists.

- `reason` — The failure as the owner reads it.
- `origin` — The recorded mapper call responsible, when one exists.

Implements:

```rust
impl Clone for ChannelFailure
impl From<&ChannelError> for ChannelFailure
impl Serialize for ChannelFailure
```

## enum `channel::ChannelState`

`src/channel.rs`

```rust
pub enum ChannelState {
    Opening {
        retrying: Option<ChannelFailure>,
    },
    Standby {
        holder: Option<NodeName>,
        others_first: Option<ChannelFailure>,
        copy_stopped: Option<String>,
    },
    Running,
    Stopped {
        failure: Option<ChannelFailure>,
    },
    Duplicate {
        served_by: String,
    },
    AwaitingSecret {
        secret: SecretName,
    },
    Elsewhere {
        nodes: Nodes,
    },
}
```

Where a configured connection is in its life.

- `Opening` — Identifying the account; while it retries, the latest retryable failure.
  - `retrying` — The failure the next attempt follows, absent before any failed.
- `Standby` — This node can serve the account, and takes it when its turn comes.
  - `holder` — The node that holds the account now; absent while none does.
  - `others_first` — Why this node lets the others listed go first for now, wherever the owner lists it: what
    the service failed with when this node last served the account.
  - `copy_stopped` — Why the copy this node keeps of the connection takes nothing more, if so: once it took
    the account it would go on from there.
- `Running` — Receiving and delivering, or waiting to while this node is out of contact.
- `Stopped` — Stopped by shutdown or a change, or on a failure that needs the owner.
  - `failure` — Why it stopped, when it stopped on a failure.
- `Duplicate` — Not started, because another connection of this node serves the account, or is to.
  - `served_by` — The name of that connection.
- `AwaitingSecret` — Not started, because a secret the account reads is not open on this node; it opens once
  the owner sets it.
  - `secret` — The first such secret, by name.
- `Elsewhere` — Not for this node: the owner lists others for the account.

  Which account it is takes the account's secrets to find out, so this node does not know
  which of them serves it.
  - `nodes` — The nodes listed.

Implements:

```rust
impl Clone for ChannelState
impl Serialize for ChannelState
```

## struct `channel::ChannelStatus`

`src/channel.rs`

```rust
pub struct ChannelStatus {
    pub name: String,
    pub account: Option<ChannelAccount>,
    pub state: ChannelState,
    pub menu_failure: Option<String>,
    pub recent_failures: Vec<DeliveryFailure>,
}
```

A connection's state, and the deliveries that failed for good.

- `name` — The connection's name in the `channel` table.
- `account` — The account, once the service said which it is.
- `state` — Where the connection is in its life.
- `menu_failure` — Why publishing the protocol command menu failed; the connection continues running.
- `recent_failures` — The latest deliveries that failed for good.

Implements:

```rust
impl Serialize for ChannelStatus
```

## struct `channel::ChannelSupervisor`

`src/channel/supervisor.rs`

```rust
pub struct ChannelSupervisor {
    /* private fields */
}
```

Maintains the configured connections, and waits until one has stopped before it replaces it.

### `channel::ChannelSupervisor::start`

```rust
pub fn start(deps: ChannelDeps, secrets: &dyn Secrets) -> Self
```

Follow the registry's active view and this node's open secrets, opening accounts through
their fixed mapper code.

From then on the other nodes may ask this one to let go of an account.

### `channel::ChannelSupervisor::status`

```rust
pub async fn status(&self) -> Result<Vec<ChannelStatus>, KernelError>
```

Status for every configured connection, including account and menu failures.

### `channel::ChannelSupervisor::shutdown`

```rust
pub async fn shutdown(&self) -> Result<(), ChannelError>
```

Signal stop and wait until every connection and its helpers have stopped.

Implements:

```rust
impl Drop for ChannelSupervisor
```

## struct `channel::ConnectionSettings`

`src/channel/settings.rs`

```rust
pub struct ConnectionSettings {
    pub plugin: enco_core::PluginName,
    pub base_url: enco_core::BaseUrl,
    pub owner: String,
    pub nodes: enco_core::Nodes,
    pub secrets: std::collections::BTreeMap<String, enco_core::SecretName>,
    pub context: usize,
    pub group_profile: Option<enco_core::ProfileName>,
    pub private_realms: std::collections::BTreeSet<String>,
    pub show_children: bool,
    pub name: String,
}
```

One configured account and its host routing policy.

- `plugin` — Registered mapper plugin.
- `base_url` — Service origin, with an optional base path.
- `owner` — Protocol ID of the owner.
- `nodes` — The nodes this account may be on, in the owner's order of preference.

  The first that is there and can serve it does, and another goes on for it while it is away.
- `secrets` — The mapper's declared credential names mapped to the secrets that fill them; these are
  the secrets the account reads.
- `context` — Maximum number of earlier group messages quoted with the next input.
- `group_profile` — Profile for the Sessions this connection creates for groups; absent, it serves private
  conversations only.
- `private_realms` — IDs of the realms private to the owner, such as Discord server IDs; each conversation in
  them is private and gets its own root Session.

  IDs are nonblank and matched exactly; an empty set leaves privacy to the protocol.
- `show_children` — Whether to open a conversation for a child Session that works for its parent while the
  parent shows here; defaults to true.

  Disabling this leaves conversations already opened in use until their child is archived.
- `name` — The connection's name in the `channel` table; a Session it creates without a name of the
  conversation's own is named after it and the conversation.

Implements:

```rust
impl Clone for ConnectionSettings
impl<'de> Deserialize<'de> for ConnectionSettings
impl Eq for ConnectionSettings
impl PartialEq for ConnectionSettings
impl Serialize for ConnectionSettings
```

## struct `channel::DeliveryFailure`

`src/channel.rs`

```rust
pub struct DeliveryFailure {
    pub settlement: DeliverySettlement,
    pub session: SessionRef,
}
```

A delivery that failed for good, and whose reply it was.

- `settlement` — What was delivered, and what came of it.
- `session` — The Session that said it.

Implements:

```rust
impl Serialize for DeliveryFailure
```

## struct `channel::HeldAccount`

`src/store/accounts.rs`

```rust
pub struct HeldAccount {
    /* private fields */
}
```

A channel account that this node took, and holds until it lets go of it or another node takes
it over.

The node serves an account only in a hold it began since it started, so whatever it had on its
way before does nothing.

### `channel::HeldAccount::account`

```rust
pub fn account(&self) -> &ChannelAccount
```

The account that this node took.

### `channel::HeldAccount::epoch`

```rust
pub fn epoch(&self) -> Epoch
```

Which hold of the account this is.

Implements:

```rust
impl Clone for HeldAccount
```

## const `channel::TABLE_OWNER`

`src/channel/settings.rs`

```rust
pub const TABLE_OWNER: enco_kernel::TableOwner = _;
```

Named connection tables, interpreted by the host and admitted by the registry.

# module `enco_host::development`

`src/development.rs`

Turns the plugin sources, `config.toml`, standing instructions and the node's own intent in a
home into registrations, and registered versions back into files.

The owner and the Agent edit those files; what is registered and what runs live in Enco's store,
and only the registry changes them.

- module `development::tree` — A directory in the home as an exact value: file bytes by canonical relative path.
- struct `development::AgentReason` — A suggested call's reason, which the Agent writes.
- struct `development::Applied` — The result of an apply: what each scope registered, and what each build did.
- struct `development::ApplyArguments` — The arguments of `self_apply`.
- enum `development::ApplyFailure` — Why registering the home failed.
- enum `development::BuildFailure` — Why one plugin's source did not build.
- struct `development::BuildResult` — What happened to one plugin source during an apply.
- enum `development::CommonError` — Why any development operation may fail, whatever it was asked for.
- struct `development::Comparison` — How the files of two sides differ, and what a rewind of them can address.
- struct `development::ConfigurationUnit` — The three layers of `config.toml`.
- enum `development::ContentFailure` — Why content cannot be read; other failures stop the comparison.
- struct `development::ContentUnavailable` — One side's content that cannot be read, and why.
- struct `development::Development` — Entry point for the plugin development tools in one home.
- enum `development::DevelopmentCall` — One parsed call of a development tool.
- struct `development::DevelopmentStatus` — The three layers of every plugin and of `config.toml`, observed once.
- enum `development::DevelopmentTool` — A development tool that operates on the home; `self_status` is served separately.
- struct `development::EntryError` — A file or directory in the home that cannot be used as it is.
- enum `development::EntryProblem` — What is wrong with a file or directory in the home.
- struct `development::FactorySources` — The source of each factory plugin, as the host ships it.
- enum `development::Failed` — A failed development operation: what it had done by then, and why it failed.
- struct `development::FileDiff` — One file that differs.
- enum `development::FileDifference` — How a file differs between the two sides.
- enum `development::FollowFailure` — Why home following could not write the latest registration's content to one unit.
- enum `development::History` — The answer to a history request, by what was asked for.
- enum `development::HistoryFailure` — Why reading the history failed.
- enum `development::HistoryPoint` — One side of a comparison: what a registration accepted, what is registered now, or what the home holds now.
- enum `development::HistoryQuery` — What a history request asks for: a page of registrations, or a comparison of two sides.
- struct `development::HomePlugin` — How a plugin in the home compares with what is registered.
- enum `development::HomeState` — The state of one unit in the home against what is registered.
- enum `development::HostFault` — A fault of Enco itself: of its store, of what the store holds, or of its own machinery.
- struct `development::InstructionsUnit` — The three layers of one file of standing instructions.
- struct `development::Manual` — Writes the manual of one home.
- enum `development::Meaning` — How a modified unit's meaning compares with what is registered.
- struct `development::NodeUnitStatus` — The two layers of one unit of the node's own intent: what is registered is what the node runs with.
- struct `development::PluginUnit` — The three layers of one plugin; `running` and `registered` are absent when the plugin is not in them.
- struct `development::RegisteredPluginUnit` — What the latest registration holds for one plugin.
- struct `development::RenameArguments` — The arguments of `plugin_rename`.
- enum `development::RenameFailure` — Why renaming a plugin failed.
- struct `development::RewindArguments` — The arguments of `self_rewind`.
- struct `development::RewindConflict` — What keeps a rewind from writing one path.
- enum `development::RewindFailure` — Why writing an earlier registration back failed.
- struct `development::Rewound` — What a rewind wrote back into the home.
- struct `development::ScaffoldArguments` — The arguments of `plugin_scaffold`.
- enum `development::ScaffoldFailure` — Why creating a plugin directory failed.
- struct `development::Sdk` — The plugin SDK sources embedded in the host binary, written to `sdk/` in each home.
- enum `development::SettingsComparison` — How a plugin's table in `config.toml` compares with the registered settings.
- enum `development::SpaceResult` — What an apply did for the Space's intent.
- enum `development::ToolchainProblem` — Why the SDK's toolchain cannot build plugins in the environment the build gets.
- struct `development::UnitConflict` — One unit in the home that holds unregistered changes while another registration changed it since the home last followed it.
- struct `development::UnitDiff` — How one unit differs between the two sides.
- enum `development::UnitDifference` — What a comparison finds in a unit whose two sides are not equal.
- type `development::FactoryFiles` — One factory plugin's shipped files, as paths relative to its directory and their bytes.
- const `development::APPLY` — Name of the tool that registers every change in the home.
- const `development::HISTORY` — Name of the tool that lists registrations and compares versions of the home's files.
- const `development::HISTORY_PAGE_SIZE` — How many registrations one page of the history lists.
- const `development::MANUAL_DIRECTORY` — The directory under the home that holds the manual.
- const `development::RENAME` — Name of the tool that renames a plugin wherever it is named.
- const `development::REWIND` — Name of the tool that writes an earlier registration's files back into the home.
- const `development::SCAFFOLD` — Name of the tool that creates a plugin directory in the home.
- const `development::STATUS` — Name of the tool that shows Enco's state and what needs attention.

## struct `development::AgentReason`

`src/development/arguments.rs`

```rust
pub struct AgentReason;
```

A suggested call's reason, which the Agent writes.

It serializes as the placeholder that reason parsing rejects, so a suggestion copied unchanged
cannot register.

Implements:

```rust
impl Clone for AgentReason
impl Copy for AgentReason
impl Debug for AgentReason
impl Eq for AgentReason
impl PartialEq for AgentReason
impl Serialize for super::AgentReason
```

## struct `development::Applied`

`src/development/registration.rs`

```rust
pub struct Applied {
    pub node: Option<enco_kernel::NodeRegistered>,
    pub space: SpaceResult,
    pub builds: Vec<super::BuildResult>,
    pub text_only: Vec<enco_core::IntentPath>,
}
```

The result of an apply: what each scope registered, and what each build did.

The node's own intent is registered first and by itself, so the two registrations do not
stand or fall together.

- `node` — The registration of the node's own intent; absent when its units are as registered.
- `space` — What it did for the Space's intent; its case is a key of its own in JSON.
- `builds` — One result for each plugin source that differs from what is registered or is built again
  for this host's SDK; unchanged sources are skipped.
- `text_only` — Plugin directories or configuration files whose bytes changed but whose meaning did not,
  as when only a comment was edited; they stay unregistered.

  Standing instructions are never among them: their bytes are their meaning.

### `development::Applied::document`

`src/status/render/actions.rs`

```rust
pub fn document(&self, node: Option<&NodeName>) -> String
```

The apply as the Markdown document a tool result shows: each scope's registration under
its own heading, the node's own first.

`node` names this node when whoever reads it is on another.

Implements:

```rust
impl Serialize for Applied
```

## struct `development::ApplyArguments`

`src/development/arguments.rs`

```rust
pub struct ApplyArguments<R = enco_core::Reason> {
    pub reason: R,
}
```

The arguments of `self_apply`.

- `reason` — Why this change is registered, in one sentence; history shows it. A call that registers
  nothing does not keep it.

Implements:

```rust
impl<R: Clone> Clone for ApplyArguments<R>
impl<R: Debug> Debug for ApplyArguments<R>
impl<'de, R> Deserialize<'de> for ApplyArguments<R> where R: Deserialize<'de>
impl<R: Eq> Eq for ApplyArguments<R>
impl<R> JsonSchema for ApplyArguments<R> where R: schemars::JsonSchema
impl<R: PartialEq> PartialEq for ApplyArguments<R>
impl<R> Serialize for ApplyArguments<R> where R: Serialize
```

## enum `development::ApplyFailure`

`src/development/registration.rs`

```rust
pub enum ApplyFailure {
    Unusable(Vec<super::EntryError>),
    BuildsFailed(std::collections::BTreeMap<enco_core::PluginName, super::BuildFailure>),
    AmbiguousRename {
        missing: Vec<enco_core::PluginName>,
        added: Vec<enco_core::PluginName>,
        latest: enco_core::RegistrationId,
    },
    Conflicted {
        conflicts: Vec<UnitConflict>,
        latest: enco_core::RegistrationId,
    },
    Common(super::CommonError),
}
```

Why registering the home failed.

- `Unusable` — Entries of the home cannot be used as they are; nothing was compared or built.
- `BuildsFailed` — Plugins did not build; every one that did not is here.
- `AmbiguousRename` — Registered sources disappeared while new directories appeared; a rename is ambiguous.
  - `missing` — Registered plugins whose directories are gone.
  - `added` — Directories under `plugins/` that no registration has.
  - `latest` — The latest registration, from which the missing directories can be restored.
- `Conflicted` — Some units in the home hold unregistered changes while a later registration changed them
  since the home last followed them.
  - `conflicts` — Every conflicting unit with the registration that changed it.
  - `latest` — The latest registration accepted, to which the conflicting units can be discarded.
- `Common` — What any operation may meet.

Implements:

```rust
impl Debug for ApplyFailure
impl<E: Into<super::CommonError>> From<E> for ApplyFailure
```

## enum `development::BuildFailure`

`src/development/build.rs`

```rust
pub enum BuildFailure {
    Unusable(super::EntryError),
    Cargo {
        stage: &'static str,
        diagnostics: Vec<String>,
        log: std::path::PathBuf,
    },
    NoArtifact(std::path::PathBuf),
    EmptySettings(enco_kernel::LoadError),
    TooLarge {
        bytes: usize,
    },
    SourceChanged,
    Toolchain {
        channel: String,
        problem: super::ToolchainProblem,
    },
}
```

Why one plugin's source did not build.

- `Unusable` — An entry of the plugin's directory cannot be used as it is, such as its README.
- `Cargo` — A Cargo command failed.
  - `stage` — The command: `clippy`, `build` or `doc`.
  - `diagnostics` — Diagnostic excerpts, or the error output when Cargo reported none.
  - `log` — Where Cargo's complete output is stored.
- `NoArtifact` — Cargo succeeded but produced no Wasm component for the plugin; the path is the stored log.
- `EmptySettings` — The component does not load with an empty configuration, which every plugin must accept.
- `TooLarge` — The component is larger than one piece of registered content may be.
  - `bytes` — The component's size in bytes.
- `SourceChanged` — Files in the source directory changed while the build was reading them.
- `Toolchain` — The pinned Rust toolchain cannot build plugins in the environment the build gets.

  This is checked before Cargo runs. What that environment leads to is registered under
  `[env]`; installing a toolchain downloads it, so the owner does that.
  - `channel` — The toolchain the SDK pins, as rustup names it.
  - `problem` — What is missing or wrong.

Implements:

```rust
impl Debug for BuildFailure
impl From<EntryError> for BuildFailure
```

## struct `development::BuildResult`

`src/development/build.rs`

```rust
pub struct BuildResult {
    pub name: enco_core::PluginName,
    pub reused: bool,
    pub code_changed: bool,
    pub diagnostics: Vec<String>,
    pub log: Option<std::path::PathBuf>,
}
```

What happened to one plugin source during an apply.

- `name` — Plugin whose source was built or reused.
- `reused` — Whether a stored build of the same source and SDK was used, so Cargo did not run.
- `code_changed` — Whether the component differs from the registered one, or none is registered; only then is
  the new code registered.
- `diagnostics` — At most `BUILD_DIAGNOSTICS` distinct compiler messages, errors first; empty when the build
  was reused.
- `log` — Path to Cargo's complete output, retained until the build directory is cleaned; absent on reuse.

Implements:

```rust
impl Serialize for BuildResult
```

## enum `development::CommonError`

`src/development/error.rs`

```rust
pub enum CommonError {
    Entry(EntryError),
    Registry(enco_kernel::RegistryError),
    Host(HostFault),
    Cancelled,
    Interrupted,
}
```

Why any development operation may fail, whatever it was asked for.

- `Entry` — A file or directory in the home cannot be used as it is.
- `Registry` — The registry rejected the change or could not complete it.
- `Host` — Enco itself is at fault, which no change of the home repairs.
- `Cancelled` — The caller cancelled the operation before it finished.
- `Interrupted` — The operation was cut off, and no record says how it came out.

Implements:

```rust
impl Debug for CommonError
impl Display for CommonError
impl Error for CommonError
impl From<EntryError> for CommonError
impl From<HostFault> for CommonError
impl From<RegistryError> for CommonError
impl From<StoreError> for CommonError
```

## struct `development::Comparison`

`src/development/history.rs`

```rust
pub struct Comparison {
    pub from: Option<HistoryPoint>,
    pub to: HistoryPoint,
    pub units: Vec<UnitDiff>,
    pub plugins_unreadable: Option<super::EntryError>,
    pub profiles_unreadable: Option<super::EntryError>,
    /* private fields */
}
```

How the files of two sides differ, and what a rewind of them can address.

- `from` — The side the comparison starts from; absent only before the first registration.
- `to` — The side the comparison ends at.
- `units` — One entry for each unit that differs, in the order of their paths.

  A unit is `config.toml`, a plugin directory, a file of standing instructions, or a unit
  of the node's own intent.
- `plugins_unreadable` — Why `plugins` in the home cannot be listed; plugin directories were then not compared.
- `profiles_unreadable` — Why `profiles` in the home cannot be listed; profile instructions were then not compared.

### `development::Comparison::shows_unregistered_changes`

```rust
pub fn shows_unregistered_changes(&self) -> bool
```

Whether it shows the home's unregistered changes: what is registered against the home.

### `development::Comparison::next`

`src/status/next/development.rs`

```rust
pub fn next(&self) -> Option<Steps>
```

What to do about the differences, if anything.

The home's unregistered changes call for a step only where an apply would register one
of them: changes of text alone need nothing, and an entry that cannot be used is
repaired as the status says. Actions include only paths addressable by the rewind tool.

Implements:

```rust
impl Serialize for crate::development::Comparison
```

## struct `development::ConfigurationUnit`

`src/development/status.rs`

```rust
pub struct ConfigurationUnit {
    pub registry: enco_kernel::ConfigStatus,
    pub home: super::HomeState,
}
```

The three layers of `config.toml`.

- `registry` — What the registry holds of it; in JSON its fields sit beside `home`.

  They are the configuration that runs, which differs from the registered one after a
  rollback, the registered one, and what of the running one this host cannot interpret
  or serve.
- `home` — The state of `config.toml` in the home against the registered configuration.

Implements:

```rust
impl Serialize for ConfigurationUnit
```

## enum `development::ContentFailure`

`src/development/history/content.rs`

```rust
pub enum ContentFailure {
    Missing {
        hash: ContentHash,
        unreached: Vec<NodeName>,
    },
    Corrupt {
        reason: String,
    },
    Unreadable(crate::development::EntryError),
}
```

Why content cannot be read; other failures stop the comparison.

- `Missing` — No node gave the content: this node does not hold it, and no node that answered gave
  it. Stored blobs are removable history.
  - `hash` — The address of the missing content.
  - `unreached` — The nodes that could not be asked or did not answer, which may hold it.

    Empty when every other node answered without giving it, when there is no other
    node, and for content that only this node ever held.
- `Corrupt` — The stored content cannot be read back.
  - `reason` — What is malformed.
- `Unreadable` — The files in the home cannot be read.

Implements:

```rust
impl Clone for ContentFailure
impl Debug for ContentFailure
impl Eq for ContentFailure
impl PartialEq for ContentFailure
impl Serialize for ContentFailure
```

## struct `development::ContentUnavailable`

`src/development/history/content.rs`

```rust
pub struct ContentUnavailable {
    pub point: super::HistoryPoint,
    pub cause: ContentFailure,
}
```

One side's content that cannot be read, and why.

- `point` — The side whose content cannot be read.
- `cause` — Why it cannot be read.

Implements:

```rust
impl Clone for ContentUnavailable
impl Debug for ContentUnavailable
impl Eq for ContentUnavailable
impl PartialEq for ContentUnavailable
impl Serialize for ContentUnavailable
```

## struct `development::Development`

`src/development.rs`

```rust
pub struct Development {
    /* private fields */
}
```

Entry point for the plugin development tools in one home.

Operations that write files or register run one at a time; status and history do not wait for
them.

### `development::Development::follow`

`src/development/follow.rs`

```rust
pub fn follow(self: Arc<Self>, registry: Arc<Registry>) -> Following
```

Have the home follow each registration the store applies, until shutdown.

### `development::Development::history`

`src/development/history.rs`

```rust
pub async fn history(&self, registry: &Registry, query: HistoryQuery, cancel: &CancellationToken) -> Result<History, Box<Failed>>
```

Compare file values by plugin identity; names only locate their current paths.

Nothing in the home changes. Cancelled, it ends at once, also while it waits for the
files of a registration that another node holds.

### `development::Development::open`

`src/development/registration.rs`

```rust
pub async fn open(&self, deps: RegistryDeps) -> Result<Arc<Registry>, Box<Failed>>
```

Start on what is registered, or register the home first when nothing is, then bring the
names this host reserves and the home into step.

### `development::Development::apply`

`src/development/registration.rs`

```rust
pub async fn apply(&self, registry: &Registry, initiator: Initiator, cancel: &CancellationToken) -> Result<Applied, Box<Failed>>
```

Register what the home holds beyond what is registered: the node's own intent first, then
the Space's.

Nothing is registered while an entry of the home cannot be used as it is. A registration
of the node's own intent stands by itself: what is then built and checked for the
Space's already runs with it, and it stays when the Space's fails, which the failure
says.

### `development::Development::interrupted_apply`

`src/development/registration.rs`

```rust
pub async fn interrupted_apply(&self, registry: &Registry, call: CallId) -> Result<Vec<RegistrationRef>, Box<Failed>>
```

What the apply that `call` asked for had registered when it was cut off, the node's own
registration first.

It fails as interrupted when it is not known whether the Space's intent was registered.

### `development::Development::rename`

`src/development/rename.rs`

```rust
pub async fn rename(&self, registry: &Registry, name: &PluginName, to: &PluginName, initiator: Initiator, cancel: &CancellationToken) -> Result<Registered, Box<Failed>>
```

Register the new name `to` for the plugin `name`, there and wherever `config.toml` names
it.

Unregistered changes of the home stay unregistered: the directory takes them along, and
those of `config.toml` get the new name as well. The home changes only once the rename is
registered, so one that is not leaves it as it was.

### `development::Development::interrupted_rename`

`src/development/rename.rs`

```rust
pub async fn interrupted_rename(&self, registry: &Registry, call: CallId, name: &PluginName, to: &PluginName) -> Result<RegistrationId, Box<Failed>>
```

What the rename from `name` to `to` that `call` asked for had registered when it was cut
off.

It fails as interrupted when it is not known whether the new name was registered.

### `development::Development::rewind`

`src/development/rewind.rs`

```rust
pub async fn rewind(&self, registry: &Registry, arguments: RewindArguments, cancel: &CancellationToken) -> Result<Rewound, Box<Failed>>
```

Write the files of `arguments.registration` back to the selected paths; nothing is
registered.

Cancelled while it prepares, it ends at once and has written nothing; cancelled while
it writes, it ends before the next unit and says which files it wrote.

### `development::Development::scaffold`

`src/development/scaffold.rs`

```rust
pub async fn scaffold(&self, registry: &Registry, name: &PluginName) -> Result<Vec<PathBuf>, Box<Failed>>
```

Write a plugin directory without registering an identity or changing running code.

A factory plugin that follows the host starts from its shipped source: from the next
registration it is ordinary source and no longer follows. Any other free name starts from
the tool template.

### `development::Development::status`

`src/development/status.rs`

```rust
pub async fn status(&self, registry: &Registry) -> Result<(DevelopmentStatus, Arc<View>), Box<Failed>>
```

Inspect source and registry facts without building or changing either of them.

Returns them with the view the registry's facts were sampled with, which the rest of a
status page is read from.

### `development::Development::new`

```rust
pub fn new(home: Home, sdk: Sdk, factory: FactorySources, manual: Manual, store: Arc<FullNodeStore>, runtime: Arc<dyn Runtime>, secrets: Arc<dyn Secrets>) -> Arc<Self>
```

Bind development to `home`; nothing is read or written until an operation runs.

### `development::Development::tried`

```rust
pub fn tried(&self) -> watch::Receiver<Option<RegistrationId>>
```

The latest registration a pass of home following ended for; none before the first.

Each unit of the home then holds that registration's content, holds a draft, or says in
the status why it was not written.

### `development::Development::manual`

```rust
pub fn manual(&self) -> &Arc<Manual>
```

The manual of this home, which every registration made here rewrites before it returns.

### `development::Development::initialize`

```rust
pub async fn initialize(home: &Path) -> Result<(), EntryError>
```

Create `plugins/` in a new home; an existing directory is left as it is.

## enum `development::DevelopmentCall`

`src/development/call.rs`

```rust
pub enum DevelopmentCall<R = enco_core::Reason> {
    Apply(super::ApplyArguments<R>),
    History(super::HistoryQuery),
    Rewind(super::RewindArguments),
    Rename(super::RenameArguments<R>),
    Scaffold(super::ScaffoldArguments),
}
```

One parsed call of a development tool.

Suggestions use `AgentReason` where the Agent writes.

- `Apply` — A call of `self_apply`.
- `History` — A call of `self_history`.
- `Rewind` — A call of `self_rewind`.
- `Rename` — A call of `plugin_rename`.
- `Scaffold` — A call of `plugin_scaffold`.

### `development::DevelopmentCall::tool`

```rust
pub fn tool(&self) -> DevelopmentTool
```

The tool this call is for.

Implements:

```rust
impl<R: Clone> Clone for DevelopmentCall<R>
impl<R: Debug> Debug for DevelopmentCall<R>
impl<R: Eq> Eq for DevelopmentCall<R>
impl<R: PartialEq> PartialEq for DevelopmentCall<R>
impl<R> Serialize for DevelopmentCall<R> where R: Serialize
```

## struct `development::DevelopmentStatus`

`src/development/status.rs`

```rust
pub struct DevelopmentStatus {
    pub registration: enco_core::RegistrationId,
    pub followed: enco_core::RegistrationId,
    pub node_registration: Option<enco_core::NodeRegistrationRef>,
    pub behind: Option<enco_kernel::Behind>,
    pub declined_alignment: Option<enco_kernel::DeclinedAlignment>,
    pub plugins: std::collections::BTreeMap<enco_core::PluginName, PluginUnit>,
    pub configuration: ConfigurationUnit,
    pub instructions: std::collections::BTreeMap<enco_core::InstructionsFile, super::InstructionsUnit>,
    pub node: std::collections::BTreeMap<enco_core::NodeUnit, super::NodeUnitStatus>,
    pub recent_registrations: Vec<enco_kernel::RegistrationDetails>,
    pub earlier_registrations: bool,
    pub plugins_unreadable: Option<super::EntryError>,
    pub profiles_unreadable: Option<super::EntryError>,
}
```

The three layers of every plugin and of `config.toml`, observed once.

- `registration` — The latest registration accepted, which the registered layer reflects.
- `followed` — The registration this node has followed through, by which it runs; an earlier one than
  `registration` while the node is behind.
- `node_registration` — The latest registration of this node's own intent; none while it has registered none.
- `behind` — Why this node stays on the registration it has followed through while a later one is
  accepted; none once it has followed through the latest.

  `Registry::catch_up` says when the node tries again. In JSON it is the reason's
  message.
- `declined_alignment` — The plugins this node declined to move from another host's factory code to this host's,
  and why; none when nothing was declined.
- `plugins` — Every plugin that runs, is registered, or has a directory.
- `configuration` — The three layers of `config.toml`.
- `instructions` — Every file of standing instructions that is registered or in the home.
- `node` — Every unit of this node's own intent that is registered or in the home.
- `recent_registrations` — The latest registrations, newest first.
- `earlier_registrations` — Whether the history holds registrations older than those.
- `plugins_unreadable` — Why the `plugins` directory cannot be listed; the home facts of plugins are then absent.
- `profiles_unreadable` — Why the `profiles` directory cannot be listed; the home facts of profile instructions
  are then absent.

Implements:

```rust
impl Serialize for DevelopmentStatus
```

## enum `development::DevelopmentTool`

`src/development/call.rs`

```rust
pub enum DevelopmentTool {
    Apply,
    History,
    Rewind,
    Rename,
    Scaffold,
}
```

A development tool that operates on the home; `self_status` is served separately.

- `Apply` — `self_apply`.
- `History` — `self_history`.
- `Rewind` — `self_rewind`.
- `Rename` — `plugin_rename`.
- `Scaffold` — `plugin_scaffold`.

### `development::DevelopmentTool::ALL`

```rust
const ALL: [Self; 5] = _;
```

Every development tool.

### `development::DevelopmentTool::name`

```rust
pub const fn name(self) -> &'static str
```

The name the model calls the tool by.

### `development::DevelopmentTool::named`

```rust
pub fn named(name: &str) -> Option<Self>
```

The tool called `name`, if there is one.

### `development::DevelopmentTool::parse`

```rust
pub fn parse(self, arguments: Map<String, Value>) -> Result<DevelopmentCall, Failure>
```

Parse the arguments of a call to this tool.

Execution uses this parser and no other.

### `development::DevelopmentTool::spec`

```rust
pub fn spec(self) -> Result<ToolSpec, SchemaError>
```

The tool's declaration: its name, description, argument schema and effect.

Implements:

```rust
impl Clone for DevelopmentTool
impl Copy for DevelopmentTool
impl Debug for DevelopmentTool
impl Eq for DevelopmentTool
impl PartialEq for DevelopmentTool
```

## struct `development::EntryError`

`src/development/error.rs`

```rust
pub struct EntryError {
    pub path: std::path::PathBuf,
    pub problem: EntryProblem,
}
```

A file or directory in the home that cannot be used as it is.

- `path` — The file or directory.
- `problem` — What is wrong with it.

Implements:

```rust
impl Clone for EntryError
impl Debug for EntryError
impl Display for EntryError
impl Eq for EntryError
impl Error for EntryError
impl From<EntryError> for BuildFailure
impl From<EntryError> for CommonError
impl PartialEq for EntryError
impl Serialize for EntryError
```

## enum `development::EntryProblem`

`src/development/error.rs`

```rust
pub enum EntryProblem {
    Io(String),
    Missing,
    NotDirectory,
    NotRegular,
    NotUtf8,
    UnsupportedName,
    NotText,
    IgnoreRule(String),
    NotPluginName,
    NotProfileName,
    TooLong {
        bytes: usize,
    },
    TooLarge {
        bytes: usize,
    },
    Toml(String),
    ReadmeMarkers,
}
```

What is wrong with a file or directory in the home.

- `Io` — The operating system refused to read or write it; the text is its message.
- `Missing` — `config.toml` is not in the home, which always holds it: no registration removes it.
- `NotDirectory` — A plugin's source is a file or a symbolic link where a directory must be.
- `NotRegular` — A source directory holds something other than files and directories, such as a symbolic
  link.
- `NotUtf8` — Its name is not valid UTF-8.
- `UnsupportedName` — Its name cannot be part of a source path.

  Source paths use `/` as their only separator, so names cannot contain `\\`.
- `NotText` — Its content is not UTF-8 text.
- `IgnoreRule` — A `.gitignore` rule cannot be parsed; the text is the parser's message.
- `NotPluginName` — A directory under `plugins/` whose name is not a valid plugin name.
- `NotProfileName` — A `.md` file under `profiles/` whose name before `.md` is not a valid profile name.
- `TooLong` — A file that is registered as text, longer than a registration carries: a file of standing
  instructions, or `node/README.md`.
  - `bytes` — The file's length in bytes.
- `TooLarge` — A source file, or a unit that is one file, larger than one piece of registered content
  may be.
  - `bytes` — The file's size in bytes.
- `Toml` — `config.toml` cannot be parsed; the text is the parser's message.
- `ReadmeMarkers` — A plugin's README has only one marker of its generated section, or both in the wrong order.

Implements:

```rust
impl Clone for EntryProblem
impl Debug for EntryProblem
impl Display for EntryProblem
impl Eq for EntryProblem
impl Error for EntryProblem
impl PartialEq for EntryProblem
impl Serialize for EntryProblem
```

## struct `development::FactorySources`

`src/development/scaffold.rs`

```rust
pub struct FactorySources(/* private field */);
```

The source of each factory plugin, as the host ships it.

### `development::FactorySources::new`

```rust
pub fn new(sources: &[(&str, &FactoryFiles)]) -> Result<Self, HostFault>
```

Read the embedded sources, keyed by the factory plugin's name.

Implements:

```rust
impl Default for FactorySources
```

## enum `development::Failed`

`src/development/error.rs`

```rust
pub enum Failed {
    Apply {
        node: Option<enco_kernel::NodeRegistered>,
        cause: super::ApplyFailure,
    },
    FirstStart(super::ApplyFailure),
    Start(CommonError),
    Rename {
        name: enco_core::PluginName,
        to: enco_core::PluginName,
        cause: super::RenameFailure,
    },
    Rewind {
        arguments: super::RewindArguments,
        written: Vec<std::path::PathBuf>,
        cause: super::RewindFailure,
    },
    Scaffold {
        written: Vec<std::path::PathBuf>,
        cause: super::ScaffoldFailure,
    },
    History(super::HistoryFailure),
    Status(CommonError),
}
```

A failed development operation: what it had done by then, and why it failed.

Its message, which `status` writes, says both, and what to do next.

- `Apply` — Registering the home as it is now, after building the plugins whose source changed.
  - `node` — The registration of the node's own intent it had made, which stands.
  - `cause` — Why it failed.
- `FirstStart` — Registering the home as the Space's first registration, as the node that founds the Space
  starts.
- `Start` — Starting on what is registered, whatever the home holds.
- `Rename` — Registering another name for a plugin, wherever it is named.
  - `name` — The plugin's current name.
  - `to` — The name it was to take.
  - `cause` — Why it failed.
- `Rewind` — Writing parts of the home back to what an earlier registration registered.
  - `arguments` — What was asked for.
  - `written` — The files and directories it had written or removed.
  - `cause` — Why it failed.
- `Scaffold` — Creating a plugin directory from the template or a factory plugin's source.
  - `written` — The files and directories it had written.
  - `cause` — Why it failed.
- `History` — Reading the registration history or comparing two points in it.
- `Status` — Reading how the home, the registrations and what runs compare.

### `development::Failed::common`

```rust
pub fn common(&self) -> Option<&CommonError>
```

What any operation may meet, when that is why this one failed.

### `development::Failed::code`

```rust
pub fn code(&self) -> &'static str
```

The stable classification of why the operation failed.

### `development::Failed::decision_unknown`

```rust
pub fn decision_unknown(&self) -> bool
```

Whether the operation offered the control plane a registration, or may have, whose decision
is not known here: it may have been accepted, or may yet be.

### `development::Failed::next`

`src/status/next/development.rs`

```rust
pub fn next(&self) -> Steps
```

What to do about the failure: repair what it left behind, then repeat the operation.

### `development::Failed::document`

`src/status/render/errors.rs`

```rust
pub fn document(&self, node: Option<&NodeName>) -> String
```

The failure as the document a tool result shows.

`node` names this node when whoever reads it is on another.

Implements:

```rust
impl Debug for Failed
impl Display for crate::development::Failed
impl Error for crate::development::Failed
impl From<Box<Failed>> for StatusError
```

## struct `development::FileDiff`

`src/development/history.rs`

```rust
pub struct FileDiff {
    pub path: String,
    pub difference: FileDifference,
}
```

One file that differs.

- `path` — The file's path in the home, such as `config.toml` or `plugins/web/src/lib.rs`.
- `difference` — How it differs.

Implements:

```rust
impl Serialize for FileDiff
```

## enum `development::FileDifference`

`src/development/history.rs`

```rust
pub enum FileDifference {
    Text {
        diff: String,
    },
    AddedEmpty,
    RemovedEmpty,
    Binary,
}
```

How a file differs between the two sides.

- `Text` — The file is text on both sides.
  - `diff` — The change as a unified diff.
- `AddedEmpty` — An empty file was added.
- `RemovedEmpty` — An empty file was removed.
- `Binary` — One side is not text, so the change is not shown line by line.

Implements:

```rust
impl Serialize for FileDifference
```

## enum `development::FollowFailure`

`src/development/follow.rs`

```rust
pub enum FollowFailure {
    Content {
        cause: super::ContentFailure,
    },
    Entry {
        error: super::EntryError,
    },
    Conflicts {
        conflicts: Vec<super::tree::WriteConflict>,
    },
}
```

Why home following could not write the latest registration's content to one unit.

- `Content` — The registered content could not be read.
  - `cause` — Why it could not.
- `Entry` — The unit's entry in the home could not be written.
  - `error` — The entry, and what is wrong with it.
- `Conflicts` — Entries of the directory that the write does not own stand in its way.
  - `conflicts` — What stands in the way.

Implements:

```rust
impl Clone for FollowFailure
impl Debug for FollowFailure
impl Eq for FollowFailure
impl PartialEq for FollowFailure
impl Serialize for FollowFailure
```

## enum `development::History`

`src/development/history.rs`

```rust
pub enum History {
    Page {
        registrations: Vec<enco_kernel::RegistrationDetails>,
        before: Option<RegistrationRef>,
        timezone: Tz,
    },
    Registration {
        registration: Box<enco_kernel::RegistrationDetails>,
        comparison: Comparison,
        timezone: Tz,
    },
    Comparison {
        comparison: Comparison,
    },
}
```

The answer to a history request, by what was asked for.

- `Page` — A page of the registrations of both scopes.
  - `registrations` — The registrations, newest first.
  - `before` — The cursor for older ones, when more exist.
  - `timezone` — The owner's time zone, in which registration times are shown.
- `Registration` — One registration, and how it differs from the one before it.
  - `registration` — The one asked for, with what it changed.
  - `comparison` — Its files compared with those of the registration before it.
  - `timezone` — The owner's time zone, in which registration times are shown.
- `Comparison` — How two sides differ.
  - `comparison` — The comparison of the two.

### `development::History::document`

`src/status/render/history.rs`

```rust
pub fn document(&self, node: Option<&NodeName>) -> String
```

The history as the Markdown document a tool result shows.

`node` names this node when whoever reads it is on another.

Implements:

```rust
impl Serialize for History
```

## enum `development::HistoryFailure`

`src/development/history.rs`

```rust
pub enum HistoryFailure {
    DifferentScopes {
        from: HistoryPoint,
        to: HistoryPoint,
    },
    Common(super::CommonError),
}
```

Why reading the history failed.

- `DifferentScopes` — The two sides to compare are registrations of different scopes, which hold no unit in
  common.
  - `from` — The side the comparison was to start from.
  - `to` — The side it was to end at.
- `Common` — What any operation may meet.

Implements:

```rust
impl Debug for HistoryFailure
impl<E: Into<super::CommonError>> From<E> for HistoryFailure
```

## enum `development::HistoryPoint`

`src/development/history/query.rs`

```rust
pub enum HistoryPoint {
    Registration(enco_core::RegistrationRef),
    Registered,
    Home,
}
```

One side of a comparison: what a registration accepted, what is registered now, or what
the home holds now.

- `Registration` — The intent a registration accepted, in that registration's scope.
- `Registered` — What is registered now: the latest registration of each scope.
- `Home` — The files in the home now.

Implements:

```rust
impl Clone for HistoryPoint
impl Debug for HistoryPoint
impl<'de> Deserialize<'de> for HistoryPoint
impl Display for HistoryPoint
impl Eq for HistoryPoint
impl FromStr for HistoryPoint
impl JsonSchema for HistoryPoint
impl PartialEq for HistoryPoint
impl Serialize for HistoryPoint
```

## enum `development::HistoryQuery`

`src/development/history/query.rs`

```rust
pub enum HistoryQuery {
    List {
        before: Option<enco_core::RegistrationRef>,
    },
    Compare {
        from: Option<HistoryPoint>,
        to: HistoryPoint,
    },
}
```

What a history request asks for: a page of registrations, or a comparison of two sides.

- `List` — A page of registrations, newest first.
  - `before` — Only registrations older than this one; the newest page when absent.
- `Compare` — The differences between the files of two sides.

  Without `from`, the home is compared with what is registered, and a registration with
  the one before it in its scope.
  - `from` — The side the comparison starts from.
  - `to` — The side the comparison ends at.

### `development::HistoryQuery::new`

```rust
pub fn new(from: Option<HistoryPoint>, to: Option<HistoryPoint>, before: Option<RegistrationRef>) -> Result<Self, &'static str>
```

The one rule for the tool's and the CLI's arguments: a cursor lists, and a side compares.

Implements:

```rust
impl Clone for HistoryQuery
impl Debug for HistoryQuery
impl<'de> Deserialize<'de> for HistoryQuery
impl Eq for HistoryQuery
impl JsonSchema for HistoryQuery
impl PartialEq for HistoryQuery
impl Serialize for HistoryQuery
```

## struct `development::HomePlugin`

`src/development/home.rs`

```rust
pub struct HomePlugin {
    pub code: Option<HomeState>,
    pub settings: SettingsComparison,
}
```

How a plugin in the home compares with what is registered.

- `code` — Its source directory against the registered source; absent when neither holds one, or
  while `plugins` cannot be listed.
- `settings` — Its table in `config.toml` against the registered settings.

Implements:

```rust
impl Clone for HomePlugin
impl Debug for HomePlugin
impl Eq for HomePlugin
impl PartialEq for HomePlugin
impl Serialize for HomePlugin
```

## enum `development::HomeState`

`src/development/home.rs`

```rust
pub enum HomeState {
    Registered,
    Behind {
        failed: Option<super::FollowFailure>,
    },
    Added,
    Modified {
        meaning: Meaning,
    },
    Removed,
    Conflicted {
        changed_by: enco_kernel::ChangedBy,
    },
    Unusable(super::EntryError),
}
```

The state of one unit in the home against what is registered.

Byte equality and meaning are distinct facts; judging the home never builds source and never
fetches content from other nodes.

- `Registered` — No draft: the home holds what is registered.
- `Behind` — No draft: the home holds what an earlier registration left, and has yet to follow the
  latest.
  - `failed` — Why home following could not write the latest registration's content here, when its
    last pass could not.
- `Added` — Draft: a new file or directory in the home, with nothing registered there.
- `Modified` — Draft: both the home and the registration hold content, and their bytes differ.
  - `meaning` — Whether what registration takes from the unit differs too.
- `Removed` — Draft: the registered file or source directory is absent from the home.
- `Conflicted` — Draft: the home holds an unregistered change of a unit that another registration
  changed since the home last followed it.
  - `changed_by` — Which accepted registration last changed the unit, and who offered it.
- `Unusable` — The entry in the home cannot be used as it is.

Implements:

```rust
impl Clone for HomeState
impl Debug for HomeState
impl Eq for HomeState
impl PartialEq for HomeState
impl Serialize for HomeState
```

## enum `development::HostFault`

`src/development/error.rs`

```rust
pub enum HostFault {
    Store(enco_kernel::StoreError),
    Corrupt(String),
    Other(String),
}
```

A fault of Enco itself: of its store, of what the store holds, or of its own machinery.

- `Store` — Enco's store could not read or write.
- `Corrupt` — Content in Enco's store cannot be read back, such as a malformed file manifest.
- `Other` — Something else, such as starting a process or reading the files Enco embeds.

Implements:

```rust
impl Debug for HostFault
impl Display for HostFault
impl Error for HostFault
impl From<HostFault> for CommonError
impl From<InvalidSourcePath> for HostFault
impl From<StoreError> for HostFault
```

## struct `development::InstructionsUnit`

`src/development/instructions.rs`

```rust
pub struct InstructionsUnit {
    pub running: Option<enco_core::RegistrationId>,
    pub registered: Option<enco_core::RegistrationId>,
    pub home: Option<super::HomeState>,
}
```

The three layers of one file of standing instructions.

The text in effect is the one the registration this node has followed through left. So it
is the registered one, unless the node stays behind the latest registration.

- `running` — The registration that last changed the text in effect on this node, which its Rounds
  read where they read the file; absent when none is in effect.
- `registered` — The registration that last changed the registered text; absent when none is registered.
- `home` — The state of the file in the home against the registered text.

  Absent when neither the home nor the latest registration holds the file, or for a
  profile's file while `profiles` cannot be listed.

Implements:

```rust
impl Serialize for InstructionsUnit
```

## struct `development::Manual`

`src/development/manual.rs`

```rust
pub struct Manual {
    /* private fields */
}
```

Writes the manual of one home.

### `development::Manual::new`

```rust
pub fn new(home: &Path, host: &[(&str, &[u8])], limits: Vec<(String, String)>, store: Arc<FullNodeStore>) -> Result<Self, HostFault>
```

Bind the manual of `home` to the documents the host ships, keyed by their path under
`manual/`, and to the limits plugins run within.

### `development::Manual::write`

```rust
pub async fn write(&self, registry: &Registry) -> Result<(), CommonError>
```

Rewrite the manual for what the registry runs now.

### `development::Manual::follow`

```rust
pub fn follow(self: Arc<Self>, registry: Arc<Registry>) -> Following
```

Rewrite the manual after every view the registry publishes, until shutdown.

## enum `development::Meaning`

`src/development/home.rs`

```rust
pub enum Meaning {
    Same,
    Different,
    Unknown,
}
```

How a modified unit's meaning compares with what is registered.

- `Same` — The parsed document or retained build matches what is registered, so applying registers
  nothing for the unit.
- `Different` — What registration takes from the unit differs from what is registered.
- `Unknown` — No retained build with this host's SDK tells yet whether the built code differs.

Implements:

```rust
impl Clone for Meaning
impl Copy for Meaning
impl Debug for Meaning
impl Eq for Meaning
impl PartialEq for Meaning
impl Serialize for Meaning
```

## struct `development::NodeUnitStatus`

`src/development/node.rs`

```rust
pub struct NodeUnitStatus {
    pub registered: Option<enco_core::NodeRegistrationRef>,
    pub home: super::HomeState,
}
```

The two layers of one unit of the node's own intent: what is registered is what the node
runs with.

- `registered` — The node's own registration that last changed the unit; absent when none is registered.
- `home` — The state of the file in the home against what is registered.

Implements:

```rust
impl Serialize for NodeUnitStatus
```

## struct `development::PluginUnit`

`src/development/status.rs`

```rust
pub struct PluginUnit {
    pub running: Option<enco_kernel::PluginStatus>,
    pub registered: Option<RegisteredPluginUnit>,
    pub home: super::HomePlugin,
}
```

The three layers of one plugin; `running` and `registered` are absent when the plugin is not
in them.

- `running` — What runs under this name.
- `registered` — What the latest registration holds for this name.
- `home` — How the plugin's directory and table in `config.toml` compare with what is registered.

### `development::PluginUnit::factory`

```rust
pub fn factory(&self) -> Option<ContentHash>
```

This host's factory code for the plugin, absent when it ships none.

Implements:

```rust
impl Serialize for PluginUnit
```

## struct `development::RegisteredPluginUnit`

`src/development/status.rs`

```rust
pub struct RegisteredPluginUnit {
    pub plugin: enco_kernel::RegisteredPlugin,
    pub another_sdk: bool,
}
```

What the latest registration holds for one plugin.

- `plugin` — The registered name, identity and code.
- `another_sdk` — The registered code was built with another SDK than this host's, and no build here with
  this host's SDK gave the same bytes; the next registration rebuilds it.

Implements:

```rust
impl Serialize for RegisteredPluginUnit
```

## struct `development::RenameArguments`

`src/development/arguments.rs`

```rust
pub struct RenameArguments<R = enco_core::Reason> {
    pub name: enco_core::PluginName,
    pub to: enco_core::PluginName,
    pub reason: R,
}
```

The arguments of `plugin_rename`.

- `name` — The plugin's current name.
- `to` — The new name.
- `reason` — Why the plugin is renamed, in one sentence; history shows it.

Implements:

```rust
impl<R: Clone> Clone for RenameArguments<R>
impl<R: Debug> Debug for RenameArguments<R>
impl<'de, R> Deserialize<'de> for RenameArguments<R> where R: Deserialize<'de>
impl<R: Eq> Eq for RenameArguments<R>
impl<R> JsonSchema for RenameArguments<R> where R: schemars::JsonSchema
impl<R: PartialEq> PartialEq for RenameArguments<R>
impl<R> Serialize for RenameArguments<R> where R: Serialize
```

## enum `development::RenameFailure`

`src/development/rename.rs`

```rust
pub enum RenameFailure {
    DirectoryExists(enco_core::PluginName),
    Factory(enco_core::PluginName),
    Unavailable(super::ContentFailure),
    Common(super::CommonError),
}
```

Why renaming a plugin failed.

- `DirectoryExists` — The home holds the plugin's directory, and something else at the new name.
- `Factory` — The plugin is a factory plugin, whether its directory replaces the factory code or not;
  the host fixes its name.
- `Unavailable` — The registered `config.toml`, which is to have the new name, could not be read.
- `Common` — What any operation may meet.

Implements:

```rust
impl Debug for RenameFailure
impl<E: Into<super::CommonError>> From<E> for RenameFailure
```

## struct `development::RewindArguments`

`src/development/arguments.rs`

```rust
pub struct RewindArguments {
    pub registration: enco_core::RegistrationRef,
    pub paths: Option<Vec<enco_core::IntentPath>>,
    pub overwrite: bool,
}
```

The arguments of `self_rewind`.

- `registration` — The registration whose versions are written back: a number for the paths every node
  shares, or `<node>:<number>` for `node/config.toml` and `node/README.md`.
- `paths` — The paths to rewind, among those the registration covers; omit to rewind every path whose
  registered version changed after it.

  A number covers `config.toml`, `plugins/<name>` with the plugin's current name,
  `AGENTS.md` and `profiles/<profile>.md`; `<node>:<number>` covers `node/config.toml` and
  `node/README.md`. A file or plugin that did not exist at that registration is removed
  from the home.
- `overwrite` — Overwrite unregistered changes in the paths rewound; ignored files and `.git` stay.

Implements:

```rust
impl Clone for RewindArguments
impl Debug for RewindArguments
impl<'de> Deserialize<'de> for RewindArguments
impl Eq for RewindArguments
impl JsonSchema for RewindArguments
impl PartialEq for RewindArguments
impl Serialize for RewindArguments
```

## struct `development::RewindConflict`

`src/development/rewind.rs`

```rust
pub struct RewindConflict {
    pub path: enco_core::IntentPath,
    pub conflicts: Vec<super::tree::WriteConflict>,
}
```

What keeps a rewind from writing one path.

- `path` — The path the rewind would write.
- `conflicts` — What stands in the way there.

Implements:

```rust
impl Debug for RewindConflict
impl Serialize for RewindConflict
```

## enum `development::RewindFailure`

`src/development/rewind.rs`

```rust
pub enum RewindFailure {
    OtherScope {
        path: enco_core::IntentPath,
        registration: enco_core::RegistrationRef,
    },
    UnknownPath(enco_core::IntentPath),
    NameTaken(enco_core::IntentPath),
    Blocked {
        conflicts: Vec<RewindConflict>,
        selected: Vec<enco_core::IntentPath>,
    },
    Unavailable {
        path: enco_core::IntentPath,
        content: Box<super::ContentUnavailable>,
    },
    Common(super::CommonError),
}
```

Why writing an earlier registration back failed.

- `OtherScope` — A path of the other scope than the registration's was named.
  - `path` — The path as the rewind named it.
  - `registration` — The registration the rewind named.
- `UnknownPath` — Nothing is at a path that was named: neither the latest nor the target registration has
  it, nor does the home or its baseline.
- `NameTaken` — A removed plugin would be written back whose name another plugin has now.
- `Blocked` — Something no registration holds would be overwritten or removed.
  - `conflicts` — What stands in the way, for each path.
  - `selected` — Every path the rewind selected.
- `Unavailable` — Registered content that was to be written cannot be read.
  - `path` — The path the content was to be written to.
  - `content` — Whose content it is, and why it cannot be read.
- `Common` — What any operation may meet.

Implements:

```rust
impl Debug for RewindFailure
impl<E: Into<super::CommonError>> From<E> for RewindFailure
```

## struct `development::Rewound`

`src/development/rewind.rs`

```rust
pub struct Rewound {
    pub registration: enco_core::RegistrationRef,
    pub written: Vec<enco_core::IntentPath>,
    pub removed: Vec<enco_core::IntentPath>,
    pub unchanged: Vec<enco_core::IntentPath>,
}
```

What a rewind wrote back into the home.

- `registration` — The registration whose files were written back.
- `written` — The paths whose files were written.
- `removed` — The paths removed, because the file or plugin did not exist at the registration.
- `unchanged` — The selected paths that already matched the registration.

### `development::Rewound::document`

`src/status/render/actions.rs`

```rust
pub fn document(&self, node: Option<&NodeName>) -> String
```

The rewind as the Markdown document a tool result shows.

`node` names this node when whoever reads it is on another.

Implements:

```rust
impl Serialize for Rewound
```

## struct `development::ScaffoldArguments`

`src/development/arguments.rs`

```rust
pub struct ScaffoldArguments {
    pub name: enco_core::PluginName,
}
```

The arguments of `plugin_scaffold`.

- `name` — The new plugin's name, or the name of a factory plugin whose source to take.

Implements:

```rust
impl Clone for ScaffoldArguments
impl Debug for ScaffoldArguments
impl<'de> Deserialize<'de> for ScaffoldArguments
impl Eq for ScaffoldArguments
impl JsonSchema for ScaffoldArguments
impl PartialEq for ScaffoldArguments
impl Serialize for ScaffoldArguments
```

## enum `development::ScaffoldFailure`

`src/development/scaffold.rs`

```rust
pub enum ScaffoldFailure {
    NameTaken(enco_core::PluginName),
    DirectoryExists(enco_core::PluginName),
    Common(super::CommonError),
}
```

Why creating a plugin directory failed.

- `NameTaken` — The name is already registered or reserved.
- `DirectoryExists` — The directory of the name already exists.
- `Common` — What any operation may meet.

Implements:

```rust
impl Debug for ScaffoldFailure
impl<E: Into<super::CommonError>> From<E> for ScaffoldFailure
```

## struct `development::Sdk`

`src/development/sdk.rs`

```rust
pub struct Sdk {
    /* private fields */
}
```

The plugin SDK sources embedded in the host binary, written to `sdk/` in each home.

### `development::Sdk::new`

```rust
pub fn new(files: &[(&str, &[u8])]) -> Result<Self, HostFault>
```

Wrap the embedded files, rejecting a path that is not canonical and relative, or a bundle
whose `rust-toolchain.toml` names no channel.

### `development::Sdk::hash`

```rust
pub fn hash(&self) -> ContentHash
```

Content hash of the sources that can change a plugin build, the toolchain included; the
SDK's own `Cargo.lock` is left out.

### `development::Sdk::toolchain`

```rust
pub fn toolchain(&self) -> &str
```

The Rust toolchain every plugin build in a home uses, as rustup names it.

### `development::Sdk::file`

```rust
pub fn file(&self, path: &str) -> Option<&[u8]>
```

One bundled file, such as the manifest or the lock a new plugin starts from.

### `development::Sdk::lock`

```rust
pub fn lock(&self) -> Option<&[u8]>
```

The tested dependency versions a new plugin starts from.

### `development::Sdk::write`

```rust
pub async fn write(&self, home: &Path) -> Result<(), EntryError>
```

Write the SDK to `sdk/` in `home`, replacing whatever is there, edits included.

Implements:

```rust
impl Clone for Sdk
```

## enum `development::SettingsComparison`

`src/development/home.rs`

```rust
pub enum SettingsComparison {
    Same,
    Changed,
    Unknown,
}
```

How a plugin's table in `config.toml` compares with the registered settings.

- `Same` — The table is the registered one.
- `Changed` — The table differs from the registered one.
- `Unknown` — `config.toml` or its plugin tables cannot be read; the reason is reported for `config.toml`.

Implements:

```rust
impl Clone for SettingsComparison
impl Copy for SettingsComparison
impl Debug for SettingsComparison
impl Eq for SettingsComparison
impl PartialEq for SettingsComparison
impl Serialize for SettingsComparison
```

## enum `development::SpaceResult`

`src/development/registration.rs`

```rust
pub enum SpaceResult {
    Registered(Box<enco_kernel::Registered>),
    Unchanged {
        unfollowed: Option<enco_kernel::RegistryError>,
    },
}
```

What an apply did for the Space's intent.

- `Registered` — It registered what the home changes.
- `Unchanged` — Nothing differs from what is registered, so the node tried to move to the latest
  registration again.
  - `unfollowed` — Why this node does not run that one; absent when it does. In JSON it is the reason's
    message.

### `development::SpaceResult::registered`

```rust
pub fn registered(&self) -> Option<&Registered>
```

The registration it made, if it made one.

Implements:

```rust
impl Serialize for SpaceResult
```

## enum `development::ToolchainProblem`

`src/development/toolchain.rs`

```rust
pub enum ToolchainProblem {
    NotFound {
        program: String,
    },
    Fails {
        said: String,
    },
    Target,
    Release {
        found: String,
    },
}
```

Why the SDK's toolchain cannot build plugins in the environment the build gets.

- `NotFound` — The environment leads to no program of a name the host starts for the build.
  - `program` — The name as it was looked up: `cargo`, or the compiler, which is the one `RUSTC`
    names, else `rustc`.
- `Fails` — `rustc` fails under the pinned toolchain, as it does when rustup has not installed it.
  - `said` — What it wrote to standard error, or how it ended when it wrote nothing.
- `Target` — The toolchain has no standard library for `wasm32-wasip2`.
- `Release` — The compiler the environment leads to does not go through rustup, so it ignores the
  pinned toolchain.
  - `found` — The release that `rustc -vV` reports.

Implements:

```rust
impl Debug for ToolchainProblem
```

## struct `development::UnitConflict`

`src/development/registration.rs`

```rust
pub struct UnitConflict {
    pub path: enco_core::IntentPath,
    pub changed_by: enco_kernel::ChangedBy,
}
```

One unit in the home that holds unregistered changes while another registration changed it
since the home last followed it.

- `path` — The configuration file, plugin directory or instructions file that conflicts.
- `changed_by` — Which accepted registration last changed the unit, and who offered it.

Implements:

```rust
impl Clone for UnitConflict
impl Debug for UnitConflict
impl Eq for UnitConflict
impl PartialEq for UnitConflict
impl Serialize for UnitConflict
```

## struct `development::UnitDiff`

`src/development/history.rs`

```rust
pub struct UnitDiff {
    pub path: IntentPath,
    pub plugin: Option<PluginId>,
    pub name_taken: bool,
    pub difference: UnitDifference,
}
```

How one unit differs between the two sides.

- `path` — Where the unit is in the home.
- `plugin` — The plugin's identity, which stays the same across renames; absent for a unit that is one
  file and for a directory no registration has.
- `name_taken` — Whether another plugin has taken the name in `path`; that one may differ too, in a unit
  of its own.
- `difference` — What differs in it; its case is a key of its own in JSON.

Implements:

```rust
impl Serialize for UnitDiff
```

## enum `development::UnitDifference`

`src/development/history.rs`

```rust
pub enum UnitDifference {
    Files(Vec<FileDiff>),
    Unavailable(ContentUnavailable),
}
```

What a comparison finds in a unit whose two sides are not equal.

- `Files` — The files that differ.
- `Unavailable` — One side cannot be read, so its files are not compared.

Implements:

```rust
impl Serialize for UnitDifference
```

## type `development::FactoryFiles`

`src/development/scaffold.rs`

```rust
pub type FactoryFiles = [(&'static str, &'static [u8])];
```

One factory plugin's shipped files, as paths relative to its directory and their bytes.

## const `development::APPLY`

`src/development/call.rs`

```rust
pub const APPLY: &str = "self_apply";
```

Name of the tool that registers every change in the home.

## const `development::HISTORY`

`src/development/call.rs`

```rust
pub const HISTORY: &str = "self_history";
```

Name of the tool that lists registrations and compares versions of the home's files.

## const `development::HISTORY_PAGE_SIZE`

`src/development/history/query.rs`

```rust
pub const HISTORY_PAGE_SIZE: usize = 20;
```

How many registrations one page of the history lists.

## const `development::MANUAL_DIRECTORY`

`src/development/manual.rs`

```rust
pub const DIRECTORY: &str = "manual";
```

The directory under the home that holds the manual.

## const `development::RENAME`

`src/development/call.rs`

```rust
pub const RENAME: &str = "plugin_rename";
```

Name of the tool that renames a plugin wherever it is named.

## const `development::REWIND`

`src/development/call.rs`

```rust
pub const REWIND: &str = "self_rewind";
```

Name of the tool that writes an earlier registration's files back into the home.

## const `development::SCAFFOLD`

`src/development/call.rs`

```rust
pub const SCAFFOLD: &str = "plugin_scaffold";
```

Name of the tool that creates a plugin directory in the home.

## const `development::STATUS`

`src/development/call.rs`

```rust
pub const STATUS: &str = "self_status";
```

Name of the tool that shows Enco's state and what needs attention.

# module `enco_host::key_file`

`src/key_file.rs`

A node's private key files: each keeps one key as text, readable by this user alone, and is
created once and never replaced.

What the text of a key is, and which public half its member record must name, belong to
whoever keeps the key here.

- enum `key_file::KeyError` — A key file is missing, cannot be read or created, or is not this node's.
- fn `key_file::ensure` — The key kept at `path`, created as the text `generate` gives when no file is there; `parse` reads a key from its text.
- fn `key_file::open` — The key kept at `path`, which `parse` reads from its text; fails when no file is there.

## enum `key_file::KeyError`

`src/key_file.rs`

```rust
pub enum KeyError {
    Missing {
        path: std::path::PathBuf,
    },
    Unreadable {
        path: std::path::PathBuf,
        reason: String,
    },
    Uncreatable {
        path: std::path::PathBuf,
        reason: String,
    },
    Mismatch {
        path: std::path::PathBuf,
    },
}
```

A key file is missing, cannot be read or created, or is not this node's.

- `Missing` — No key file exists; it is created once, when the node founds its Space.
  - `path` — Where the key file belongs.
- `Unreadable` — The key file could not be read, or holds no private key.
  - `path` — The key file.
  - `reason` — What failed.
- `Uncreatable` — The key file could not be created.
  - `path` — Where the key file belongs.
  - `reason` — What failed.
- `Mismatch` — The key file holds another key than the one this node's member record names.
  - `path` — The key file.

Implements:

```rust
impl Debug for KeyError
impl Display for KeyError
impl Error for KeyError
impl From<KeyError> for RelayCertError
impl From<KeyError> for VaultError
```

## fn `key_file::ensure`

`src/key_file.rs`

```rust
pub fn ensure<K>(path: &std::path::Path, generate: impl FnOnce() -> Result<String, String>, parse: impl FnOnce(&str) -> Result<K, String>) -> Result<K, KeyError>
```

The key kept at `path`, created as the text `generate` gives when no file is there; `parse`
reads a key from its text.

A new file is readable by this user alone and appears whole or not at all; a directory this
creates for it only this user can enter. A file already there is used as it is and never
replaced, so this can run again after a crash. Calls for one key come one at a time: two
that both find no file would each create one.

## fn `key_file::open`

`src/key_file.rs`

```rust
pub fn open<K>(path: &std::path::Path, parse: impl FnOnce(&str) -> Result<K, String>) -> Result<K, KeyError>
```

The key kept at `path`, which `parse` reads from its text; fails when no file is there.

# module `enco_host::link`

`src/link.rs`

The link between this node and the other members of its Space, as the host sees it.

It is the port the link's adapter implements, and how the link stands with each member and
each member's relay right now. A "connection" in the host is a channel's; what two members
keep between them is their link. The link also hears nodes that are not members yet and ask
to join.

The link itself, with its keys and its connections, is the adapter the application binds. It
reads the members' records and nothing else of the control plane, and what it knows of each
member it keeps in memory.

- enum `link::Apart` — How this node's link stands with a member it knows while no connection is held with it.
- enum `link::DialFailure` — Why the latest attempt to connect with a member failed, as this end of it saw.
- struct `link::Incoming` — A request a member sent to this node, to be answered once.
- enum `link::LinkState` — How this node's link stands with another member right now.
- enum `link::NotServed` — Why this node does not serve the relay its record declares.
- enum `link::RelayCertError` — Why the record of a relay this node would run could not be made.
- enum `link::RelayFailure` — Why this node did not reach a member's relay, by the layer that failed.
- enum `link::RelayState` — How this node stands with the relay a member's record declares.
- struct `link::Unlinked` — The link of a node that reaches no other member and that none reaches.
- enum `link::Unreached` — Why a request to a member failed, by what is known to have happened.
- struct `link::Unserved` — What this node's member record declares that this node does not serve now.
- trait `link::Link` — What carries requests between this node and the other members of its Space.
- const `link::MESSAGE_MAX_BYTES` — The most bytes a request or an answer may have.

## enum `link::Apart`

`src/link.rs`

```rust
pub enum Apart {
    Dialing {
        failed: Option<DialFailure>,
    },
    Awaited {
        failed: Option<DialFailure>,
    },
    NoRoute,
    InvalidRecord {
        reason: String,
    },
}
```

How this node's link stands with a member it knows while no connection is held with it.

- `Dialing` — This node knows a way to the member, and goes on dialing it.
  - `failed` — Why the latest attempt failed; none until one has failed since the link started or
    the nodes were last connected.
- `Awaited` — This node knows no way to the member, and declares an address at which the member dials
  it.
  - `failed` — Why the latest attempt failed, as this end saw it; none until one has failed since
    the link started or the nodes were last connected.
- `NoRoute` — Neither end declares an address and the Space runs no relay this node can use, so neither
  can dial the other.
- `InvalidRecord` — Neither dialed nor awaited: this node's link cannot read the member's record.
  - `reason` — What in the record it cannot read, as the link gives it.

Implements:

```rust
impl Clone for Apart
impl Debug for Apart
impl Eq for Apart
impl From<Apart> for LinkState
impl PartialEq for Apart
impl Serialize for Apart
```

## enum `link::DialFailure`

`src/link.rs`

```rust
pub enum DialFailure {
    NoConnection {
        reason: String,
    },
    SpaceVersion {
        ours: enco_space::SpaceVersion,
        theirs: enco_space::SpaceVersion,
    },
    Unproven,
    Refused,
}
```

Why the latest attempt to connect with a member failed, as this end of it saw.

Either end records it. The other end of the attempt holds the key the member's end is
addressed by: the end that dialed reached the endpoint the member's record names, and the
handshake gave the end that accepted the dialer's endpoint key. That it is the member is
what the attempt was to prove. Only what the other end said gives one of the last three
reasons: an attempt that it left, or that took too long, is one without a connection. A
dialer says nothing as it turns away, so that is all the end that accepted learns when the
dialer does not admit it.

- `NoConnection` — No connection came about, and not for one of the reasons the other variants give.

  Usually nothing answered where the end that dialed tried, or the connection was lost or
  took too long before either end had turned the other away.
  - `reason` — The account of what failed, as the layer that failed gives it.
- `SpaceVersion` — The other end of the attempt speaks another Space version, and nodes of different
  versions do not connect.
  - `ours` — The version this node speaks.
  - `theirs` — The version it speaks.
- `Unproven` — The other end of the attempt did not prove that it is the member: it gave no proof, or
  one that the member's record does not bear out.
- `Refused` — The other end said that it does not take this node for a member; only the end that
  dialed reads this.

Implements:

```rust
impl Clone for DialFailure
impl Debug for DialFailure
impl Eq for DialFailure
impl PartialEq for DialFailure
impl Serialize for DialFailure
```

## struct `link::Incoming`

`src/link.rs`

```rust
pub struct Incoming {
    /* private fields */
}
```

A request a member sent to this node, to be answered once.

### `link::Incoming::new`

```rust
pub fn new(from: NodeId, request: Vec<u8>) -> (Self, oneshot::Receiver<Vec<u8>>)
```

The request `request` as it arrived from the member `from`, and where its answer appears.

`from` is the member that the connection's other end has proven to be. The answer's end
fails when the request is dropped unanswered.

### `link::Incoming::from`

```rust
pub fn from(&self) -> NodeId
```

The member that sent it.

### `link::Incoming::request`

```rust
pub fn request(&self) -> &[u8]
```

What the member sent.

### `link::Incoming::given_up`

```rust
pub async fn given_up(&mut self)
```

Wait until the member no longer waits for the answer: it gave the request up, or the
connection it came on was lost.

### `link::Incoming::answer`

```rust
pub fn answer(self, answer: Vec<u8>)
```

Answer the member with `answer`.

Implements:

```rust
impl Debug for Incoming
```

## enum `link::LinkState`

`src/link.rs`

```rust
pub enum LinkState {
    Connected,
    Apart(Apart),
}
```

How this node's link stands with another member right now.

A pair of members is linked by an authenticated transport connection, which either end dials
that knows a way to the other: an address the other declares, or a relay. When both dialed at
once there are two, and the link lasts as long as either. In JSON every state is one object
tagged by `kind`.

- `Connected` — The two are connected, and each end has proven to the other which member it is.
- `Apart` — Not connected, and how the two stand apart; in JSON this is tagged by its own `kind`.

Implements:

```rust
impl Clone for LinkState
impl Debug for LinkState
impl Eq for LinkState
impl From<Apart> for LinkState
impl PartialEq for LinkState
impl Serialize for LinkState
```

## enum `link::NotServed`

`src/link.rs`

```rust
pub enum NotServed {
    Key {
        reason: String,
    },
    Listen {
        reason: String,
    },
}
```

Why this node does not serve the relay its record declares.

- `Key` — The relay's key file cannot be read, or the certificate in the record is not of its key;
  declaring the relay again issues a certificate of the key.
  - `reason` — What failed.
- `Listen` — The relay cannot listen at the port its URL names, for example because another program
  holds it; Enco tries again when it restarts.
  - `reason` — What failed.

Implements:

```rust
impl Clone for NotServed
impl Debug for NotServed
impl Display for NotServed
impl Eq for NotServed
impl Error for NotServed
impl PartialEq for NotServed
impl Serialize for NotServed
```

## enum `link::RelayCertError`

`src/link.rs`

```rust
pub enum RelayCertError {
    Key(crate::key_file::KeyError),
    Certificate(String),
}
```

Why the record of a relay this node would run could not be made.

- `Key` — The relay's key file cannot be created or read.
- `Certificate` — The relay's certificate cannot be signed.

Implements:

```rust
impl Debug for RelayCertError
impl Display for RelayCertError
impl Error for RelayCertError
impl From<KeyError> for RelayCertError
impl From<RelayCertError> for DeclareError
```

## enum `link::RelayFailure`

`src/link.rs`

```rust
pub enum RelayFailure {
    Unreachable {
        reason: String,
    },
    TlsHandshake {
        reason: String,
    },
    Certificate {
        reason: String,
    },
    ProtocolIncompatible,
    Refused {
        reason: String,
    },
    Connection {
        reason: String,
    },
}
```

Why this node did not reach a member's relay, by the layer that failed.

- `Unreachable` — No TCP connection came about, or the handshake did not finish in time.
  - `reason` — What failed, as the transport gives it.
- `TlsHandshake` — The TLS handshake failed, for example because the relay does not take the hybrid key
  exchange.
  - `reason` — What the TLS layer reported.
- `Certificate` — The relay presented another certificate than the one the member's record declares.
  - `reason` — What certificate verification reported.
- `ProtocolIncompatible` — The relay speaks no relay protocol version this node accepts.
- `Refused` — The relay refused this node's endpoint.
  - `reason` — The reason the relay gave.
- `Connection` — The connection this node keeps with the relay it is reached through failed or was lost,
  while a TLS handshake with it succeeds or has not been tried yet.
  - `reason` — What failed, as the endpoint gives it.

Implements:

```rust
impl Clone for RelayFailure
impl Debug for RelayFailure
impl Eq for RelayFailure
impl PartialEq for RelayFailure
impl Serialize for RelayFailure
```

## enum `link::RelayState`

`src/link.rs`

```rust
pub enum RelayState {
    Connected,
    Reachable,
    Unreached {
        failed: Option<RelayFailure>,
    },
    InvalidRecord {
        reason: String,
    },
}
```

How this node stands with the relay a member's record declares.

The endpoint holds a connection with one relay, through which the other members reach this
node; it uses another only to reach a member that is reached through that one.

- `Connected` — This node is connected to the relay, and the other members reach it through this one.
- `Reachable` — A handshake with the relay succeeds; the other members reach this node through another.
- `Unreached` — The relay was not reached.
  - `failed` — Why the latest try failed; none while this node is connecting to it, or before the
    first try ends.
- `InvalidRecord` — The certificate the member's record declares cannot be read, so this node does not use
  the relay.
  - `reason` — What in the certificate cannot be read.

Implements:

```rust
impl Clone for RelayState
impl Debug for RelayState
impl Eq for RelayState
impl PartialEq for RelayState
impl Serialize for RelayState
```

## struct `link::Unlinked`

`src/link.rs`

```rust
pub struct Unlinked;
```

The link of a node that reaches no other member and that none reaches.

A node founds its Space with it: until a second member joins there is no one to link to. It
holds no keys and no endpoint, so it reports no relay and nothing unserved, its relay pass
lets no one through, and it makes no relay record.

Implements:

```rust
impl Clone for Unlinked
impl Copy for Unlinked
impl Debug for Unlinked
impl Default for Unlinked
impl Link for Unlinked
```

## enum `link::Unreached`

`src/link.rs`

```rust
pub enum Unreached {
    Apart(Option<Apart>),
    Unanswered {
        reason: String,
    },
}
```

Why a request to a member failed, by what is known to have happened.

- `Apart` — No connection was held with the member, so nothing was sent.

  Carries how the link stood apart from the member at that check, or none when the link
  has not met the member yet.
- `Unanswered` — The request may have reached the member, and no answer came.

  The connection was lost, the member's host let go of the request, or the request or the
  answer was longer than a message may be.
  - `reason` — The account of what failed, as the layer that failed gives it.

Implements:

```rust
impl Clone for Unreached
impl Debug for Unreached
impl Display for Unreached
impl Eq for Unreached
impl Error for Unreached
impl PartialEq for Unreached
```

## struct `link::Unserved`

`src/link.rs`

```rust
pub struct Unserved {
    pub unbound_ports: Vec<u16>,
    pub relay: Option<NotServed>,
}
```

What this node's member record declares that this node does not serve now.

The record is the control plane's, so it can change at any time; the link serves what the
record declared when the link started, and the relay it declares from when the link takes
up each change.

- `unbound_ports` — The UDP ports the record declares that the endpoint did not bind when the link started.

  They are in ascending order. Enco binds them once it restarts; until then the other
  members cannot dial this node there.
- `relay` — Why this node does not serve the relay the record declares; none when it does, when the
  record declares none, or when the link has not taken up the record yet.

### `link::Unserved::is_empty`

```rust
pub fn is_empty(&self) -> bool
```

Whether this node serves everything its record declares.

Implements:

```rust
impl Clone for Unserved
impl Debug for Unserved
impl Default for Unserved
impl Eq for Unserved
impl PartialEq for Unserved
impl Serialize for Unserved
```

## trait `link::Link`

`src/link.rs`

```rust
pub trait Link: Send + Sync
```

What carries requests between this node and the other members of its Space.

A request goes to one member, whose host answers it. Both ends have proven to each other
which member they are before any request passes, so a request that arrives comes from a
member. What a request and its answer say is the host's own matter: the link carries bytes.

The link also hears nodes that are not members yet and ask to join with a ticket; each has
proven, on the connection it dialed, that it holds the keys its record names.

### `link::Link::request`

```rust
async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached>
```

Send `request` to `member` and wait for the answer of its host.

Fails with `Unreached::Apart` when no connection is held with the member, so nothing
was sent; the variant carries how the link stood apart from the member when it checked,
or none when the link has not met the member yet. Fails with `Unreached::Unanswered`
when the request may have reached the member: the connection was lost, the member's host
let go of the request, or the request or the answer is longer than `MESSAGE_MAX_BYTES`.
Dropping the future gives the request up, which the member's host hears of
(`Incoming::given_up`).

### `link::Link::incoming`

```rust
async fn incoming(&self) -> Option<Incoming>
```

The next request a member sent to this node; none once the link takes no more.

The requests wait here in the order they arrived, for the one reader that answers them.
Dropping the future before it resolves takes no request: the next call gives it.

### `link::Link::applicant`

```rust
async fn applicant(&self) -> Option<Applicant>
```

The next node that asks to join with a ticket; none once the link takes no more.

The applicants wait here in the order they arrived, for the one reader that has them
join.

### `link::Link::removed`

```rust
async fn removed(&self) -> ()
```

Wait until a member says that this node was removed from the Space.

The member says so on a connection on which each end has proven to the other which node it
is, whichever end dialed it. It resolves again whenever it is called after that.

### `link::Link::states`

```rust
fn states(&self) -> BTreeMap<NodeId, LinkState>
```

How this node's link stands with each other member it knows right now.

A member the link has not met is absent.

### `link::Link::relays`

```rust
fn relays(&self) -> BTreeMap<NodeId, RelayState>
```

How this node stands right now with the relay each member's record declares, this node's
own included, by the member that runs it.

A relay the link has not taken up from the records yet is absent.

### `link::Link::unserved`

```rust
fn unserved(&self, own: &Member) -> Unserved
```

What `own`, this node's member record, declares that this node does not serve now.

### `link::Link::relay_pass`

```rust
fn relay_pass(&self, expires_at: DateTime<Utc>) -> RelayPass
```

A pass, signed by this node, that has the Space's relays let through a node that holds
one of its tickets, until `expires_at`.

### `link::Link::relay_record`

```rust
async fn relay_record(&self, url: RelayUrl, current: Option<&Relay>) -> Result<Relay, RelayCertError>
```

The record of a relay this node would run at `url`.

It is `current` when that is at `url` and its certificate is of this node's relay key,
otherwise a new certificate of that key. The key is created the first time and is one for
every record, also for those asked for at once. Fails when the key file cannot be created or
read, or the certificate cannot be signed.

## const `link::MESSAGE_MAX_BYTES`

`src/link.rs`

```rust
pub const MESSAGE_MAX_BYTES: usize = _;
```

The most bytes a request or an answer may have.

A link refuses to send a longer one, and the end that reads a longer one stops reading; the
request then finds no answer.

# module `enco_host::membership`

`src/membership.rs`

Changing who the Space's members are, and what this node declares of itself.

`Membership` is the one owner that issues tickets and submits the commands that change the
members, and `OwnRecord` the one that submits those that change this node's own record.

The member records are the control plane's, and the store keeps the Raft group in step with
them; for each change of the full nodes, the vault seals every Space secret anew. A ticket pins
its issuer's identity key by hash and carries a one-time secret; the store keeps only the
secret's hash. A node that presents one has proven the keys its record names before the host
hears of it, and the issuer has proven itself before the secret is sent.

- struct `membership::Applicant` — A node that asks to join the Space, presenting a ticket.
- struct `membership::Declaration` — What this node is to declare of itself; what is left out stays as it declared it before.
- enum `membership::DeclarationRefused` — Why the control plane recorded nothing of what this node declared of itself.
- enum `membership::DeclareError` — Why this node's declaration was not recorded.
- struct `membership::Declared` — This node's record after a declaration.
- struct `membership::InvalidTicket` — Why a text is not a ticket.
- enum `membership::IssueError` — Why no ticket could be issued.
- struct `membership::Issued` — A ticket as it is issued, and until when a node may use it for the first time.
- enum `membership::JoinRefused` — Why the control plane did not let a node join the Space.
- struct `membership::Membership` — Where this node changes the Space's members: it issues tickets, has the nodes that present one join, and removes members.
- struct `membership::NamedVoters` — The members that vote once the owner named them, and what there is to know about them.
- struct `membership::OwnRecord` — Where this node declares its own record.
- enum `membership::Refusal` — Why the node could not join, as it is told.
- struct `membership::RelayPass` — A pass that has the Space's relays let through a node that holds one of a member's tickets, until the ticket's first use is due.
- struct `membership::Relayed` — The Space's relays a ticket names, through which its holder reaches the issuer, and the pass that has them let it through.
- enum `membership::RemoveError` — Why a member was not removed from the Space.
- struct `membership::StillVotes` — The control plane did not remove the member: it votes on the order of commands.
- struct `membership::Ticket` — What a member issues and a new node presents: where to reach the issuer, how to know it, and the one-time secret.
- enum `membership::TicketRefused` — Why a ticket could not be used.
- struct `membership::TicketSecret` — The secret a ticket carries, which its holder presents to the issuer.
- enum `membership::VotersError` — Why who votes was not changed.
- type `membership::Answer` — What the node is answered with: the Space's members, or why it cannot join.

## struct `membership::Applicant`

`src/membership/applicant.rs`

```rust
pub struct Applicant {
    /* private fields */
}
```

A node that asks to join the Space, presenting a ticket.

The link gives one only once the node proved, on the connection it dialed, that it holds
the identity key and the endpoint key its record names. What the host is given of the
ticket is the hash of its secret: the presented secret itself never passes through here.

### `membership::Applicant::new`

```rust
pub fn new(secret: &TicketSecret, member: Member) -> (Self, oneshot::Receiver<Answer>)
```

The applicant whose record is `member` and who presented `secret`, and where its answer
appears.

### `membership::Applicant::member`

```rust
pub fn member(&self) -> &Member
```

The node's record.

### `membership::Applicant::answer`

```rust
pub fn answer(self, answer: Answer)
```

Answer the node with `answer`.

Implements:

```rust
impl Debug for Applicant
```

## struct `membership::Declaration`

`src/membership/own_record.rs`

```rust
pub struct Declaration {
    pub addresses: Option<enco_core::Addresses>,
    pub relay: enco_space::RelayChange<enco_core::RelayUrl>,
    pub uptime: Option<enco_core::Uptime>,
}
```

What this node is to declare of itself; what is left out stays as it declared it before.

- `addresses` — Where the other members dial it.
- `relay` — What becomes of the relay it runs. The URL of one to run is where it listens, and where
  the other members reach it.
- `uptime` — Whether its machine is there all the time; for a full node alone.

Implements:

```rust
impl Clone for Declaration
impl Debug for Declaration
impl Default for Declaration
impl<'de> Deserialize<'de> for Declaration
impl Eq for Declaration
impl PartialEq for Declaration
impl Serialize for Declaration
```

## enum `membership::DeclarationRefused`

`src/store/membership.rs`

```rust
pub enum DeclarationRefused {
    RelayTaken {
        url: enco_core::RelayUrl,
    },
    OnlyVotes,
}
```

Why the control plane recorded nothing of what this node declared of itself.

- `RelayTaken` — Another member runs a relay there.
  - `url` — Where this node would have run its relay.
- `OnlyVotes` — An uptime was declared, and this node is a witness.

Implements:

```rust
impl Debug for DeclarationRefused
impl Display for DeclarationRefused
impl Error for DeclarationRefused
impl From<DeclarationRefused> for DeclareError
```

## enum `membership::DeclareError`

`src/membership/own_record.rs`

```rust
pub enum DeclareError {
    Refused(crate::store::DeclarationRefused),
    Certificate(crate::link::RelayCertError),
    Submit(enco_kernel::SubmitError),
}
```

Why this node's declaration was not recorded.

- `Refused` — The control plane refused it, and nothing of it was recorded.
- `Certificate` — The certificate of the relay could not be issued.
- `Submit` — This node has no decision on the declaration, or its store failed.

Implements:

```rust
impl Debug for DeclareError
impl Display for DeclareError
impl Error for DeclareError
impl From<DeclarationRefused> for DeclareError
impl From<RelayCertError> for DeclareError
impl From<SubmitError> for DeclareError
```

## struct `membership::Declared`

`src/membership/own_record.rs`

```rust
pub struct Declared {
    pub member: enco_core::Member,
    pub unbound_ports: Vec<u16>,
}
```

This node's record after a declaration.

- `member` — The record as the control plane holds it now.
- `unbound_ports` — The UDP ports the record declares that this node did not bind when Enco started, in
  ascending order; Enco binds them once it restarts.

### `membership::Declared::document`

`src/status/render/link.rs`

```rust
pub fn document(&self) -> String
```

This node's record as `enco node set` leaves it.

Implements:

```rust
impl Clone for Declared
impl Debug for Declared
impl Eq for Declared
impl PartialEq for Declared
impl Serialize for Declared
```

## struct `membership::InvalidTicket`

`src/membership/ticket.rs`

```rust
pub struct InvalidTicket(/* private field */);
```

Why a text is not a ticket.

Implements:

```rust
impl Debug for InvalidTicket
impl Display for InvalidTicket
impl Error for InvalidTicket
```

## enum `membership::IssueError`

`src/membership.rs`

```rust
pub enum IssueError {
    Undialable,
    Store(enco_kernel::StoreError),
}
```

Why no ticket could be issued.

- `Undialable` — This node declares no address and the Space runs no relay, so a node with a ticket could
  not reach it.
- `Store` — The store failed.

Implements:

```rust
impl Debug for IssueError
impl Display for IssueError
impl Error for IssueError
impl From<StoreError> for IssueError
```

## struct `membership::Issued`

`src/membership.rs`

```rust
pub struct Issued {
    pub ticket: Ticket,
    pub expires_at: enco_core::DateTime<enco_core::Utc>,
}
```

A ticket as it is issued, and until when a node may use it for the first time.

- `ticket` — The ticket itself, which the owner passes to the new node.
- `expires_at` — Until when a node may use it for the first time.

Implements:

```rust
impl Debug for Issued
impl Serialize for Issued
```

## enum `membership::JoinRefused`

`src/store/membership.rs`

```rust
pub enum JoinRefused {
    Removed {
        node: enco_core::NodeId,
    },
    NameTaken {
        name: enco_core::NodeName,
    },
    MemberDiffers {
        node: enco_core::NodeId,
    },
    RelayTaken,
}
```

Why the control plane did not let a node join the Space.

- `Removed` — The node was a member and was removed from the Space, which nothing takes back.
  - `node` — The node that asked to join.
- `NameTaken` — Another member has the name the node asked for.
  - `name` — The name both would have.
- `MemberDiffers` — The node is a member already, under another record than the one it gave.
  - `node` — The member that gave another record.
- `RelayTaken` — Another member already runs a relay at the URL the node's record declares.

Implements:

```rust
impl Clone for JoinRefused
impl Debug for JoinRefused
impl<'de> Deserialize<'de> for JoinRefused
impl Display for JoinRefused
impl Eq for JoinRefused
impl Error for JoinRefused
impl From<JoinRefused> for Refusal
impl PartialEq for JoinRefused
impl Serialize for JoinRefused
```

## struct `membership::Membership`

`src/membership.rs`

```rust
pub struct Membership {
    /* private fields */
}
```

Where this node changes the Space's members: it issues tickets, has the nodes that present one
join, and removes members.

### `membership::Membership::set_voters`

`src/membership/voters.rs`

```rust
pub async fn set_voters(&self, voters: &[NodeName]) -> Result<NamedVoters, VotersError>
```

Have exactly the members named `voters` vote on what the control plane decides; those that
vote then.

It answers once they do. A change that takes longer is recorded all the same and goes on by
itself, which the answer says. Every node named has to be connected with this one: the
change takes a majority of them, and the control plane could stop at once without it. The
log does not say who is connected, so the node that proposes the change sees to it.

### `membership::Membership::new`

```rust
pub fn new(store: Arc<FullNodeStore>, vault: Arc<Vault>, link: Arc<dyn Link>, clock: Arc<dyn Clock>) -> Self
```

Membership changes for the Space whose store is `store`.

`vault` seals its secrets anew for each, `link` hears the nodes that ask to join, and
tickets expire by `clock`.

### `membership::Membership::issue_ticket`

```rust
pub async fn issue_ticket(&self) -> Result<Issued, IssueError>
```

Issue a ticket that lets one new node join the Space for the next ten minutes; the
ticket and until when.

The issuer is this node as the control plane holds it now, so the ticket names the
addresses it declares and the relays the members run. Fails when this node declares no
address and the Space runs no relay.

### `membership::Membership::join`

```rust
pub async fn join(&self, applicant: Applicant)
```

Have `applicant` join the Space, and answer it with the members or why it cannot join.

The ticket is checked and bound to the node before the join is submitted, so a ticket
is spent only by the node that presented it. When a full node joins, every Space secret is
sealed anew to the full nodes and to it, and each sealing key is read whether or not a
secret holds a value: a node whose key this store cannot seal to does not join. A node
that is a member under the same record joins again without a change.

### `membership::Membership::remove`

```rust
pub async fn remove(&self, name: &NodeName) -> Result<RemovedNode, RemoveError>
```

Remove the member named `name` from the Space; the removed node, with the secrets it still
knows.

When it was a full node, every Space secret is sealed anew to those that remain, which takes
back no value the node has read: those it knows are to be replaced. The node stops once it
learns of its removal, which this does not wait for. For one that voted until just now it
waits until its vote is needed no more. Fails when no member has the name, for this node
itself, for a member that votes, and when no decision on it reaches this node.

### `membership::Membership::follow`

```rust
pub fn follow(self: Arc<Self>) -> Following
```

Answer the nodes that ask to join over the link, until shutdown.

## struct `membership::NamedVoters`

`src/membership/voters.rs`

```rust
pub struct NamedVoters {
    pub voters: Vec<enco_core::NodeName>,
    pub changing: bool,
    pub indispensable: Vec<enco_core::NodeName>,
    pub often_offline: Vec<enco_core::NodeName>,
}
```

The members that vote once the owner named them, and what there is to know about them.

- `voters` — Those that are to vote, in the order the control plane lists the members.
- `changing` — Whether the change is still under way, so that those that voted before are needed as well.
- `indispensable` — The voters without which the others cannot decide anything, since they do not reach one
  another.
- `often_offline` — The voters whose machines are often offline.

### `membership::NamedVoters::document`

`src/status/render/voters.rs`

```rust
pub fn document(&self) -> String
```

Who votes, and what may keep them from deciding anything.

Implements:

```rust
impl Clone for NamedVoters
impl Debug for NamedVoters
impl Eq for NamedVoters
impl PartialEq for NamedVoters
impl Serialize for NamedVoters
```

## struct `membership::OwnRecord`

`src/membership/own_record.rs`

```rust
pub struct OwnRecord {
    /* private fields */
}
```

Where this node declares its own record.

### `membership::OwnRecord::new`

```rust
pub fn new(space: Arc<SpaceStore>, link: Arc<dyn Link>) -> Self
```

The record of the node of `space`, whose relay key `link` keeps.

### `membership::OwnRecord::declare`

```rust
pub async fn declare(&self, declaration: Declaration) -> Result<Declared, DeclareError>
```

Declare `declaration` of this node; its record then.

All of it is recorded or none is. A relay gets a certificate of this node's relay key; one
at the URL it runs already keeps its certificate. Fails when another member runs a relay at
the URL, when the certificate cannot be issued, when an uptime is declared for a witness,
and when no decision reaches this node.

## enum `membership::Refusal`

`src/membership/applicant.rs`

```rust
pub enum Refusal {
    Ticket(crate::store::TicketRefused),
    Join(crate::store::JoinRefused),
    Unable {
        reason: String,
    },
}
```

Why the node could not join, as it is told.

- `Ticket` — The ticket was not usable.
- `Join` — The control plane did not let the node join.
- `Unable` — The member that issued the ticket could not have the node join.
  - `reason` — What failed.

Implements:

```rust
impl Clone for Refusal
impl Debug for Refusal
impl<'de> Deserialize<'de> for Refusal
impl Display for Refusal
impl Eq for Refusal
impl Error for Refusal
impl From<JoinRefused> for Refusal
impl From<MemberChangeError> for Refusal
impl From<StoreError> for Refusal
impl From<TicketRefused> for Refusal
impl PartialEq for Refusal
impl Serialize for Refusal
```

## struct `membership::RelayPass`

`src/membership/ticket.rs`

```rust
pub struct RelayPass(/* private field */);
```

A pass that has the Space's relays let through a node that holds one of a member's tickets,
until the ticket's first use is due.

A member signs it, and a member's relay checks it against the signer's record. Its text
belongs to the link, which alone writes and reads it; it is a bearer credential, so nothing
prints it but the ticket's text form.

### `membership::RelayPass::new`

```rust
pub fn new(text: String) -> Self
```

The pass written as `text`, which only a link writes and reads.

### `membership::RelayPass::as_str`

```rust
pub fn as_str(&self) -> &str
```

The pass as text.

Implements:

```rust
impl Clone for RelayPass
impl Debug for RelayPass
impl<'de> Deserialize<'de> for RelayPass
impl Serialize for RelayPass
```

## struct `membership::Relayed`

`src/membership/ticket.rs`

```rust
pub struct Relayed {
    /* private fields */
}
```

The Space's relays a ticket names, through which its holder reaches the issuer, and the pass
that has them let it through.

### `membership::Relayed::new`

```rust
pub fn new(relays: Vec<Relay>, pass: RelayPass) -> Option<Self>
```

The relays `relays`, which `pass` lets a ticket's holder through; none when there are
none.

### `membership::Relayed::relays`

```rust
pub fn relays(&self) -> &[Relay]
```

The relays, at least one, each with the certificate its member's record declares.

### `membership::Relayed::pass`

```rust
pub fn pass(&self) -> &RelayPass
```

The pass to present to the relays.

Implements:

```rust
impl Clone for Relayed
impl Debug for Relayed
impl<'de> Deserialize<'de> for Relayed
impl Serialize for Relayed
```

## enum `membership::RemoveError`

`src/membership.rs`

```rust
pub enum RemoveError {
    NotAMember {
        name: enco_core::NodeName,
        members: Vec<enco_core::NodeName>,
    },
    ThisNode {
        name: enco_core::NodeName,
    },
    StillVotes {
        name: enco_core::NodeName,
        refused: StillVotes,
    },
    VoteStillNeeded {
        name: enco_core::NodeName,
    },
    Change(crate::secrets::MemberChangeError),
    Store(enco_kernel::StoreError),
}
```

Why a member was not removed from the Space.

- `NotAMember` — No member of the Space has the name.
  - `name` — The name asked for.
  - `members` — The names the members have.
- `ThisNode` — The name is this node's, and the removal of a node ends what it hears of the Space, the
  answer to its own command included.
  - `name` — This node's name.
- `StillVotes` — The control plane did not remove the member, which votes.
  - `name` — The member's name.
  - `refused` — Why not.
- `VoteStillNeeded` — The member votes no more, but its vote is needed until the change of the voters is complete,
  which did not come about in time. Nothing was removed.
  - `name` — The member's name.
- `Change` — The Space's secrets could not be sealed anew, or this node has no decision on the removal.
- `Store` — This node's store failed.

Implements:

```rust
impl Debug for RemoveError
impl Display for RemoveError
impl Error for RemoveError
impl From<MemberChangeError> for RemoveError
impl From<StoreError> for RemoveError
```

## struct `membership::StillVotes`

`src/store/membership.rs`

```rust
pub struct StillVotes;
```

The control plane did not remove the member: it votes on the order of commands.

Implements:

```rust
impl Debug for StillVotes
impl Display for StillVotes
impl Error for StillVotes
```

## struct `membership::Ticket`

`src/membership/ticket.rs`

```rust
pub struct Ticket {
    /* private fields */
}
```

What a member issues and a new node presents: where to reach the issuer, how to know it,
and the one-time secret.

The ticket pins the issuer's identity key by hash, so a node that holds one joins the Space
of the member that issued it and of no one else. It names the issuer's addresses, the Space's
relays, or both.

### `membership::Ticket::of`

```rust
pub fn of(issuer: &Member, relayed: Option<Relayed>, secret: TicketSecret) -> Option<Self>
```

The ticket `issuer` issues with `secret`, which reaches it at its addresses and through
`relayed`.

None when the issuer declares no address and `relayed` is none: a node that held the
ticket could never reach the issuer.

### `membership::Ticket::endpoint`

```rust
pub fn endpoint(&self) -> &EndpointId
```

What the issuer's end of a connection is addressed by.

### `membership::Ticket::addresses`

```rust
pub fn addresses(&self) -> &Addresses
```

Where the issuer can be dialed directly.

### `membership::Ticket::relayed`

```rust
pub fn relayed(&self) -> Option<&Relayed>
```

The Space's relays through which the issuer can be reached, and the pass for them; none
when the Space ran no relay as the ticket was issued.

### `membership::Ticket::secret`

```rust
pub fn secret(&self) -> &TicketSecret
```

The secret to present to the issuer.

### `membership::Ticket::names`

```rust
pub fn names(&self, key: &IdentityKey) -> bool
```

Whether `key` is the issuer's identity key, which the ticket pins by hash.

Implements:

```rust
impl Clone for Ticket
impl Debug for Ticket
impl Display for Ticket
impl FromStr for Ticket
impl Serialize for Ticket
```

## enum `membership::TicketRefused`

`src/store/membership.rs`

```rust
pub enum TicketRefused {
    Unknown,
    Expired,
    UsedByAnother,
}
```

Why a ticket could not be used.

- `Unknown` — No ticket was issued with this secret.
- `Expired` — The ticket's lifetime had passed when it was first used.
- `UsedByAnother` — Another node has used the ticket.

Implements:

```rust
impl Clone for TicketRefused
impl Copy for TicketRefused
impl Debug for TicketRefused
impl<'de> Deserialize<'de> for TicketRefused
impl Display for TicketRefused
impl Eq for TicketRefused
impl Error for TicketRefused
impl From<TicketRefused> for Refusal
impl PartialEq for TicketRefused
impl Serialize for TicketRefused
```

## struct `membership::TicketSecret`

`src/membership/ticket.rs`

```rust
pub struct TicketSecret(/* private field */);
```

The secret a ticket carries, which its holder presents to the issuer.

It is never written down by the issuer's store, which keeps only its hash, and nothing
prints it but the ticket's text form the owner passes on.

### `membership::TicketSecret::generate`

```rust
pub fn generate() -> Self
```

A new secret, from the process's cryptographically secure generator, seeded by the
system.

### `membership::TicketSecret::from_bytes`

```rust
pub fn from_bytes(bytes: [u8; 32]) -> Self
```

The secret these 32 bytes are.

### `membership::TicketSecret::as_bytes`

```rust
pub fn as_bytes(&self) -> &[u8; 32]
```

The secret's bytes.

### `membership::TicketSecret::hash`

```rust
pub fn hash(&self) -> ContentHash
```

The hash the issuer's store keeps of this secret.

Implements:

```rust
impl Clone for TicketSecret
impl Debug for TicketSecret
```

## enum `membership::VotersError`

`src/membership/voters.rs`

```rust
pub enum VotersError {
    NotMembers {
        names: Vec<enco_core::NodeName>,
        members: Vec<enco_core::NodeName>,
    },
    NotConnected {
        names: Vec<enco_core::NodeName>,
    },
    Even,
    TooManyWitnesses {
        witnesses: Vec<enco_core::NodeName>,
    },
    Control(enco_kernel::ControlError),
    Store(enco_kernel::StoreError),
}
```

Why who votes was not changed.

- `NotMembers` — Some of the names are no member's.
  - `names` — The names that are no member's, at least one.
  - `members` — The names the members have.
- `NotConnected` — Some of the named members are not connected with this node.
  - `names` — The members, at least one.
- `Even` — An even number of nodes was named.
- `TooManyWitnesses` — Half of the named nodes or more only vote.
  - `witnesses` — The named nodes that only vote, at least one.
- `Control` — This node has no decision of the control plane on it.
- `Store` — This node's store failed.

Implements:

```rust
impl Debug for VotersError
impl Display for VotersError
impl Error for VotersError
impl From<ControlError> for VotersError
impl From<StoreError> for VotersError
impl From<SubmitError> for VotersError
```

## type `membership::Answer`

`src/membership/applicant.rs`

```rust
pub type Answer = Result<std::sync::Arc<[enco_core::Member]>, Refusal>;
```

What the node is answered with: the Space's members, or why it cannot join.

# module `enco_host::memory`

`src/memory.rs`

The owner's memories: the control plane decides them, the store holds them, and a derived index
finds them.

The index never owns memory content, so deleting it loses nothing; it is rebuilt from the store.

- struct `memory::Memories` — same as `Memories`
- struct `memory::MemoryContextSource` — same as `MemoryContextSource`
- enum `memory::MemoryError` — same as `MemoryError`
- struct `memory::MemoryList` — same as `MemoryList`
- struct `memory::Recall` — same as `Recall`
- fn `memory::memory_tool_specs` — same as `memory_tool_specs`
- fn `memory::memory_tools` — same as `memory_tools`
- const `memory::TABLE_OWNER` — The owner of the `[memory]` table, which declares the endpoints that memory uses.

## const `memory::TABLE_OWNER`

`src/memory/settings.rs`

```rust
pub const TABLE_OWNER: enco_kernel::TableOwner = _;
```

The owner of the `[memory]` table, which declares the endpoints that memory uses.

The same parser supplies admission and runtime consumers.

# module `enco_host::secrets`

`src/secrets.rs`

This node's secrets store: the one owner that seals, opens and publishes secrets.

The store keeps sealed values alone; a value is plaintext only in the set the vault publishes
and where a reader hands it on.

- enum `secrets::MemberChangeError` — Why the Space's members were not changed: the change could not be prepared, or it was not decided.
- enum `secrets::SealError` — Why a value could not be sealed.
- struct `secrets::Vault` — This node's secrets store.
- enum `secrets::VaultError` — Why the vault did not open, or refused or failed a write.
- fn `secrets::ensure_key_pair` — The sealing key of the key pair kept at `path`, creating the pair when no file is there.

## enum `secrets::MemberChangeError`

`src/secrets/vault.rs`

```rust
pub enum MemberChangeError {
    Unopenable {
        name: enco_core::SecretName,
        reason: String,
    },
    Seal(super::SealError),
    Submit(enco_kernel::SubmitError),
}
```

Why the Space's members were not changed: the change could not be prepared, or it was not
decided.

- `Unopenable` — A Space secret does not open on this node, so its value cannot be sealed anew.
  - `name` — The secret's name.
  - `reason` — Why it did not open.
- `Seal` — The value could not be sealed.
- `Submit` — This node has no decision on the change, or its store failed.

Implements:

```rust
impl Debug for MemberChangeError
impl Display for MemberChangeError
impl Error for MemberChangeError
impl From<MemberChangeError> for Refusal
impl From<MemberChangeError> for RemoveError
impl From<SealError> for MemberChangeError
impl From<StoreError> for MemberChangeError
impl From<SubmitError> for MemberChangeError
```

## enum `secrets::SealError`

`src/secrets/sealing.rs`

```rust
pub enum SealError {
    Key {
        node: enco_core::NodeId,
        reason: &'static str,
    },
    Sealing(String),
}
```

Why a value could not be sealed.

- `Key` — A node's sealing key is not a key this store seals with.
  - `node` — Whose key it is.
  - `reason` — What is wrong with it.
- `Sealing` — Sealing to the keys failed.

Implements:

```rust
impl Debug for SealError
impl Display for SealError
impl Error for SealError
impl From<SealError> for MemberChangeError
impl From<SealError> for VaultError
```

## struct `secrets::Vault`

`src/secrets/vault.rs`

```rust
pub struct Vault {
    /* private fields */
}
```

This node's secrets store.

It seals a value when the owner sets it, keeps only sealed values in the store, and opens
every secret this node resolves into one set. It publishes the set again whenever the records
it was opened from have changed: after each of its own writes, and, while it follows the
store, after what other members wrote is applied here. Writes happen one at a time, each
from its check to its publication. A change of the Space's members takes a turn as well: it may
seal every value anew.

### `secrets::Vault::open`

```rust
pub async fn open(store: Arc<FullNodeStore>, key_file: &Path) -> Result<Self, VaultError>
```

Open the secrets store of `store`'s node, whose private key is kept at `key_file`, and
publish every secret it resolves.

Fails when the key file is missing, unreadable or of another key pair than the node's
member record names, and when the store cannot be read.

### `secrets::Vault::follow`

```rust
pub fn follow(self: Arc<Self>) -> Following
```

Publish again after every change the store applies to the control plane, until shutdown.

What another member set or removed, and a secret sealed anew as another member had the
members change, reach the set this way. A change that leaves this node's records as they
were publishes nothing.

### `secrets::Vault::set`

```rust
pub async fn set(&self, name: SecretName, value: SecretValue, scope: Scope) -> Result<SecretVersion, VaultError>
```

Give `name` the value `value`, kept in `scope`, and publish the set it is then part of;
returns the version the value has.

A Space secret is sealed to every full node and decided by the control plane, so it fails
while the control plane takes no command from this node; one of the node's own is sealed
to this node and written here. A Space secret is sealed again when the full nodes changed
before the control plane decided it. Refused when the name holds a value in the other
scope.

### `secrets::Vault::remove`

```rust
pub async fn remove(&self, name: SecretName, scope: Scope) -> Result<(), VaultError>
```

Remove the value of `name` kept in `scope`, and publish the set without it.

The name keeps counting its versions. Refused when it holds no value there.

Implements:

```rust
impl Secrets for Vault
```

## enum `secrets::VaultError`

`src/secrets/vault.rs`

```rust
pub enum VaultError {
    Key(crate::key_file::KeyError),
    HeldElsewhere {
        name: enco_core::SecretName,
        scope: enco_core::Scope,
    },
    NoSecret {
        name: enco_core::SecretName,
        scope: enco_core::Scope,
    },
    TooLarge {
        limit: usize,
    },
    Seal(super::SealError),
    Control(enco_kernel::ControlError),
    Store(enco_kernel::StoreError),
}
```

Why the vault did not open, or refused or failed a write.

- `Key` — This node's key file is missing, unreadable or not this node's.
- `HeldElsewhere` — The name already holds a value kept elsewhere; a name is kept in one place on a node.
  - `name` — The secret's name.
  - `scope` — Where its value is kept.
- `NoSecret` — The name holds no value to remove there.
  - `name` — The secret's name.
  - `scope` — Where the removal looked.
- `TooLarge` — The value is larger than a secret may be.
  - `limit` — The largest value, in bytes.
- `Seal` — The value could not be sealed.
- `Control` — This node has no decision of the control plane on the secret command.
- `Store` — This node's store failed.

Implements:

```rust
impl Debug for VaultError
impl Display for VaultError
impl Error for VaultError
impl From<ControlError> for VaultError
impl From<KeyError> for VaultError
impl From<SealError> for VaultError
impl From<StoreError> for VaultError
impl From<SubmitError> for VaultError
```

## fn `secrets::ensure_key_pair`

`src/secrets/keys.rs`

```rust
pub fn ensure_key_pair(path: &std::path::Path) -> Result<enco_core::SealingKey, crate::key_file::KeyError>
```

The sealing key of the key pair kept at `path`, creating the pair when no file is there.

The file is created as `key_file::ensure` creates one: a file already there is used as it
is and never replaced, so this can run again after a crash.

# module `enco_host::status`

`src/status.rs`

Enco's state as `self_status` and `enco status` report it, what in it needs attention, what
to do next, and the operational documents rendered from those facts.

- enum `status::Asked` — What came of asking another node for its report.
- struct `status::Attention` — One situation that needs attention, with the steps to take next.
- enum `status::AttentionKind` — The kind of situation, with only the facts that describe it.
- enum `status::CallStep` — A suggested tool call, named by the purpose it serves.
- struct `status::ControlPlaneView` — What the Space's control plane has decided, besides who the Space's nodes are.
- enum `status::Divergence` — One way in which what runs for a plugin differs from what is registered.
- enum `status::FixTarget` — What the Agent edits; each target is named by the facts that call for it.
- enum `status::GenerationFailure` — A recorded failure of a generation, attributed by what the generation introduced on this node.
- struct `status::Host` — The host that runs, which stays the same until it stops.
- struct `status::HostBuild` — The host's build: its release version and the commit it was built from.
- struct `status::Invocation` — A suggested call, serialized only where a document or JSON result is written.
- struct `status::KeptSecret` — A secret that holds a value, and who on this node reads it.
- struct `status::MemberStatus` — What every member's status says.
- struct `status::MissingSecret` — A secret this node reads and cannot open: no value of its name was open when the view was built.
- struct `status::Node` — This node: what every member's status says, and what runs here.
- struct `status::NodeOverview` — What a channel and the command line show of this node beside a Session.
- enum `status::OwnerAction` — Something only the owner can do; the Agent asks for it.
- enum `status::OwnerAt` — Where the owner reads what this node says to them alone, and so how a command is given there.
- struct `status::Report` — What a node says of itself to another node of its Space that asks.
- struct `status::RunsReport` — What a node says of what it runs: by which registration, and what does not run as registered.
- enum `status::Said` — What another node said of itself that needs attention there.
- enum `status::SecretUser` — What on this node reads a secret, by the configuration entry that names it.
- struct `status::Secrets` — The secrets this node keeps, and those it reads and cannot open.
- struct `status::SpaceView` — The Space as this node sees it now: its nodes and how this one stands with them, and what the control plane has decided.
- struct `status::Status` — The state of a full node now, as `self_status` and `enco status` report it.
- struct `status::StatusArguments` — The arguments of `self_status`, which takes none.
- struct `status::StatusBinder` — One-shot token that binds a `StatusTool` to the started kernel and its channels.
- enum `status::StatusError` — Why reading `Status` failed; each source keeps its own error code.
- struct `status::StatusTool` — The `self_status` tool handler, sharing `Status::read` with the CLI daemon.
- struct `status::StaysBehind` — That a node stays on the registration it has followed through while a later one is accepted.
- enum `status::Step` — One thing to do next: a tool call, a fix the Agent makes itself, or a request to the owner.
- struct `status::Steps` — The next steps for one situation or failure.
- enum `status::StopCause` — Why a plugin serves no calls.
- struct `status::SuggestedArguments` — The arguments of a suggested call: those of the tool, and the node to run it on.
- struct `status::Waiting` — Why an input accepted on this node does not reach its Session soon.
- struct `status::WitnessStatus` — A witness's state now: what every member's status says, for a witness does nothing else.
- fn `status::give_reports` — Give this node's report to each member that asks, until shutdown.
- fn `status::registration_document` — A registration as the Markdown document a tool result shows.
- fn `status::removal_document` — A removal as `enco node remove` shows it: what becomes of the node, and which secrets the owner is to replace because the node knows them.
- fn `status::self_status_spec` — same as `self_status_spec`
- const `status::REPORT_WAIT` — How long a status waits for another node's report.

## enum `status::Asked`

`src/status/report.rs`

```rust
pub enum Asked {
    Reported(Report),
    Unanswered,
}
```

What came of asking another node for its report.

- `Reported` — The node gave its report.
- `Unanswered` — The node gave no report this node reads within `REPORT_WAIT`, so what it runs is not
  known.

  It did not answer in time, it let go of the request, or the two were no longer
  connected when the request was sent.

Implements:

```rust
impl Clone for Asked
impl Debug for Asked
impl Eq for Asked
impl PartialEq for Asked
impl Serialize for Asked
```

## struct `status::Attention`

`src/status/situation.rs`

```rust
pub struct Attention<'a> {
    pub kind: AttentionKind<'a>,
    pub next: super::Steps,
}
```

One situation that needs attention, with the steps to take next.

- `kind` — What the situation is, with its facts; in JSON they sit beside `next`.
- `next` — What to do about it.

Implements:

```rust
impl<'a> Serialize for Attention<'a>
```

## enum `status::AttentionKind`

`src/status/situation.rs`

```rust
pub enum AttentionKind<'a> {
    New {
        path: enco_core::IntentPath,
    },
    Unregistered {
        path: enco_core::IntentPath,
        registration: enco_core::RegistrationRef,
    },
    Unbuilt {
        path: enco_core::IntentPath,
        registration: enco_core::RegistrationRef,
    },
    Removed {
        path: enco_core::IntentPath,
        registration: enco_core::RegistrationId,
        running: bool,
        factory: bool,
    },
    FileRemoved {
        path: enco_core::IntentPath,
        registration: enco_core::RegistrationRef,
    },
    RolledBack {
        path: enco_core::IntentPath,
        running: enco_core::PluginActivation,
        registered: enco_core::PluginActivation,
        cause: GenerationFailure<'a>,
        factory: Option<enco_core::ContentHash>,
    },
    Diverged {
        path: enco_core::IntentPath,
        divergence: Divergence<'a>,
        factory: Option<enco_core::ContentHash>,
    },
    Stopped {
        path: enco_core::IntentPath,
        cause: StopCause<'a>,
        factory: Option<enco_core::ContentHash>,
    },
    FactoryUnregistered {
        path: enco_core::IntentPath,
    },
    FactoryNotShipped {
        path: enco_core::IntentPath,
        registration: enco_core::RegistrationId,
        running: Option<enco_core::PluginActivation>,
    },
    AlignmentDeclined {
        declined: &'a enco_kernel::DeclinedAlignment,
    },
    ConfigurationDiverged {
        running: enco_core::RegistrationId,
        registered: enco_core::RegistrationId,
    },
    UnservedUse {
        usage: &'a enco_kernel::UnservedUse,
    },
    InvalidTable {
        error: &'a enco_kernel::SettingsError,
    },
    HomeBehind {
        path: enco_core::IntentPath,
        registration: enco_core::RegistrationRef,
        failed: &'a crate::development::FollowFailure,
    },
    Conflicted {
        path: enco_core::IntentPath,
        changed_by: &'a enco_kernel::ChangedBy,
    },
    Unusable {
        path: enco_core::IntentPath,
        error: &'a crate::development::EntryError,
    },
    PluginsUnreadable {
        error: &'a crate::development::EntryError,
    },
    ProfilesUnreadable {
        error: &'a crate::development::EntryError,
    },
    Behind {
        registration: enco_core::RegistrationId,
        latest: enco_core::RegistrationId,
        reason: &'a enco_kernel::RegistryError,
    },
    SafeMode,
    ControlPlaneUnavailable {
        unavailable: enco_kernel::Unavailable,
    },
    VoterIndispensable {
        node: &'a enco_core::NodeName,
        others: Vec<enco_core::NodeName>,
    },
    SchedulerStopped {
        reason: &'a str,
    },
    SecretMissing {
        secret: &'a super::MissingSecret,
    },
    SessionStopped {
        name: &'a str,
        reason: &'a str,
    },
    CopyStopped {
        root: &'a str,
        holder: &'a str,
        reason: &'a str,
    },
    InputsHeldUp {
        root: &'a str,
        holder: &'a str,
        held_up: &'a enco_kernel::HeldUp,
        holder_absent: bool,
    },
    CannotGoOn {
        root: &'a str,
        holder: &'a str,
        obstacle: &'a enco_core::HoldObstacle,
    },
    NodeAbsent {
        node: &'a enco_core::NodeName,
        only_votes: bool,
    },
    PortsUnbound {
        ports: &'a [u16],
    },
    RelayNotServed {
        url: &'a enco_core::RelayUrl,
        why: &'a crate::link::NotServed,
    },
    SecretsKnownToRemovedNode {
        removed: &'a enco_kernel::RemovedNode,
        name_taken: bool,
    },
    MisnamedNodes {
        entry: &'a enco_kernel::MisnamedNodes,
    },
    OtherNode {
        node: &'a enco_core::NodeName,
        says: Said<'a>,
    },
}
```

The kind of situation, with only the facts that describe it.

Fact templates receive only this value, so they cannot infer prose from the steps.

- `New` — A plugin directory, a file of standing instructions or a unit of the node's own intent
  in the home that no registration holds.
  - `path` — The plugin directory or the file.
- `Unregistered` — The home has unregistered changes to code, configuration, standing instructions or the
  node's own intent.
  - `path` — The configuration file, the plugin directory or the instructions file that changed.
  - `registration` — The latest registration of the path's scope, which the home is compared with.
- `Unbuilt` — Source changed, and only a build can tell whether its code did.
  - `path` — The plugin directory whose source changed.
  - `registration` — The latest registration, which the home is compared with.
- `Removed` — A registered plugin's directory was deleted from the home, and the deletion is not
  registered.
  - `path` — The deleted plugin directory.
  - `registration` — Registration that registered the deleted source.
  - `running` — Whether the plugin still serves calls.
  - `factory` — Whether the host has factory code for the plugin, which runs once the removal is
    registered.
- `FileRemoved` — A registered file, of standing instructions or of the node's own intent, was deleted
  from the home.

  The deletion is not registered, so the file's content stays registered.
  - `path` — The deleted file.
  - `registration` — Registration that registered the content.
- `RolledBack` — The registered code failed, and the plugin was rolled back to earlier code.
  - `path` — The plugin directory.
  - `running` — The earlier code that runs.
  - `registered` — The registered code, which failed.
  - `cause` — The failure, by what the failed generation introduced.
  - `factory` — This host's factory code for the plugin, absent when it ships none; factory code
    either side runs is this host's when it is this.
- `Diverged` — What runs for the plugin differs from what is registered in one respect.
  - `path` — The plugin directory.
  - `divergence` — How what runs differs.
  - `factory` — This host's factory code for the plugin, absent when it ships none.
- `Stopped` — The plugin serves no calls.
  - `path` — The plugin directory.
  - `cause` — Why it serves no calls.
  - `factory` — This host's factory code for the plugin, absent when it ships none.
- `FactoryUnregistered` — This host reserves the name and ships factory code for it, and no registration has
  chosen it, so nothing runs under the name.

  The next registration of the home carries it; a rejection of that registration names the
  cause.
  - `path` — The plugin directory, absent from the home.
- `FactoryNotShipped` — A registration made the plugin follow the host, and this host ships no factory code
  for it; only the owner changes that, by running a host that ships it.
  - `path` — The plugin directory.
  - `registration` — The registration that made it follow the host.
  - `running` — The code it keeps running; absent when nothing runs.
- `AlignmentDeclined` — Plugins keep running another host's factory code, because moving them to this host's
  would break what the running configuration uses.

  Every catch-up evaluates the move again.
  - `declined` — The plugins, by the names they run under, and why the move was declined.
- `ConfigurationDiverged` — The running `config.toml` is not the registered one, as after a rollback.
  - `running` — Registration of the configuration that runs.
  - `registered` — Registration of the configuration the latest registrations selected.
- `UnservedUse` — A configured use cannot be served, for a reason other than its plugin being unable to run.
  - `usage` — The use, the endpoint it names, and why it cannot be served.
- `InvalidTable` — A table of the running configuration that this host cannot interpret; what it configures
  stays stopped.
  - `error` — The table and what is wrong with it.
- `HomeBehind` — A unit in the home holds no unregistered change, and the latest registration's content
  could not be written to it.
  - `path` — The configuration file, plugin directory or instructions file.
  - `registration` — The latest registration accepted.
  - `failed` — Why its content could not be written here.
- `Conflicted` — A unit in the home holds unregistered changes, and another registration changed it since
  the home last followed it.
  - `path` — The configuration file, plugin directory or instructions file.
  - `changed_by` — Which registration last changed the unit, and who offered it.
- `Unusable` — A unit in the home cannot be used as it is: its entry cannot be read, or what it holds
  cannot be registered. So it cannot be compared with what is registered.
  - `path` — The configuration file, the plugin directory or the instructions file.
  - `error` — The file or directory that failed, and why.
- `PluginsUnreadable` — The `plugins` directory cannot be listed, so no plugin's home layer is known.
  - `error` — The file or directory that failed, and why.
- `ProfilesUnreadable` — The `profiles` directory cannot be listed, so the home layer of no profile's
  instructions is known.
  - `error` — Directory or entry that failed, and why.
- `Behind` — This node stays on an earlier registration than the latest, after a try to move to what
  it would run by the latest failed.

  What it would run could not be put together here, was not admitted, or could not be
  written. It runs what it ran, standing instructions included. The registered layer is the latest
  registration all the same, and the home is compared with that.
  - `registration` — The registration this node has followed through, by which it runs.
  - `latest` — The registration it could not move to: the latest accepted when it last tried.
  - `reason` — Why the node stays; in JSON, its message.
- `SafeMode` — The owner turned safe mode on: only recovery tools are offered, and plugins with factory
  code run it.
- `ControlPlaneUnavailable` — The control plane takes no command from this node.

  Creating or archiving a root Session, registering the shared intent, setting a Space
  secret, saving or changing a memory, having a node join, removing a member and changing who
  votes fail meanwhile. The Sessions here go on until the time this node was given is up.
  - `unavailable` — Why the control plane takes no command from this node.
- `VoterIndispensable` — While this voter is away nothing can be decided in the Space, though the others that vote
  are a majority: they do not reach one another without it.
  - `node` — The voter.
  - `others` — The others that vote.
- `SchedulerStopped` — The Scheduler stopped after a failure, and reminders are not delivered.
  - `reason` — The failure that stopped it.
- `SecretMissing` — This node reads a secret it cannot open; what reads it does not run, or fails its calls,
  until the owner sets it.
  - `secret` — The secret, and what reads it.
- `SessionStopped` — A Session stopped after a storage failure, and messages to it are rejected.
  - `name` — The Session's name.
  - `reason` — The storage failure that stopped it.
- `CopyStopped` — This node's copy of a tree another node holds stopped, so what the Sessions of the tree do
  from then on is not seen here.
  - `root` — The name of the tree's root.
  - `holder` — The node that holds the tree.
  - `reason` — Why the copy cannot advance.
- `InputsHeldUp` — Inputs for a tree another node holds were accepted here and have not reached that node.
  - `root` — The name of the tree's root.
  - `holder` — The node that holds the tree.
  - `held_up` — How many wait, and why.
  - `holder_absent` — Whether that node is absent, so another goes on with the tree if it stays so.
- `CannotGoOn` — The node that holds a tree is gone, and this one cannot go on with the tree though there is
  something to do in it.
  - `root` — The name of the tree's root.
  - `holder` — The node that holds the tree.
  - `obstacle` — What keeps this node from it.
- `NodeAbsent` — Another node that is meant to be there all the time is out of contact with the Space.
  - `node` — The node's name.
  - `only_votes` — Whether it only votes.
- `PortsUnbound` — This node's record declares UDP ports it does not listen on.

  It listens where its record declared when Enco started, so the other members cannot dial
  it at these until Enco restarts.
  - `ports` — The ports, in ascending order.
- `RelayNotServed` — This node's record declares a relay it does not serve, so the other members cannot use
  it.
  - `url` — Where the record says the relay listens.
  - `why` — Why this node does not serve it.
- `SecretsKnownToRemovedNode` — A node that was removed from the Space can still use values the Space holds, since it
  could open them when it was removed.

  It ends once the owner has set each secret anew or removed it.
  - `removed` — The removed node, with the secrets it knows; never without one.
  - `name_taken` — Whether a member has its name now, which is another node.
- `MisnamedNodes` — An entry of the registered `config.toml` names what is no full node of the Space, and is in
  effect on none of them.
  - `entry` — The entry's table, and those names in it.
- `OtherNode` — Another node of the Space said of itself, when this status asked it, something that
  needs attention there.
  - `node` — The node's name.
  - `says` — What it said.

Implements:

```rust
impl<'a> Serialize for AttentionKind<'a>
```

## enum `status::CallStep`

`src/status/next.rs`

```rust
pub enum CallStep {
    Review,
    Compare(crate::development::HistoryQuery),
    List(Option<enco_core::RegistrationRef>),
    Show(enco_core::RegistrationRef),
    Register,
    RegisterRemoval,
    CatchUp,
    Discard {
        registration: enco_core::RegistrationRef,
        paths: Vec<enco_core::IntentPath>,
    },
    KeepRunning {
        registration: enco_core::RegistrationId,
        path: enco_core::IntentPath,
    },
    Restore {
        registration: enco_core::RegistrationRef,
        paths: Vec<enco_core::IntentPath>,
    },
    Rewind(crate::development::RewindArguments),
    Overwrite {
        registration: enco_core::RegistrationRef,
        paths: Vec<enco_core::IntentPath>,
    },
    RecordName {
        name: enco_core::PluginName,
        to: enco_core::PluginName,
    },
    Rename {
        name: enco_core::PluginName,
        to: enco_core::PluginName,
    },
    TakeOver {
        name: enco_core::PluginName,
    },
    Recheck,
    NodeStatus {
        node: enco_core::NodeName,
    },
}
```

A suggested tool call, named by the purpose it serves.

Each purpose describes exactly one effect, and carries the facts its call is written from.
In JSON, `call` names the purpose, beside the `tool`, `arguments` and `agent_supplies` of
`invocation`.

- `Review` — Read the unregistered changes before registering them: the home against what is
  registered.
- `Compare` — Compare two versions, such as the running configuration and the registered one.
- `List` — List registrations, newest first; with a registration, only those older than it.
- `Show` — Show one registration in full, with its diff from the registration before it in its
  scope.
- `Register` — Register every change in the home as one registration.
- `RegisterRemoval` — Register the home after a registered plugin directory or file was deleted, so the
  deletion takes effect.
- `CatchUp` — Have this node try again to move to the latest registration: an apply that finds nothing
  to register does only that.
- `Discard` — Return paths to the latest registration of their scope, dropping unregistered changes.
  - `registration` — The latest registration of the paths' scope.
  - `paths` — The paths whose unregistered changes are dropped.
- `KeepRunning` — Return a path to the registration whose code or configuration runs.
  - `registration` — The registration whose code or configuration runs.
  - `path` — The configuration file or plugin directory returned to what runs.
- `Restore` — Bring deleted plugin directories or files back from a registration that holds them.
  - `registration` — A registration of the scope that holds the deleted paths.
  - `paths` — The deleted plugin directories or files brought back.
- `Rewind` — Write an earlier registration's versions back into the home.
- `Overwrite` — Return paths to a chosen registration, overwriting their unregistered changes.
  - `registration` — The registration whose versions replace the unregistered changes.
  - `paths` — Every path the rewind writes back.
- `RecordName` — Rename the plugin to the name it runs under, so the registered name matches it.
  - `name` — The registered name.
  - `to` — The name the plugin runs under.
- `Rename` — Rename a plugin wherever it is named, and register that.
  - `name` — The plugin's current name.
  - `to` — The new name.
- `TakeOver` — Take this host's source for a plugin into the home, so a registration of the directory
  takes the plugin over from factory code.
  - `name` — The plugin whose source to take.
- `Recheck` — Read the status again, to see the state after a change.
- `NodeStatus` — Read the status of another node, which lists what to do there.
  - `node` — The node whose status to read.

### `status::CallStep::invocation`

`src/status/next/invocation.rs`

```rust
pub fn invocation(&self, node: Option<&NodeName>) -> Invocation
```

The tool call for this step; `agent_supplies` names the arguments the Agent writes itself.

The step is for this node, which `node` names when the Agent is on another.

Implements:

```rust
impl Clone for CallStep
impl Debug for CallStep
impl Eq for CallStep
impl From<CallStep> for Step
impl PartialEq for CallStep
impl Serialize for CallStep
```

## struct `status::ControlPlaneView`

`src/status/member.rs`

```rust
pub struct ControlPlaneView {
    pub space: u32,
    pub registration: Option<enco_core::RegistrationId>,
    pub removed: Vec<enco_kernel::RemovedNode>,
}
```

What the Space's control plane has decided, besides who the Space's nodes are.

- `space` — The Space's version.
- `registration` — The latest registration accepted; none before the first.
- `removed` — The nodes that were removed from the Space, in node-identity order.

Implements:

```rust
impl Clone for ControlPlaneView
impl Debug for ControlPlaneView
impl Eq for ControlPlaneView
impl PartialEq for ControlPlaneView
impl Serialize for ControlPlaneView
```

## enum `status::Divergence`

`src/status/situation.rs`

```rust
pub enum Divergence<'a> {
    Name {
        running: &'a enco_core::PluginName,
        registered: &'a enco_core::PluginName,
        registration: enco_core::RegistrationId,
    },
    Code {
        running: enco_core::PluginActivation,
        registered: enco_core::PluginActivation,
    },
    Settings {
        running: enco_core::PluginActivation,
        registered: enco_core::PluginActivation,
    },
    Unregistered {
        running: enco_core::PluginActivation,
        removed_by: enco_core::RegistrationId,
    },
}
```

One way in which what runs for a plugin differs from what is registered.

- `Name` — The plugin runs under a name from an earlier registration.
  - `running` — The name it runs under.
  - `registered` — The registered name.
  - `registration` — Registration that gave the registered name.
- `Code` — The plugin runs code other than the registered code, which is not marked failed.
  - `running` — The code that runs.
  - `registered` — The registered code.
- `Settings` — The plugin runs settings other than the registered settings, which are not marked failed.
  - `running` — The code that runs.
  - `registered` — The registered code.
- `Unregistered` — A registration removed the plugin, but mechanical recovery, such as an owner rollback,
  runs it again.
  - `running` — The code that runs.
  - `removed_by` — Registration that removed the plugin.

Implements:

```rust
impl<'a> Serialize for Divergence<'a>
```

## enum `status::FixTarget`

`src/status/next.rs`

```rust
pub enum FixTarget {
    Source {
        name: enco_core::PluginName,
    },
    PluginSettings {
        name: enco_core::PluginName,
    },
    SourceOrSettings {
        name: enco_core::PluginName,
    },
    Tool {
        name: String,
        plugins: Vec<enco_core::PluginName>,
    },
    Endpoint {
        name: String,
    },
    Table {
        scope: enco_core::Scope,
        name: String,
    },
    Environment,
    Entry {
        path: std::path::PathBuf,
    },
    ProfileInstructions {
        profile: enco_core::ProfileName,
    },
    Name {
        name: enco_core::PluginName,
    },
    RecoveryTools,
    IgnoredEntries,
    RemoveDirectory {
        path: enco_core::IntentPath,
    },
    SeparateNames {
        path: enco_core::IntentPath,
    },
}
```

What the Agent edits; each target is named by the facts that call for it.

- `Source` — The plugin's source in `plugins/<name>`.
  - `name` — Plugin whose source needs fixing.
- `PluginSettings` — The plugin's `[plugin.<name>]` table in `config.toml`.
  - `name` — Plugin whose settings need fixing.
- `SourceOrSettings` — The plugin's source or its `[plugin.<name>]` table, whichever a failure of the two
  together comes from.
  - `name` — Plugin whose source and settings failed together.
- `Tool` — The source or the settings of plugins that export the same tool, so that only one of them
  does.
  - `name` — The tool's name.
  - `plugins` — Every plugin that exports it, in name order.
- `Endpoint` — The `[endpoint.<name>]` table in `config.toml`.
  - `name` — The endpoint's name.
- `Table` — A table of a configuration file, such as `[memory]` or `[endpoint.chat]`.
  - `scope` — Whose configuration it is in: `config.toml`, or the node's own `node/config.toml`.
  - `name` — Table name without brackets, such as `memory` or `endpoint.chat`.
- `Environment` — The variables registered for the processes Enco starts.

  They are `[env]` in `config.toml` for every node, or in `node/config.toml` for this node
  alone, whose entries win.
- `Entry` — A file or directory in the home that cannot be used as it is.
  - `path` — Path of the file or directory.
- `ProfileInstructions` — The instructions file of a profile the configuration lacks: the file goes, or the
  profile's table is added to `config.toml`.
  - `profile` — The profile the file is for.
- `Name` — A requested plugin name that cannot be used, to replace with another.
  - `name` — The name that cannot be used.
- `RecoveryTools` — A repair made with the recovery tools, the only tools offered in safe mode.
- `IgnoredEntries` — Ignored entries, listed by the refused rewind, that must move out of the paths it writes.
- `RemoveDirectory` — A plugin directory to delete from the home.
  - `path` — The directory to delete.
- `SeparateNames` — A plugin that has the name of a removed one; it needs another name before a rewind can
  write the removed one back.
  - `path` — The directory of the plugin that has the name now.

Implements:

```rust
impl Clone for FixTarget
impl Debug for FixTarget
impl Eq for FixTarget
impl PartialEq for FixTarget
impl Serialize for FixTarget
```

## enum `status::GenerationFailure`

`src/status/situation.rs`

```rust
pub enum GenerationFailure<'a> {
    Code {
        failure: &'a enco_core::Failure,
    },
    Settings {
        failure: &'a enco_core::Failure,
    },
    CodeAndSettings {
        failure: &'a enco_core::Failure,
        code: enco_core::RegistrationId,
    },
    Factory {
        failure: &'a enco_core::Failure,
    },
}
```

A recorded failure of a generation, attributed by what the generation introduced on this
node.

- `Code` — The generation introduced code from a plugin directory.
  - `failure` — The failure recorded for the generation.
- `Settings` — The generation introduced new settings for code that runs without them: the bytes that
  run instead of it, or the host's factory code.
  - `failure` — The failure recorded for the generation.
- `CodeAndSettings` — The generation introduced new settings for the plugin's registered code, which is not
  what runs instead of it.

  Other code runs, or none, so the code and the settings failed together, and either may
  be at fault.
  - `failure` — The failure recorded for the generation.
  - `code` — The registration that registered the code.
- `Factory` — The generation runs this host's factory code, which only a change of host changes.

  It includes the same settings failing on this host's code after running on another's.
  - `failure` — The failure recorded for the generation.

### `status::GenerationFailure::failure`

```rust
pub fn failure(&self) -> &Failure
```

The failure recorded for the generation.

Implements:

```rust
impl<'a> Serialize for GenerationFailure<'a>
```

## struct `status::Host`

`src/status/member.rs`

```rust
pub struct Host {
    pub build: super::HostBuild,
    pub home: std::path::PathBuf,
    pub machine: enco_core::Machine,
}
```

The host that runs, which stays the same until it stops.

- `build` — The build running; in JSON its fields sit directly beside the others.
- `home` — The Enco home directory it runs from.
- `machine` — The machine it runs on.

Implements:

```rust
impl Clone for Host
impl Debug for Host
impl Serialize for Host
```

## struct `status::HostBuild`

`src/status.rs`

```rust
pub struct HostBuild {
    pub version: String,
    pub revision: String,
}
```

The host's build: its release version and the commit it was built from.

- `version` — Release version of the host, such as `0.1.0`.
- `revision` — Git commit the host was built from; a build with uncommitted edits shows the same commit.

Implements:

```rust
impl Clone for HostBuild
impl Debug for HostBuild
impl Serialize for HostBuild
```

## struct `status::Invocation`

`src/status/next/invocation.rs`

```rust
pub struct Invocation {
    pub tool: &'static str,
    pub arguments: SuggestedArguments,
    pub agent_supplies: Vec<&'static str>,
}
```

A suggested call, serialized only where a document or JSON result is written.

- `tool` — The name of the tool to call.
- `arguments` — The arguments to call it with.
- `agent_supplies` — Arguments the Agent writes itself, such as `reason`; the suggestion holds placeholders.

Implements:

```rust
impl Clone for Invocation
impl Debug for Invocation
impl Serialize for Invocation
```

## struct `status::KeptSecret`

`src/status/secrets.rs`

```rust
pub struct KeptSecret {
    pub secret: enco_kernel::ListedSecret,
    pub readers: Vec<SecretUser>,
}
```

A secret that holds a value, and who on this node reads it.

- `secret` — Where it is kept, its version, who can open it and how it stands here; in JSON these sit
  beside `readers`.
- `readers` — What on this node reads it, in order; empty when nothing does.

Implements:

```rust
impl Serialize for KeptSecret
```

## struct `status::MemberStatus`

`src/status/member.rs`

```rust
pub struct MemberStatus {
    pub host: Host,
    pub space: SpaceView,
    pub reports: std::collections::BTreeMap<enco_core::NodeId, super::report::Asked>,
}
```

What every member's status says.

- `host` — The host that runs; in JSON its fields sit directly beside the others.
- `space` — The Space as this node sees it; in JSON its fields sit directly beside the others.
- `reports` — What each member this node is connected with said of itself when it was asked.

  The members asked are exactly those that `space` shows as connected.

Implements:

```rust
impl Debug for MemberStatus
impl Serialize for MemberStatus
```

## struct `status::MissingSecret`

`src/status/secrets.rs`

```rust
pub struct MissingSecret {
    pub name: enco_core::SecretName,
    pub readers: Vec<SecretUser>,
}
```

A secret this node reads and cannot open: no value of its name was open when the view was
built.

What reads it does not run, or fails its calls, until the owner sets it.

- `name` — The secret's name.
- `readers` — What on this node reads it, in order; never empty.

Implements:

```rust
impl Serialize for MissingSecret
```

## struct `status::Node`

`src/status.rs`

```rust
pub struct Node {
    pub member: MemberStatus,
    pub execution: enco_kernel::Status,
    pub background_commands: Vec<crate::OngoingBackgroundCommand>,
    pub channels: Vec<crate::channel::ChannelStatus>,
    pub secrets: Secrets,
    pub environment: Vec<enco_core::Variable>,
}
```

This node: what every member's status says, and what runs here.

- `member` — This host, the Space as this node sees it, and what the other members said of themselves; in
  JSON its fields sit directly in `node`.
- `execution` — Execution state from the kernel, such as safe mode, Sessions and the Scheduler; in JSON
  its fields sit directly in `node`.
- `background_commands` — The commands in the background that have not ended yet, in the order they were started.

  They are those that run here, and those on other nodes that this one has not heard the end
  of.
- `channels` — Configured channels, such as Telegram, with their health and recent delivery failures.
- `secrets` — The secrets this node keeps and reads; never their values.
- `environment` — The variables registered for the processes Enco starts, each as a process is given it,
  in name order; never a secret's value.

Implements:

```rust
impl Serialize for Node
```

## struct `status::NodeOverview`

`src/status.rs`

```rust
pub struct NodeOverview {
    /* private fields */
}
```

What a channel and the command line show of this node beside a Session.

In a private conversation, `/status` shows the node in a few lines: its build, then each
situation in what it executes and in whether the control plane takes its commands. No other node
is asked, so the lines say nothing of what the others run.

Everywhere it says where a Session is that another node holds, which of its commands go on in the
background, and why an input or a halt waits here. To the owner it also says which Sessions this
node can take over, and what came of that.

### `status::NodeOverview::waiting`

`src/status/render/overview.rs`

```rust
pub async fn waiting(&self, session: SessionId, owner: Option<OwnerAt>) -> Result<Option<Waiting>, KernelError>
```

Why an input for `session` accepted here now does not reach it soon, for whoever sent it.

None when it does: this node holds the Session and may write to it, or is connected with the
node that does, or goes on with it now in place of one that is gone.

`owner` is where the owner reads this; none when others read it too, who are not told how to
have a Session taken over.

### `status::NodeOverview::why_halt_waits`

`src/status/render/overview.rs`

```rust
pub async fn why_halt_waits(&self, session: SessionId, halted: &Place<Halted>, owner: Option<OwnerAt>) -> Result<Option<String>, KernelError>
```

Why the owner's halt of `session`, which came to `halted` here, has not taken effect yet,
for whoever asked for it; none when it has.

`owner` is as `Self::waiting` takes it.

### `status::NodeOverview::cancel_unanswered`

`src/status/render/overview.rs`

```rust
pub async fn cancel_unanswered(&self, session: SessionId, holder: &Holder, owner: Option<OwnerAt>) -> Result<String, KernelError>
```

That the Run of `session` may go on, for whoever asked to cancel it: `holder`, which holds
the Session, gave no answer.

`owner` is as `Self::waiting` takes it.

### `status::NodeOverview::takeover_candidates`

`src/status/render/takeover.rs`

```rust
pub fn takeover_candidates(&self, holders: &[HolderOutOfReach], owner: OwnerAt) -> String
```

The trees this node can take over from `holders`, and how the owner has it take one over
from where they read this, or why it can take over none now.

### `status::NodeOverview::takeover`

`src/status/render/takeover.rs`

```rust
pub fn takeover(&self, root: &SessionName, came_to: &Takeover) -> String
```

What came of the owner's request that this node take over the tree of `root`.

### `status::NodeOverview::new`

```rust
pub fn new(build: HostBuild, kernel: Arc<Kernel>, store: Arc<FullNodeStore>, background: Arc<BackgroundCommands>) -> Self
```

The overview of the host built as `build`, where `kernel` runs over `store` and `background`
has the commands that go on.

Implements:

```rust
impl Clone for NodeOverview
```

## enum `status::OwnerAction`

`src/status/next.rs`

```rust
pub enum OwnerAction {
    Restart,
    RepairRegistered,
    SetRelay {
        url: enco_core::RelayUrl,
    },
    DisableSafeMode,
    FactoryCode {
        name: enco_core::PluginName,
    },
    ShipFactoryCode {
        name: enco_core::PluginName,
    },
    Secret {
        name: enco_core::SecretName,
    },
    ReplaceSecrets {
        names: Vec<enco_core::SecretName>,
    },
    Toolchain {
        name: enco_core::PluginName,
    },
    HostFault,
    Reconnect {
        node: enco_core::NodeName,
    },
    ReconnectEnough {
        nodes: Vec<enco_core::NodeName>,
    },
    SameSpaceVersion {
        node: enco_core::NodeName,
    },
    MakeReachable {
        nodes: Vec<enco_core::NodeName>,
    },
    BringBack {
        node: enco_core::NodeName,
    },
    TakeOverElsewhere {
        root: enco_core::SessionName,
    },
    RestartNode {
        node: enco_core::NodeName,
    },
    NodeStatus {
        node: enco_core::NodeName,
    },
}
```

Something only the owner can do; the Agent asks for it.

- `Restart` — Restart Enco; the Agent cannot restart the process it runs in.
- `RepairRegistered` — Repair what is registered, for a node that does not start on it.

  The fix may be registered on any node where Enco starts. A node that has run before takes
  it up only with the host it last ran on, since a host has to read what the node runs
  before it follows anything.
- `SetRelay` — Declare this node's relay again with `enco node set --relay`, which issues a certificate
  of the relay's key; only the owner changes this node's record.
  - `url` — Where the relay runs.
- `DisableSafeMode` — Turn safe mode off with `enco safe-mode off`.
- `FactoryCode` — Run a host whose factory code for a plugin works; only the owner changes the host.
  - `name` — Plugin whose factory code is at fault.
- `ShipFactoryCode` — Run a host that ships factory code for a plugin registered to follow the host; only the
  owner changes the host.
  - `name` — Plugin this host ships no factory code for.
- `Secret` — Set a secret's value with `enco secret set`; only the owner holds secret values.
  - `name` — The secret to set.
- `ReplaceSecrets` — Replace the values of secrets at the services they are for, then set each anew with
  `enco secret set`; only the owner holds secret values.
  - `names` — The secrets whose values to replace, in name order.
- `Toolchain` — Install the Rust toolchain a plugin's build needs on the machine Enco runs on.
  - `name` — Plugin whose build needs it.
- `HostFault` — Look into a failure of the host itself, which the Agent cannot repair.
- `Reconnect` — Bring this node back into contact with another node; the status lists how the link stands
  with it.
  - `node` — The node to reconnect with.
- `ReconnectEnough` — Bring this node back into contact with enough of several nodes that it misses.
  - `nodes` — The nodes it misses.
- `SameSpaceVersion` — Run Enco builds of one Space version on this node and another one, which now speak different
  ones and do not connect.
  - `node` — The node to agree on a version with.
- `MakeReachable` — Declare an address or a relay on one of these nodes, so that they reach one another.
  - `nodes` — The nodes, any one of which will do.
- `BringBack` — Bring another node, which every node misses, back into contact with the Space.
  - `node` — The node that is away, which only its owner can look at.
- `TakeOverElsewhere` — Take a tree over on a node that can go on with it, which this one cannot.
  - `root` — The tree's root.
- `RestartNode` — Restart Enco on another node, where the control plane has stopped.
  - `node` — The node to restart Enco on.
- `NodeStatus` — Read the status on another node, which lists what to do there.
  - `node` — The node to read the status on.

Implements:

```rust
impl Clone for OwnerAction
impl Debug for OwnerAction
impl Eq for OwnerAction
impl PartialEq for OwnerAction
impl Serialize for OwnerAction
```

## enum `status::OwnerAt`

`src/status/render/overview.rs`

```rust
pub enum OwnerAt {
    CommandLine,
    PrivateConversation,
}
```

Where the owner reads what this node says to them alone, and so how a command is given there.

- `CommandLine` — Where they run `enco` on this node.
- `PrivateConversation` — A conversation with one of this node's channels, where a command starts with `/`.

Implements:

```rust
impl Clone for OwnerAt
impl Copy for OwnerAt
impl Debug for OwnerAt
impl Eq for OwnerAt
impl PartialEq for OwnerAt
```

## struct `status::Report`

`src/status/report.rs`

```rust
pub struct Report {
    pub machine: enco_core::Machine,
    pub control_plane_stopped: Option<String>,
    pub runs: Option<RunsReport>,
}
```

What a node says of itself to another node of its Space that asks.

The sentences are in the words of the node's own status, where "this node" and "this host"
are the node that gave the report.

- `machine` — The machine the node runs on.
- `control_plane_stopped` — Why the node's replica of the control plane stopped; none while it runs.

  A stopped replica applies nothing more until Enco restarts on the node, so the node
  learns of no later registration or memory.
- `runs` — What the node runs; none on a witness, which runs nothing that is registered.

Implements:

```rust
impl Clone for Report
impl Debug for Report
impl<'de> Deserialize<'de> for Report
impl Eq for Report
impl PartialEq for Report
impl Serialize for Report
```

## struct `status::RunsReport`

`src/status/report.rs`

```rust
pub struct RunsReport {
    pub followed: enco_core::RegistrationId,
    pub behind: Option<StaysBehind>,
    pub not_as_registered: Vec<String>,
}
```

What a node says of what it runs: by which registration, and what does not run as registered.

- `followed` — The registration the node has followed through, by which it runs.
- `behind` — That the node stays on `followed` after a try to move on failed; none otherwise.
- `not_as_registered` — Every other situation of what the node runs, each as the line the node's own status
  shows for it.

  They are a plugin that is rolled back, stopped or otherwise not run as registered,
  plugins kept on another host's factory code, a configuration that runs in place of the
  registered one, a table or a use the node's host cannot serve, and a secret the node
  reads and cannot open. The home, Sessions and channels of the node are not among them.

Implements:

```rust
impl Clone for RunsReport
impl Debug for RunsReport
impl<'de> Deserialize<'de> for RunsReport
impl Eq for RunsReport
impl PartialEq for RunsReport
impl Serialize for RunsReport
```

## enum `status::Said`

`src/status/situation.rs`

```rust
pub enum Said<'a> {
    ControlPlaneStopped {
        reason: &'a str,
    },
    Behind {
        registration: enco_core::RegistrationId,
        latest: enco_core::RegistrationId,
        reason: &'a str,
    },
    NotAsRegistered {
        lines: &'a [String],
    },
}
```

What another node said of itself that needs attention there.

Its sentences are that node's own, where "this node" and "this host" are the node that
said them.

- `ControlPlaneStopped` — Its replica of the control plane stopped: it applies nothing more, later registrations and
  memories included, until Enco restarts there.
  - `reason` — Why it stopped, as that node gives it.
- `Behind` — It stays on an earlier registration after a try to move on failed.
  - `registration` — The registration it has followed through, by which it runs.
  - `latest` — The registration it could not move to: the latest accepted when it last tried.
  - `reason` — Why it could not, in its own words.
- `NotAsRegistered` — Not everything runs there as registered.
  - `lines` — The lines of that node's own status that say what does not.

Implements:

```rust
impl<'a> Serialize for Said<'a>
```

## enum `status::SecretUser`

`src/status/secrets.rs`

```rust
pub enum SecretUser {
    Plugin(enco_core::PluginName),
    Endpoint(String),
    Channel(String),
    Variable(enco_core::VariableName),
}
```

What on this node reads a secret, by the configuration entry that names it.

Readers order by kind in the order written here, then by name.

- `Plugin` — A plugin that runs or would run here, whose `[plugin.<name>]` settings map a fixed
  credential to the secret.
- `Endpoint` — An endpoint in effect on this node, whose `secret` names it.
- `Channel` — A channel account that may be on this node, whose `secrets` map a credential to it.
- `Variable` — A variable registered under `[env]` that names it; the processes Enco starts are given
  its value.

Implements:

```rust
impl Clone for SecretUser
impl Debug for SecretUser
impl Eq for SecretUser
impl Ord for SecretUser
impl PartialEq for SecretUser
impl PartialOrd for SecretUser
impl Serialize for SecretUser
```

## struct `status::Secrets`

`src/status/secrets.rs`

```rust
pub struct Secrets {
    pub kept: Vec<KeptSecret>,
    pub missing: Vec<MissingSecret>,
}
```

The secrets this node keeps, and those it reads and cannot open.

- `kept` — Each secret that holds a value, with how it stands here and who on this node reads it,
  in name order.
- `missing` — Each secret this node reads and cannot open, with who reads it, in name order.

### `status::Secrets::document`

`src/status/render/secrets.rs`

```rust
pub fn document(&self) -> String
```

The secrets as a Markdown table, or a sentence when there are none.

### `status::Secrets::read`

```rust
pub fn read(view: &View) -> Self
```

The secrets `view` was built with, and who on this node reads each by `view`'s
configuration; a secret is missing when it was not open as `view` was built.

Implements:

```rust
impl Serialize for Secrets
```

## struct `status::SpaceView`

`src/status/member.rs`

```rust
pub struct SpaceView {
    pub this_node: enco_core::NodeId,
    pub members: Vec<enco_core::Member>,
    pub voters: std::collections::BTreeSet<enco_core::NodeId>,
    pub voters_changing: bool,
    pub control_plane: ControlPlaneView,
    pub contact: enco_kernel::Contact,
    pub links: std::collections::BTreeMap<enco_core::NodeId, crate::link::LinkState>,
    pub relays: std::collections::BTreeMap<enco_core::NodeId, crate::link::RelayState>,
    pub unserved: crate::link::Unserved,
    /* private fields */
}
```

The Space as this node sees it now: its nodes and how this one stands with them, and what the
control plane has decided.

The nodes are as the newest records this node has seen have them, which its link goes by. A node
that missed some of the log may have them from another member before it has applied as much.

- `this_node` — This node's identity.
- `members` — The Space's members, in node-identity order.
- `voters` — The members that are to vote on what the control plane decides, as the owner named them.
- `voters_changing` — Whether the change to these voters is still under way: until it is complete, those that
  voted before are needed as well.
- `control_plane` — What the control plane has decided besides, as this node has applied it.
- `contact` — Which nodes are in contact with the control plane, as this node can tell.
- `links` — How this node's link stands with each other member it knows.
- `relays` — How this node stands with the relay each member's record declares, by the member that
  runs it.
- `unserved` — What this node's record declares that it does not serve now; absent in JSON when it
  serves everything.

### `status::SpaceView::read`

```rust
pub async fn read(space: &SpaceStore) -> Result<Self, StoreError>
```

What the node of `space` sees now.

### `status::SpaceView::unavailable`

```rust
pub fn unavailable(&self) -> Option<&Unavailable>
```

Why the control plane takes no command from this node now, when it does not.

Read from the same records against `links`, so it agrees with how each node is listed.

### `status::SpaceView::document`

`src/status/render/link.rs`

```rust
pub fn document(&self, timezone: Tz) -> String
```

One line per member, in node-identity order, as `enco node list` shows them, with times in
`timezone`.

Implements:

```rust
impl Clone for SpaceView
impl Debug for SpaceView
impl Eq for SpaceView
impl PartialEq for SpaceView
impl Serialize for SpaceView
```

## struct `status::Status`

`src/status.rs`

```rust
pub struct Status {
    pub development: crate::development::DevelopmentStatus,
    pub node: Node,
}
```

The state of a full node now, as `self_status` and `enco status` report it.

`Status::read` assembles this value, for the tool and the CLI alike. In JSON, the
development facts sit at the top level, beside `node` and the derived `needs_attention`.

- `development` — The three layers of every plugin, of `config.toml` and of each file of standing
  instructions, and recent registrations.

  A unit of the node's own intent has two layers: what is registered is what is read.
- `node` — This node: what every member's status says, and what runs here.

### `status::Status::document`

`src/status/render/status.rs`

```rust
pub fn document(&self, node: Option<&NodeName>) -> String
```

The status as the Markdown document `self_status` shows.

`node` names this node when whoever reads it is on another.

### `status::Status::read`

```rust
pub async fn read(host: &Host, development: &Development, kernel: &Kernel, store: &FullNodeStore, background: &BackgroundCommands, channels: Option<&ChannelSupervisor>) -> Result<Self, StatusError>
```

Read this node's complete state, and what each connected node says of itself.

The relays are how this node stands with each relay the members' records declare, and
what of its own record it does not serve.

Every connected node is asked first, and each has `REPORT_WAIT` to answer. Without
`channels` the status lists none.

### `status::Status::attention`

```rust
pub fn attention(&self) -> Vec<Attention<'_>>
```

Every situation that needs attention now, each with its next steps.

Situations are derived from the complete value, never cached or appended by callers.

Implements:

```rust
impl Serialize for Status
```

## struct `status::StatusArguments`

`src/status/tool.rs`

```rust
pub struct StatusArguments {
}
```

The arguments of `self_status`, which takes none.

Implements:

```rust
impl Clone for StatusArguments
impl Debug for StatusArguments
impl Eq for StatusArguments
impl PartialEq for StatusArguments
impl Serialize for StatusArguments
```

## struct `status::StatusBinder`

`src/status/tool.rs`

```rust
pub struct StatusBinder(/* private field */);
```

One-shot token that binds a `StatusTool` to the started kernel and its channels.

### `status::StatusBinder::bind`

```rust
pub fn bind(self, kernel: &Arc<Kernel>, channels: &Arc<ChannelSupervisor>)
```

Connect the tool to the started `kernel` and to the `channels` that run on it.

## enum `status::StatusError`

`src/status.rs`

```rust
pub enum StatusError {
    Development(Box<crate::development::Failed>),
    Kernel(enco_kernel::KernelError),
}
```

Why reading `Status` failed; each source keeps its own error code.

- `Development` — Reading the home or the registry failed.
- `Kernel` — Reading the kernel's execution facts or a channel's state failed.

### `status::StatusError::code`

```rust
pub fn code(&self) -> &'static str
```

Stable error code for tool and protocol responses.

Implements:

```rust
impl Debug for StatusError
impl Display for StatusError
impl Error for StatusError
impl From<Box<Failed>> for StatusError
impl From<KernelError> for StatusError
```

## struct `status::StatusTool`

`src/status/tool.rs`

```rust
pub struct StatusTool {
    /* private fields */
}
```

The `self_status` tool handler, sharing `Status::read` with the CLI daemon.

### `status::StatusTool::new`

```rust
pub fn new(host: Host, development: Arc<Development>, store: Arc<FullNodeStore>, background: Arc<BackgroundCommands>) -> (Arc<Self>, StatusBinder)
```

Construct the tool handler before the kernel starts, returning its one-shot binder.

Implements:

```rust
impl Tool for StatusTool
```

## struct `status::StaysBehind`

`src/status/report.rs`

```rust
pub struct StaysBehind {
    pub latest: enco_core::RegistrationId,
    pub reason: String,
}
```

That a node stays on the registration it has followed through while a later one is
accepted.

- `latest` — The registration the node could not move to: the latest accepted when it last tried.
- `reason` — Why it could not, as the node's status says it.

Implements:

```rust
impl Clone for StaysBehind
impl Debug for StaysBehind
impl<'de> Deserialize<'de> for StaysBehind
impl Eq for StaysBehind
impl PartialEq for StaysBehind
impl Serialize for StaysBehind
```

## enum `status::Step`

`src/status/next.rs`

```rust
pub enum Step {
    Call(CallStep),
    Fix(FixTarget),
    AskOwner(OwnerAction),
}
```

One thing to do next: a tool call, a fix the Agent makes itself, or a request to the owner.

The purpose of each action is decided with the situation, never inferred by the renderer.

- `Call` — A tool call, with the arguments to pass.
- `Fix` — Something the Agent fixes itself, such as a file in the home.
- `AskOwner` — Something only the owner can do; the Agent asks for it.

Implements:

```rust
impl Clone for Step
impl Debug for Step
impl Eq for Step
impl From<CallStep> for Step
impl PartialEq for Step
impl Serialize for Step
```

## struct `status::Steps`

`src/status/next.rs`

```rust
pub struct Steps {
    pub first: Vec<Step>,
    pub alternative: Option<Vec<Step>>,
}
```

The next steps for one situation or failure.

At most two alternatives; each alternative is performed in order.

- `first` — The steps to take, in order.
- `alternative` — Steps to take instead of `first`, in order; absent when there is no other choice.

Implements:

```rust
impl Clone for Steps
impl Debug for Steps
impl Serialize for Steps
```

## enum `status::StopCause`

`src/status/situation.rs`

```rust
pub enum StopCause<'a> {
    Failed {
        registered: enco_core::PluginActivation,
        cause: GenerationFailure<'a>,
    },
    Unavailable {
        selected: enco_core::PluginActivation,
        causes: &'a [enco_kernel::Cause],
    },
    NotRunning {
        registered: enco_core::PluginActivation,
    },
}
```

Why a plugin serves no calls.

- `Failed` — The registered code failed, and nothing earlier can run.
  - `registered` — The registered code, which failed.
  - `cause` — The failure, by what the failed generation introduced.
- `Unavailable` — Code is selected, but this host cannot serve it.
  - `selected` — The selected code.
  - `causes` — Why this host cannot serve it.
- `NotRunning` — Code is registered, but nothing is selected to run.
  - `registered` — The registered code.

Implements:

```rust
impl<'a> Serialize for StopCause<'a>
```

## struct `status::SuggestedArguments`

`src/status/next/invocation.rs`

```rust
pub struct SuggestedArguments {
    pub for_tool: ToolArguments,
    pub node: Option<enco_core::NodeName>,
}
```

The arguments of a suggested call: those of the tool, and the node to run it on.

- `for_tool` — What is for the tool itself.
- `node` — The node to run it on; none where the Session is.

Implements:

```rust
impl Clone for SuggestedArguments
impl Debug for SuggestedArguments
impl Serialize for SuggestedArguments
```

## struct `status::Waiting`

`src/status/render/overview.rs`

```rust
pub struct Waiting {
    pub holder: enco_kernel::Holder,
    pub note: String,
}
```

Why an input accepted on this node does not reach its Session soon.

- `holder` — The node that holds the Session, this one or another.
- `note` — What to tell whoever sent the input.

## struct `status::WitnessStatus`

`src/status/witness.rs`

```rust
pub struct WitnessStatus {
    pub member: super::MemberStatus,
}
```

A witness's state now: what every member's status says, for a witness does nothing else.

In JSON it stands under `node`, beside the derived `needs_attention`, as a full node's does in
`Status`.

- `member` — This host, the Space as this node sees it, and what the other members said of themselves.

### `status::WitnessStatus::document`

`src/status/render/member.rs`

```rust
pub fn document(&self, timezone: Tz) -> String
```

The status as the Markdown document `enco status` shows on a witness, with times in
`timezone`.

### `status::WitnessStatus::read`

```rust
pub async fn read(host: &Host, space: &SpaceStore) -> Result<Self, StoreError>
```

Read the state of the witness of `space`, which runs on `host`.

Every connected member is asked first, and each has `REPORT_WAIT` to
answer.

### `status::WitnessStatus::attention`

```rust
pub fn attention(&self) -> Vec<Attention<'_>>
```

Every situation that needs attention now, each with its next steps.

Implements:

```rust
impl Serialize for WitnessStatus
```

## fn `status::give_reports`

`src/status/report.rs`

```rust
pub fn give_reports(space: std::sync::Arc<crate::store::SpaceStore>, registry: Option<std::sync::Arc<enco_kernel::Registry>>, machine: enco_core::Machine) -> crate::following::Following
```

Give this node's report to each member that asks, until shutdown.

It names `machine`, which this node runs on, and is read from `space` and `registry` when it is
asked for; a witness has no `registry`. A report that cannot be read is let go of, and the
member that asked finds no answer.

## fn `status::registration_document`

`src/status/render/actions.rs`

```rust
pub fn registration_document(registered: &enco_kernel::Registered, node: Option<&enco_core::NodeName>) -> String
```

A registration as the Markdown document a tool result shows.

`node` names this node when whoever reads it is on another.

## fn `status::removal_document`

`src/status/render/link.rs`

```rust
pub fn removal_document(removed: &enco_kernel::RemovedNode) -> String
```

A removal as `enco node remove` shows it: what becomes of the node, and which secrets the owner
is to replace because the node knows them.

## const `status::REPORT_WAIT`

`src/status/report.rs`

```rust
pub const REPORT_WAIT: std::time::Duration = _;
```

How long a status waits for another node's report.

# module `enco_host::stand_in`

`src/removal/stand_in.rs`

The `rm` that a command finds before the real one, and that only gives way to it when nothing
protected would be lost.

It is Enco's own program, called by the name `rm` through a link. This module holds what the
daemon and that program agree on; giving way to the real `rm` is left to the program.

- fn `stand_in::check` — Refuse to remove what `arguments` name, as they are given to `rm`, when that loses something protected.
- fn `stand_in::place` — Put the stand-in in `home`: a link to `program`, which is Enco's.
- const `stand_in::NAME` — The name the program is called by when it is the stand-in.
- const `stand_in::VARIABLE` — The environment variable that tells the stand-in which directories are protected.

## fn `stand_in::check`

`src/removal/stand_in.rs`

```rust
pub fn check(arguments: &[std::ffi::OsString], protected: &std::ffi::OsStr) -> Result<(), impl Error + Send + Sync + 'static>
```

Refuse to remove what `arguments` name, as they are given to `rm`, when that loses something
protected.

`protected` is the value of `VARIABLE`. The error says why, in words for the Agent.

## fn `stand_in::place`

`src/removal/stand_in.rs`

```rust
pub async fn place(home: &enco_core::Home, program: &std::path::Path) -> io::Result<()>
```

Put the stand-in in `home`: a link to `program`, which is Enco's.

A link that is there already is replaced, for the program may have moved.

## const `stand_in::NAME`

`src/removal/stand_in.rs`

```rust
pub const NAME: &str = "rm";
```

The name the program is called by when it is the stand-in.

## const `stand_in::VARIABLE`

`src/removal/stand_in.rs`

```rust
pub const VARIABLE: &str = "ENCO_PROTECTED_DIRECTORIES";
```

The environment variable that tells the stand-in which directories are protected.

The stand-in does not go by `HOME` and `ENCO_HOME`: a command may well change them, to try
something in another home and then remove that.

# module `enco_host::development::tree`

`src/development/tree.rs`

A directory in the home as an exact value: file bytes by canonical relative path.

A source directory honors only the `.gitignore` files inside it, so its manifest hashes
equally on every machine. A write to it keeps ignored entries and `.git`, and is refused when
one of them is in the way, or when the write changes a `.gitignore` while ignored entries
exist. A directory Enco owns entirely, such as `sdk/`, is written whole.

- struct `development::tree::FileTree` — Exact file bytes read from or to be written into a directory in the home, keyed by canonical relative path.
- enum `development::tree::WriteConflict` — What stands in the way of writing a directory.

## struct `development::tree::FileTree`

`src/development/tree.rs`

```rust
pub struct FileTree {
    /* private fields */
}
```

Exact file bytes read from or to be written into a directory in the home, keyed by canonical
relative path.

### `development::tree::FileTree::read`

```rust
pub async fn read(root: &Path) -> Result<Self, EntryError>
```

Read source files using only ignore rules owned by this directory.

### `development::tree::FileTree::manifest`

```rust
pub fn manifest(&self) -> Manifest
```

The manifest of this tree: each file's canonical path with the address of its bytes.

### `development::tree::FileTree::hash`

```rust
pub fn hash(&self) -> ContentHash
```

The address the store registers this tree under: that of its manifest.

Implements:

```rust
impl Clone for FileTree
impl Default for FileTree
impl Eq for FileTree
impl PartialEq for FileTree
```

## enum `development::tree::WriteConflict`

`src/development/tree/write.rs`

```rust
pub enum WriteConflict {
    Unregistered {
        path: std::path::PathBuf,
    },
    Occupied {
        path: std::path::PathBuf,
    },
    Ignored {
        path: std::path::PathBuf,
    },
    IgnoreRulesChanged {
        path: std::path::PathBuf,
    },
}
```

What stands in the way of writing a directory.

A conflict is determined from the same directory observation as the planned writes.

- `Unregistered` — The file holds an edit that is not registered, which the write would overwrite.
  - `path` — The edited file.
- `Occupied` — An ignored entry occupies a path the target writes.
  - `path` — The ignored entry.
- `Ignored` — An ignored entry keeps the directory from being removed.
  - `path` — The ignored entry.
- `IgnoreRulesChanged` — The target's ignore rules differ, so this ignored entry could become source.
  - `path` — The ignored entry.

Implements:

```rust
impl Clone for WriteConflict
impl Debug for WriteConflict
impl Eq for WriteConflict
impl PartialEq for WriteConflict
impl Serialize for WriteConflict
```
