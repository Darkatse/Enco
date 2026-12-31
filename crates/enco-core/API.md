<!-- Generated from rustdoc by `cargo xtask docs`. Do not edit. -->
# crate `enco_core`

`src/lib.rs`

Durable vocabulary shared by the kernel, host and local protocol.

- module `code` — Stable failure codes shared with WIT plugins.
- struct `Absence` — One time that a node was out of contact with the rest of its Space.
- struct `AbsenceId` — Which absence one is: the node that was away, and how many times it had been by then, this one included.
- struct `ActiveCode` — The registered behavior a Round ran with: the active configuration, the configuration of the node it ran on, and each running plugin's code.
- struct `Addresses` — Where the other members can dial a node directly: socket addresses that share one port in each address family; none when they cannot.
- struct `Archive` — An archive as it was recorded: every halt it brings follows from it.
- struct `ArgumentError` — Why a call's arguments do not fit the tool's schema, naming the argument.
- enum `Arguments` — The single normalization step for raw tool arguments, used by dispatch.
- enum `ArrivalCause` — Why a Session goes on at another node than the one its Log was last written at.
- enum `Attachment` — A recorded attachment: an image a model may view, or any other file.
- struct `AttemptId` — Identity of one provider attempt, including failed attempts.
- enum `AttemptPurpose` — Whether the model is replying or summarizing prior rounds.
- enum `AttemptResult` — The durable settlement of a provider attempt.
- struct `BackgroundCommand` — A command that goes on after the call that started it has returned.
- enum `BackgroundCommandEnd` — How a command in the background ended.
- struct `BackgroundCommandEnded` — The end of a command in the background, as its Session is told of it.
- struct `BaseUrl` — The address of a service: an HTTP(S) origin with an optional base path, which request paths are joined to.
- struct `Binding` — Who holds a tree or a channel account: the node that alone commits to it, and which hold of it this is.
- struct `Boundary` — A Log entry at which a Session hands content to its reply destination, or would if it had any.
- enum `CallAction` — What the Session itself did for a call, which it decided as it settled the call.
- struct `CallId` — Host-assigned identity of one proposed tool invocation.
- struct `ChannelAccount` — An account of a messaging service, such as a bot: `<protocol>:<account>`.
- struct `ChildState` — Child facts computed from committed history followed by accepted, unconsumed inputs.
- struct `ChildStateFold` — Folds a child's history, newest first, into its `ChildState`.
- enum `CodeChoice` — The code a registration chooses for a plugin.
- struct `CodeRef` — A plugin's code, named across plugins: the exact code an invocation used or a plugin runs.
- struct `CommandId` — Identity of one command to the control plane; every node finds its decision by it.
- enum `CommandOn` — What a command acts on, which decides when it takes effect.
- struct `CommitPos` — Where a commit stands among those to its tree or its channel account: they are numbered from one on, without a gap and on through every hold.
- struct `Configuration` — The content of one configuration file, `config.toml` or a node's `node/config.toml`.
- enum `ContactChange` — What became of a node's contact with the rest of the Space.
- struct `ContactNotice` — What a root is told of a node's contact with the rest of the Space.
- struct `ContentHash` — BLAKE3 address of immutable bytes, encoded as lowercase hexadecimal.
- struct `ContextPlan` — The complete request plan, recorded by content address before sending.
- struct `Creation` — What the authority over a Session's name records when it creates the Session: its identity and where it starts.
- struct `Delegated` — Child Session delegation committed with a `session_send` settlement.
- enum `DelegationTarget` — The child Session a delegation addressed.
- enum `Deliverable` — What a Session hands to its reply destination at a delivery boundary.
- struct `Delivery` — A logical channel delivery referencing its original Log fact.
- struct `DeliveryProjection` — Folds a Session's Log, in order, into what it hands to its reply destination.
- struct `DeliverySettlement` — Final outcome, committed atomically with the connection's outbound progress.
- struct `DisclosedTool` — A tool as a plan disclosed it to the model, kept verbatim.
- struct `EarlierMessage` — A prior chat message quoted as context, without starting a Session Run.
- struct `EarlierQuote` — Messages that an earlier message quoted; attachments stay descriptions and nothing is fetched.
- enum `Effect` — Describes external effects so recovery can settle an interrupted invocation honestly.
- struct `EndpointId` — The key the other members address a member's end of a connection by, as text.
- struct `Entry` — One immutable fact at a structurally ordered position.
- enum `EntryBody` — Facts accepted by the Session owner.
- struct `Epoch` — Which hold of a tree or a channel account: its first is one, and the next begins each time a node comes to hold it.
- struct `Event` — A deduplicated input delivered through the Inbox.
- enum `EventBody` — Input to a Session, consumed in Inbox order.
- struct `EventId` — Input identity used for delivery deduplication.
- enum `EventSource` — The producer of an Inbox input.
- enum `Executor` — Who runs a call: the node its Session is on as it starts, or another that is asked to.
- struct `Extension` — Opaque provider-owned message fields retained for subsequent requests.
- struct `Failure` — Stable machine-readable classification with contextual diagnostic text.
- struct `File` — A recorded file; the kernel stores the bytes before accepting this reference.
- enum `FileChange` — What a registration does to a unit that is one file.
- struct `FileData` — File bytes handed to the kernel at settlement, or resolved for one delivery.
- enum `ForkItem` — One thing that left a tree with a fork, whole.
- struct `ForkNotice` — What a node tells the root that it had done in the tree, which the node that took the tree over had not received.
- struct `ForkRecord` — What a node did in a fork and what was still to be read there, kept as content.
- struct `FullMember` — A member that is a full node, with what only such a one has.
- struct `GenerationCode` — A generation as one node runs it: with the bytes of a registered source directory, or with the factory code of a host.
- struct `GenerationId` — A plugin generation's identity: the registration that gave the plugin settings, and the plugin.
- struct `Halt` — A stop of a whole Session subtree.
- enum `Health` — How a generation fares on one node; another node may judge the same content differently.
- enum `HoldObstacle` — What keeps a node from going on with a tree, as the node itself says.
- enum `HolderChangeCause` — Why a tree changed its holder.
- struct `Home` — The Enco home of a node: an absolute UTF-8 directory path.
- struct `IdentityKey` — The public half of the key pair a member proves itself with on a connection, as text.
- enum `IfTaken` — What creating a root does when an unarchived root already holds its name.
- struct `Image` — Recorded image metadata; the kernel stores the bytes before accepting this reference.
- struct `ImageData` — Bytes resolved from a recorded image for one frozen Provider request.
- enum `ImageFormat` — Encodings shared by the supported image input protocols.
- enum `Initiator` — Provenance of an accepted change; Agent reasoning remains in its Session log.
- struct `Inline` — Words the composer wrote, sent and recorded verbatim.
- struct `InputSchema` — A tool's argument schema: a closed object in the canonical subset that the plugin contract states for `tool-spec`.
- enum `InstructionsFile` — One file of standing instructions in the Enco home.
- enum `IntentPath` — An addressable unit of intent in the Enco home: the configuration file, a plugin directory, a file of standing instructions, or a unit of the node's own intent.
- struct `Introduction` — What a node tells a Session on another node before it runs the Session's calls.
- enum `InvalidAddresses` — Socket addresses that are not where one node can be dialed.
- enum `InvalidBaseUrl` — Text that is not a base URL; it does not repeat the text, which may hold a credential.
- struct `InvalidHome` — An Enco home that is not an absolute UTF-8 path.
- struct `InvalidInstructionsFile` — A path that names no file of standing instructions.
- struct `InvalidIntentPath` — A path that cannot be addressed by the development commands.
- struct `InvalidNodeName` — A node name outside the naming grammar.
- enum `InvalidNodes` — A list of nodes that names none, or one node more than once.
- struct `InvalidPluginName` — A plugin name outside the public naming grammar.
- struct `InvalidProfileName` — A profile name outside the single-segment naming rule.
- enum `InvalidReason` — A reason that cannot be stored as a single bounded line.
- struct `InvalidRegistrationRef` — A text that names no registration.
- enum `InvalidRelayUrl` — Text that is not a relay URL; it does not repeat the text, which may hold a credential.
- struct `InvalidSecretName` — A secret name outside the naming grammar.
- struct `InvalidSessionName` — A Session name with an empty or invalid segment.
- struct `InvalidStatement` — A text that no memory can say.
- struct `InvalidVariableName` — A variable name outside the naming rule.
- struct `InvalidWorkingDir` — A working directory that is not an absolute UTF-8 path.
- struct `LogPos` — Structural Log ordering; wall clocks never determine this order.
- struct `Machine` — The system and hardware of the machine a node runs on, as far as they stay the same while Enco runs.
- struct `MappingOrigin` — An output's position in one immutable mapper call.
- struct `MappingRecord` — A recorded mapper call; each response body is separate evidence that its arguments address.
- struct `Member` — One member of a Space, as its control plane records it.
- enum `MemberKind` — What a node is a member of its Space for. It stays the same for as long as the node is one.
- struct `Memory` — A durable fact about the owner, as the Space's control plane records it.
- struct `MemoryId` — Identity of an editable memory.
- struct `Message` — Provider-independent message; this shape is part of the Log format.
- enum `Modality` — Non-text input accepted by a completion endpoint.
- struct `NativeCode` — Code linked into the host binary.
- struct `NodeDescription` — A node: its machine, and what it registers for the work done there.
- struct `NodeId` — Persistent identity of an Enco installation.
- struct `NodeName` — The name the owner gives a node of the Space, by which configuration names it.
- struct `NodeRef` — A node of the Space by its identity, with the name the Space knows it by.
- struct `NodeRegistration` — One accepted change to a node's own intent, which that node commits by itself.
- struct `NodeRegistrationId` — A registration of one node's own intent: the node, and the number the node counted it under.
- struct `NodeRegistrationRef` — A registration of one node's own intent as the owner and the Agent name it, written `<node>:<number>`, such as `mac:3`.
- enum `NodeUnit` — A unit of a node's own intent: one file under `node/` in the home of that node.
- struct `Nodes` — The nodes one configuration entry names, in the owner's order: at least one, each once.
- struct `Occurrence` — An occurrence that reached the Session; the next one is derived rather than stored.
- struct `Omission` — A visible explanation of content excluded from this request.
- enum `Outcome` — Known success, known failure, or an effect whose outcome is uncertain, as a tool hands it over.
- struct `Outgoing` — Content addressed to a reply destination: Markdown text and at most one file.
- struct `Overflow` — A service's refusal of a request larger than its model accepts, with the numbers it gave.
- enum `Part` — Typed content of a canonical message.
- enum `PlanItem` — One item of a request: words the composer wrote, or a fact of the Log.
- enum `PluginActivation` — A plugin's current or retained code on this node, with the registration that wrote it.
- enum `PluginChange` — What a registration does to one plugin.
- enum `PluginCode` — A plugin's code, named within the plugin; WIT calls it `plugin-code`.
- struct `PluginId` — Persistent identity assigned when a plugin name is registered.
- struct `PluginName` — A validated directory and routing name for one plugin.
- struct `PluginRecord` — One node's mutable references for a plugin, owned exclusively by the registry.
- struct `PluginSettings` — The complete `[plugin.<name>]` table. Only `config` is visible to the plugin.
- struct `ProfileName` — A validated profile name, also used to select its profile instructions.
- struct `ProviderSettings` — Per-call provider settings recorded before invocation. Credential values belong only to the host transport.
- struct `Quote` — Messages that an input replies to or forwards, with their stored attachments.
- enum `QuoteKind` — How a message relates to the messages it quotes.
- enum `Quoted` — Quoted content, or why the protocol could not supply it.
- struct `QuotedMessage` — One message inside a reply or forward, with the identity facts recorded at acceptance.
- struct `Reason` — A nonempty, bounded line explaining an intentional change.
- struct `RegisteredText` — The text of a file that is registered as it stands: a file of standing instructions, or the README of a node.
- struct `Registration` — One accepted change to the Space's intent, which every node records as it is.
- struct `RegistrationId` — Registry-global registration number; one accepted change may contain several generations.
- enum `RegistrationRef` — One registration as the owner and the Agent name it, in either scope.
- struct `Relay` — A relay a member runs for the Space: its HTTPS origin and pinned self-signed certificate.
- struct `RelayCertificate` — The self-signed TLS certificate a member's relay proves its sessions with, as text.
- struct `RelayUrl` — The HTTPS origin where a member's relay listens, in one canonical spelling.
- enum `ReplyDestination` — Where a Session sends replies after consuming an interactive input.
- enum `RoamFailure` — Why a tree is still where it was, though it was to go to another node.
- enum `RoamObstacle` — What stands in the way of a tree that is to go to another node.
- enum `Role` — The speaker in a canonical model message.
- struct `RolledBack` — A committed automatic rollback, also accepted as a Session input when applicable.
- enum `RoundEnd` — Why this Round stopped.
- struct `RoundId` — Identity of a model request and its tool settlements.
- enum `RunEnd` — Why this Run stopped.
- struct `RunId` — Identity of one Run of a Session.
- struct `Schedule` — A schedule of reminders to one Session, as its facts give it.
- enum `ScheduleChange` — A change a call made to its own Session's schedules, committed with its settlement.
- struct `ScheduleFold` — A Session's schedules, folded by identity from its facts: settlement changes, consumed owner cancels and consumed reminders.
- struct `ScheduleId` — Identity of a durable schedule.
- enum `ScheduleRule` — One instant or a recurring pattern interpreted in local time.
- enum `ScheduleState` — Schedule lifetime.
- struct `SchemaError` — Why a declared schema is outside the canonical subset, and where, as a JSON Pointer.
- enum `Scope` — Whether a unit of intent, a registration or a secret belongs to the Space or to one node.
- struct `Sealed` — A value sealed to some nodes: one ciphertext each of them can open.
- struct `SealingKey` — The public half of the key pair a member receives secrets with, as text.
- struct `SecretName` — The name the owner gives a secret, by which configuration refers to it.
- struct `SecretRecord` — A secret's name as it is recorded: the Space's by the control plane, a node's own by that node.
- struct `Seq` — The number of an entry in its Session's Log: they count from one, on through every hold.
- struct `SessionId` — Durable identity of a conversation and its Log.
- struct `SessionName` — A Session's full name, made of validated segments separated by `/`.
- struct `SessionRecord` — Persistent Session identity, execution binding, selected profile and working directory.
- struct `SessionRef` — A Session's stable identity with its resolved name for inspection.
- enum `Settlement` — Durable execution outcome, without the text the model reads of it.
- struct `Source` — A source that the composer's words render, named and hashed by the composer.
- struct `SourceDirectory` — A plugin's source directory as it was built: its files, and the component bytes they gave.
- struct `Statement` — What a memory says: a nonempty text of bounded length, with no whitespace around it.
- enum `StopReason` — Provider-reported completion boundary.
- struct `StoredOutcome` — An `Outcome` as the settlement of the call records it: the text the model reads, and what is long by address, in the store of the node that has it.
- enum `TakeoverBy` — What allows a tree to be taken over from the node that holds it.
- struct `TextTooLong` — A text longer than a registration carries.
- struct `ToolCall` — A proposed invocation; arguments are normalized only when dispatched.
- enum `ToolCode` — The code behind a tool call: a plugin's, or the host's own.
- struct `ToolResult` — Model-facing settlement linked to the original provider call ID.
- struct `ToolSpec` — A model-facing tool contract; its name is unique within a Round snapshot.
- enum `TreeChange` — What one commit did to its tree.
- struct `TreeCommit` — One commit to a tree: a root with every Session under it.
- struct `UnsettledRoam` — A roam that a root is to carry out, or is in the middle of.
- struct `Unviewable` — Part of a message's content kept only as a description, such as a location or an attachment that could not be fetched.
- enum `UnviewableReason` — Why part of a message is kept only as a description.
- enum `Uptime` — Whether the machine of a full node is there all the time, as the owner says.
- struct `Usage` — Token counts reported by the provider.
- struct `Variable` — One registered variable as status and a Round's composer are told of it: never a secret's value.
- struct `VariableName` — The name of an environment variable, which every shell can refer to.
- enum `VariableValue` — What a process is given for a registered variable, without a secret's value.
- struct `WorkingDir` — A node's absolute UTF-8 directory path; availability is checked only when a tool needs it.
- fn `is_name_segment` — Whether a name is one nonempty segment, without slashes, whitespace or controls, and not `.` or `..`.
- fn `parse_arguments` — Parse a call's arguments into the tool's argument type.
- fn `transcribe_name_segment` — Turn external text into one name segment; return none when no valid segment remains.
- fn `unanswered_input` — Latest interactive input still waiting for a final reply or an unsuccessful Run result.
- fn `unanswered_input_reach` — How far back `unanswered_input` reads: to the latest answer, halt or input that asks for a reply; `None` when `entries` hold none of them.
- fn `unsettled_roam` — The roam that `root`, on node `here`, is to carry out, by the end of its Log.
- fn `unsettled_roam_reach` — How far back `unsettled_roam` reads: to the latest request, step or end of a roam, or start of a Round; `None` when `entries` hold none of them.
- type `InstructionsChanges` — What one registration does to each file of standing instructions it changes.
- const `CONFIGURATION_FILE` — The owner's configuration file, relative to the Enco home.
- const `DEFAULT_PROFILE` — Profile selected when a Session is created; every node configuration must define it.
- const `MAIN_SESSION` — Name of the root Session that the owner's messages go to when they name no other.
- const `NODE_DIRECTORY` — The directory holding the intent of the node the home is on, relative to the Enco home.
- const `OWNER_INSTRUCTIONS_FILE` — The owner instructions file, relative to the Enco home.
- const `PLUGINS_DIRECTORY` — The directory holding one source directory per plugin, relative to the Enco home.
- const `PROFILES_DIRECTORY` — The directory holding one instructions file per profile, relative to the Enco home.
- const `REASON_PLACEHOLDER` — Reserved marker in suggested calls; it is never an acceptable registration reason.

Re-exports `chrono::DateTime`, `chrono::FixedOffset`, `chrono::Utc`, `chrono_tz::Tz`.

## struct `Absence`

`src/absence.rs`

```rust
pub struct Absence {
    pub since: chrono::DateTime<chrono::Utc>,
    pub back_at: Option<chrono::DateTime<chrono::Utc>>,
}
```

One time that a node was out of contact with the rest of its Space.

The record stays once the node is back: it says since when a tree that was taken over had no
one, and which absence a Session was told of.

- `since` — Since when nothing was heard from the node, by the clock of the node that noticed.
- `back_at` — When the node was back, by its own clock; none while it is not.

Implements:

```rust
impl Clone for Absence
impl Debug for Absence
impl<'de> Deserialize<'de> for Absence
impl Eq for Absence
impl Hash for Absence
impl PartialEq for Absence
impl Serialize for Absence
```

## struct `AbsenceId`

`src/absence.rs`

```rust
pub struct AbsenceId {
    pub node: crate::NodeId,
    pub number: u64,
}
```

Which absence one is: the node that was away, and how many times it had been by then, this one
included.

- `node` — The node that was away.
- `number` — Which of its absences this is, counted from one.

Implements:

```rust
impl Clone for AbsenceId
impl Copy for AbsenceId
impl Debug for AbsenceId
impl<'de> Deserialize<'de> for AbsenceId
impl Eq for AbsenceId
impl Hash for AbsenceId
impl Ord for AbsenceId
impl PartialEq for AbsenceId
impl PartialOrd for AbsenceId
impl Serialize for AbsenceId
```

## struct `ActiveCode`

`src/generation.rs`

```rust
pub struct ActiveCode {
    pub configuration: crate::RegistrationId,
    pub node_configuration: Option<crate::NodeRegistrationId>,
    pub plugins: std::collections::BTreeMap<crate::PluginId, crate::PluginCode>,
}
```

The registered behavior a Round ran with: the active configuration, the configuration of the
node it ran on, and each running plugin's code.

Trial promotion leaves it unchanged; a registration or a rollback that changes what runs
changes it.

- `configuration` — Registration of the active configuration.
- `node_configuration` — The node's own registration that left its configuration as the Round ran with it; none
  while the node registers no configuration of its own.
- `plugins` — Code each running plugin uses.

Implements:

```rust
impl Clone for ActiveCode
impl Debug for ActiveCode
impl<'de> Deserialize<'de> for ActiveCode
impl Eq for ActiveCode
impl PartialEq for ActiveCode
impl Serialize for ActiveCode
```

## struct `Addresses`

`src/node.rs`

```rust
pub struct Addresses(/* private field */);
```

Where the other members can dial a node directly: socket addresses that share one port in
each address family; none when they cannot.

A node has one port in each family: it listens there and answers from there, whichever of
its addresses was dialed. Its addresses say at which IP addresses that port is reached, so
one at another port would reach nothing that answers, and a value holds none.

An address is held in one spelling: an IPv4 address written as an IPv6 one,
`[::ffff:203.0.113.7]:4433`, is the IPv4 address `203.0.113.7:4433`.

### `Addresses::new`

```rust
pub fn new(addresses: impl IntoIterator<Item = SocketAddr>) -> Result<Self, InvalidAddresses>
```

The addresses `addresses`.

Fails when one of them has the unspecified IP address or port zero, and when two of one
address family differ in their port.

### `Addresses::is_empty`

```rust
pub fn is_empty(&self) -> bool
```

Whether the node declares no address, so that no other member dials it directly.

### `Addresses::iter`

```rust
pub fn iter(&self) -> impl Iterator<Item = SocketAddr> + '_
```

The addresses, in order.

### `Addresses::ipv4_port`

```rust
pub fn ipv4_port(&self) -> Option<u16>
```

The node's port for IPv4; none when it declares no IPv4 address.

### `Addresses::ipv6_port`

```rust
pub fn ipv6_port(&self) -> Option<u16>
```

The node's port for IPv6; none when it declares no IPv6 address.

Implements:

```rust
impl Clone for Addresses
impl Debug for Addresses
impl Default for Addresses
impl<'de> Deserialize<'de> for Addresses
impl Eq for Addresses
impl Hash for Addresses
impl PartialEq for Addresses
impl Serialize for Addresses
impl TryFrom<BTreeSet<SocketAddr>> for Addresses
```

## struct `Archive`

`src/tree_commit.rs`

```rust
pub struct Archive {
    pub top: crate::SessionRef,
    pub by: Option<crate::SessionRef>,
    pub at: crate::DateTime<crate::Utc>,
}
```

An archive as it was recorded: every halt it brings follows from it.

It is recorded where the archived Session's name was given out: a root's by the control plane,
a child's among the commits of its tree.

- `top` — The archived Session, which takes its unarchived subtree with it.
- `by` — The Session that asked for it; absent when the owner did, who alone archives a root.
- `at` — The time it records.

### `Archive::halt`

```rust
pub fn halt(&self, session: SessionId) -> Event
```

The halt it brings to `session`, which is `top` or lies under it.

`top` gets it from whoever recorded the archive, not from whoever asked for it: a root from
the control plane, a child from its parent. A Session under `top` gets it as it does any
halt that is passed down the tree. However often a node derives it, the Inbox takes it once.

Implements:

```rust
impl Clone for Archive
impl Debug for Archive
impl<'de> Deserialize<'de> for Archive
impl Eq for Archive
impl Hash for Archive
impl PartialEq for Archive
impl Serialize for Archive
```

## struct `ArgumentError`

`src/schema.rs`

```rust
pub struct ArgumentError(/* private field */);
```

Why a call's arguments do not fit the tool's schema, naming the argument.

Implements:

```rust
impl Clone for ArgumentError
impl Debug for ArgumentError
impl Display for ArgumentError
impl Eq for ArgumentError
impl Error for ArgumentError
impl PartialEq for ArgumentError
```

## enum `Arguments`

`src/tool.rs`

```rust
pub enum Arguments {
    Object(serde_json::Map<String, serde_json::Value>),
    Invalid {
        raw: String,
    },
}
```

The single normalization step for raw tool arguments, used by dispatch.

- `Object` — Normalized object arguments, not yet checked against the tool's schema.
- `Invalid` — Input that cannot be interpreted as an argument object.
  - `raw` — Original invalid input retained for diagnosis.

### `Arguments::parse`

```rust
pub fn parse(raw: &str) -> Self
```

Normalize empty, null, object and once-double-encoded object arguments.

Implements:

```rust
impl Clone for Arguments
impl Debug for Arguments
impl<'de> Deserialize<'de> for Arguments
impl PartialEq for Arguments
impl Serialize for Arguments
```

## enum `ArrivalCause`

`src/roam.rs`

```rust
pub enum ArrivalCause {
    Roam {
        by: Option<crate::SessionRef>,
    },
    Takeover {
        holder: crate::NodeRef,
        removed: bool,
        absent_since: Option<crate::DateTime<crate::Utc>>,
    },
}
```

Why a Session goes on at another node than the one its Log was last written at.

- `Roam` — Its root went there, and every Session under it went along.
  - `by` — The root, when it decided to go; absent when the owner asked it to.
- `Takeover` — The tree was taken over there.

  Whatever the node that held it had done and the other had not received is missing before
  this.
  - `holder` — The node the tree was taken over from.
  - `removed` — Whether that node was no member of the Space any more.
  - `absent_since` — Since when that node was out of contact, where that alone had the tree taken over; none
    where the owner did.

Implements:

```rust
impl Clone for ArrivalCause
impl Debug for ArrivalCause
impl<'de> Deserialize<'de> for ArrivalCause
impl Eq for ArrivalCause
impl PartialEq for ArrivalCause
impl Serialize for ArrivalCause
```

## enum `Attachment`

`src/image.rs`

```rust
pub enum Attachment {
    Image(Image),
    File(crate::File),
}
```

A recorded attachment: an image a model may view, or any other file.

- `Image` — Bytes in an accepted image format, within the image limit.
- `File` — Any other file.

### `Attachment::image`

```rust
pub fn image(&self) -> Option<&Image>
```

The recorded image, when this attachment is one.

### `Attachment::content`

```rust
pub fn content(&self) -> ContentHash
```

The address of its bytes in the blob store.

Implements:

```rust
impl Clone for Attachment
impl Debug for Attachment
impl<'de> Deserialize<'de> for Attachment
impl Eq for Attachment
impl PartialEq for Attachment
impl Serialize for Attachment
```

## struct `AttemptId`

`src/ids.rs`

```rust
pub struct AttemptId(/* private field */);
```

Identity of one provider attempt, including failed attempts.

### `AttemptId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

Implements:

```rust
impl Clone for AttemptId
impl Copy for AttemptId
impl Debug for AttemptId
impl<'de> Deserialize<'de> for AttemptId
impl Display for AttemptId
impl Eq for AttemptId
impl FromStr for AttemptId
impl Hash for AttemptId
impl JsonSchema for AttemptId
impl Ord for AttemptId
impl PartialEq for AttemptId
impl PartialOrd for AttemptId
impl Serialize for AttemptId
```

## enum `AttemptPurpose`

`src/attempt.rs`

```rust
pub enum AttemptPurpose {
    Reply,
    Compaction,
}
```

Whether the model is replying or summarizing prior rounds.

- `Reply` — A reply whose tool calls may be dispatched.
- `Compaction` — A summary request whose output replaces earlier context.

Implements:

```rust
impl Clone for AttemptPurpose
impl Copy for AttemptPurpose
impl Debug for AttemptPurpose
impl<'de> Deserialize<'de> for AttemptPurpose
impl Eq for AttemptPurpose
impl PartialEq for AttemptPurpose
impl Serialize for AttemptPurpose
```

## enum `AttemptResult`

`src/attempt.rs`

```rust
pub enum AttemptResult {
    Completed {
        message: crate::Message,
        usage: Usage,
        stop: StopReason,
    },
    Failed {
        failure: crate::Failure,
    },
    Overflow {
        overflow: Overflow,
    },
}
```

The durable settlement of a provider attempt.

- `Completed` — The operation completed normally.
  - `message` — Accepted Assistant output, including tool proposals and adapter extensions.
  - `usage` — Provider-reported token usage.
  - `stop` — Provider-reported stop condition.
- `Failed` — The operation stopped with a known failure.
  - `failure` — Classification and details of the failure.
- `Overflow` — The service turned the request away as larger than the model accepts.
  - `overflow` — What the service said about the request.

### `AttemptResult::failure`

```rust
pub fn failure(&self, purpose: AttemptPurpose) -> Option<Failure>
```

Why this result uses up its combination's allowance for `purpose`.

That is its failure, or why a completion cannot be used, which stays recorded as the service
answered it. Absent for a usable completion, and for an overflow: a request turned away as
too large asks for a smaller request on the same combination, not another candidate.

Implements:

```rust
impl Clone for AttemptResult
impl Debug for AttemptResult
impl<'de> Deserialize<'de> for AttemptResult
impl PartialEq for AttemptResult
impl Serialize for AttemptResult
```

## struct `BackgroundCommand`

`src/background.rs`

```rust
pub struct BackgroundCommand {
    pub node: crate::NodeRef,
    pub line: String,
    pub started_at: crate::DateTime<crate::Utc>,
    pub output_file: String,
}
```

A command that goes on after the call that started it has returned.

The ID of that call names it. It belongs to the Session, not to the Run that started it, and it
stays on its node wherever the Session goes.

- `node` — The node it runs on.
- `line` — The command line, on one line and cut where it is long; the call has all of it.
- `started_at` — When the call started it.
- `output_file` — The file on that node its output goes to, as `Home::portable`
  writes it.

Implements:

```rust
impl Clone for BackgroundCommand
impl Debug for BackgroundCommand
impl<'de> Deserialize<'de> for BackgroundCommand
impl Eq for BackgroundCommand
impl PartialEq for BackgroundCommand
impl Serialize for BackgroundCommand
```

## enum `BackgroundCommandEnd`

`src/background.rs`

```rust
pub enum BackgroundCommandEnd {
    Exited {
        code: Option<i32>,
    },
    Stopped,
    CutOff,
}
```

How a command in the background ended.

- `Exited` — By itself, or because something other than Enco ended it.
  - `code` — Its exit code; none when a signal ended it.
- `Stopped` — The Session stopped it.
- `CutOff` — Enco stopped on its node while it ran. Nothing says how far it came, and it may even have gone
  on by itself.

Implements:

```rust
impl Clone for BackgroundCommandEnd
impl Copy for BackgroundCommandEnd
impl Debug for BackgroundCommandEnd
impl<'de> Deserialize<'de> for BackgroundCommandEnd
impl Display for BackgroundCommandEnd
impl Eq for BackgroundCommandEnd
impl PartialEq for BackgroundCommandEnd
impl Serialize for BackgroundCommandEnd
```

## struct `BackgroundCommandEnded`

`src/background.rs`

```rust
pub struct BackgroundCommandEnded {
    pub call: crate::CallId,
    pub command: BackgroundCommand,
    pub end: BackgroundCommandEnd,
    pub output: String,
}
```

The end of a command in the background, as its Session is told of it.

- `call` — The call that started it.
- `command` — What the settlement of that call says of it.
- `end` — How it ended.
- `output` — The last part of its output; empty when there is none.

Implements:

```rust
impl Clone for BackgroundCommandEnded
impl Debug for BackgroundCommandEnded
impl<'de> Deserialize<'de> for BackgroundCommandEnded
impl Eq for BackgroundCommandEnded
impl PartialEq for BackgroundCommandEnded
impl Serialize for BackgroundCommandEnded
```

## struct `BaseUrl`

`src/base_url.rs`

```rust
pub struct BaseUrl(/* private field */);
```

The address of a service: an HTTP(S) origin with an optional base path, which request paths
are joined to.

Only parsing makes one, so it never carries credentials, a query or a fragment; it is kept and
compared in its normalized form.

### `BaseUrl::url`

```rust
pub fn url(&self) -> &Url
```

The parsed URL.

Implements:

```rust
impl Clone for BaseUrl
impl Debug for BaseUrl
impl<'de> Deserialize<'de> for BaseUrl
impl Eq for BaseUrl
impl From<BaseUrl> for String
impl FromStr for BaseUrl
impl PartialEq for BaseUrl
impl Serialize for BaseUrl
impl TryFrom<String> for BaseUrl
```

## struct `Binding`

`src/hold.rs`

```rust
pub struct Binding {
    pub node: crate::NodeId,
    pub epoch: Epoch,
}
```

Who holds a tree or a channel account: the node that alone commits to it, and which hold of it
this is.

- `node` — The node that holds it.
- `epoch` — Which hold this is, which the position of every commit made in it carries.

### `Binding::first`

```rust
pub fn first(node: NodeId) -> Self
```

The first hold, by `node`.

### `Binding::next`

```rust
pub fn next(self, node: NodeId) -> Self
```

The hold that follows this one, by `node`.

Implements:

```rust
impl Clone for Binding
impl Copy for Binding
impl Debug for Binding
impl<'de> Deserialize<'de> for Binding
impl Eq for Binding
impl Hash for Binding
impl PartialEq for Binding
impl Serialize for Binding
```

## struct `Boundary`

`src/delivery/content.rs`

```rust
pub struct Boundary {
    pub destination: Option<crate::ReplyDestination>,
    pub deliverable: Option<Deliverable>,
}
```

A Log entry at which a Session hands content to its reply destination, or would if it had
any.

- `destination` — Where replies go at this entry.
- `deliverable` — Content to hand over; absent for a Round that ended without a reply, for a Run whose end
  does not answer, and where another node took the Session over.

Implements:

```rust
impl Clone for Boundary
impl Debug for Boundary
impl PartialEq for Boundary
```

## enum `CallAction`

`src/entry.rs`

```rust
pub enum CallAction {
    Delegated(Delegated),
    Schedule(crate::ScheduleChange),
    Roam {
        to: crate::NodeRef,
    },
}
```

What the Session itself did for a call, which it decided as it settled the call.

What the tool handed over, such as a file to send or a command it left running, is in the
`StoredOutcome`.

- `Delegated` — It gave a child Session a message.
- `Schedule` — It changed the Session's own schedules.
- `Roam` — It decided to go to another node, where the root takes its tree after the Round.
  - `to` — The node to go to.

Implements:

```rust
impl Clone for CallAction
impl Debug for CallAction
impl<'de> Deserialize<'de> for CallAction
impl PartialEq for CallAction
impl Serialize for CallAction
```

## struct `CallId`

`src/ids.rs`

```rust
pub struct CallId(/* private field */);
```

Host-assigned identity of one proposed tool invocation.

### `CallId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

Implements:

```rust
impl Clone for CallId
impl Copy for CallId
impl Debug for CallId
impl<'de> Deserialize<'de> for CallId
impl Display for CallId
impl Eq for CallId
impl FromStr for CallId
impl Hash for CallId
impl JsonSchema for CallId
impl Ord for CallId
impl PartialEq for CallId
impl PartialOrd for CallId
impl Serialize for CallId
```

## struct `ChannelAccount`

`src/channel_account.rs`

```rust
pub struct ChannelAccount(/* private field */);
```

An account of a messaging service, such as a bot: `<protocol>:<account>`.

Its state, who holds it and the identities of what it brings go by this, and not by the name
that configuration gives it: another name or token leaves them as they are, and another account
has its own.

### `ChannelAccount::new`

```rust
pub fn new(protocol: &str, account: &str) -> Self
```

The account that is `account` to `protocol`, whose name has no colon.

### `ChannelAccount::as_str`

```rust
pub fn as_str(&self) -> &str
```

The account as text, which names it wherever it is stored.

Implements:

```rust
impl Clone for ChannelAccount
impl Debug for ChannelAccount
impl<'de> Deserialize<'de> for ChannelAccount
impl Display for ChannelAccount
impl Eq for ChannelAccount
impl Hash for ChannelAccount
impl Ord for ChannelAccount
impl PartialEq for ChannelAccount
impl PartialOrd for ChannelAccount
impl Serialize for ChannelAccount
```

## struct `ChildState`

`src/delivery/state.rs`

```rust
pub struct ChildState {
    pub awaiting: bool,
    pub halted: Option<crate::Halt>,
    pub replies_to_owner: bool,
}
```

Child facts computed from committed history followed by accepted, unconsumed inputs.

- `awaiting` — Whether the parent still waits for this child's answer.
- `halted` — Most recent halt, provided no later input or backtrack has superseded it.
- `replies_to_owner` — Whether replies currently go to the owner rather than the delegating parent.

Implements:

```rust
impl Clone for ChildState
impl Debug for ChildState
impl Eq for ChildState
impl PartialEq for ChildState
```

## struct `ChildStateFold`

`src/delivery/state.rs`

```rust
pub struct ChildStateFold {
    /* private fields */
}
```

Folds a child's history, newest first, into its `ChildState`.

Feed its unconsumed inputs newest first, then its Log newest first. Each fact is decided by the
newest fact of its kind, so the fold needs only the history since the latest input that asks
for a reply, and says when it has it.

### `ChildStateFold::input`

```rust
pub fn input(&mut self, event: &Event) -> ControlFlow<()>
```

Fold the next older input; breaks once every fact is decided.

### `ChildStateFold::entry`

```rust
pub fn entry(&mut self, body: &EntryBody) -> ControlFlow<()>
```

Fold the next older Log entry; breaks once every fact is decided.

### `ChildStateFold::finish`

```rust
pub fn finish(self) -> ChildState
```

The facts from what was folded; an undecided fact means the history never decided it.

Implements:

```rust
impl Debug for ChildStateFold
impl Default for ChildStateFold
```

## enum `CodeChoice`

`src/registration.rs`

```rust
pub enum CodeChoice {
    Directory(SourceDirectory),
    Factory,
}
```

The code a registration chooses for a plugin.

It is intent, the same on every node: only a source directory names component bytes. Factory
code each node takes from its own host.

- `Directory` — A source directory, and the component bytes it was built into.
- `Factory` — The host's factory code, which the plugin follows from host to host.

### `CodeChoice::directory`

```rust
pub fn directory(&self) -> Option<&SourceDirectory>
```

The source directory it names; none for factory code.

Implements:

```rust
impl Clone for CodeChoice
impl Copy for CodeChoice
impl Debug for CodeChoice
impl<'de> Deserialize<'de> for CodeChoice
impl Eq for CodeChoice
impl Hash for CodeChoice
impl PartialEq for CodeChoice
impl Serialize for CodeChoice
```

## struct `CodeRef`

`src/tool_code.rs`

```rust
pub struct CodeRef {
    pub plugin: crate::PluginId,
    pub code: PluginCode,
}
```

A plugin's code, named across plugins: the exact code an invocation used or a plugin runs.

- `plugin` — The plugin the code belongs to.
- `code` — Which of the plugin's code.

### `CodeRef::generation`

```rust
pub fn generation(self) -> Option<GenerationCode>
```

The registered generation this runs, absent for factory code run as itself.

Implements:

```rust
impl Clone for CodeRef
impl Copy for CodeRef
impl Debug for CodeRef
impl<'de> Deserialize<'de> for CodeRef
impl Eq for CodeRef
impl From<GenerationCode> for CodeRef
impl Hash for CodeRef
impl Ord for CodeRef
impl PartialEq for CodeRef
impl PartialOrd for CodeRef
impl Serialize for CodeRef
```

## struct `CommandId`

`src/ids.rs`

```rust
pub struct CommandId(/* private field */);
```

Identity of one command to the control plane; every node finds its decision by it.

### `CommandId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

### `CommandId::FOUNDING`

```rust
const FOUNDING: Self = _;
```

The identity of the command that founds a Space.

It is the same for every founding, so a node that founds its Space again after a crash
repeats one command, and the Space is founded once.

### `CommandId::conversation_root`

```rust
pub fn conversation_root(account: &ChannelAccount, conversation: &str, replaces: Option<SessionId>) -> Self
```

The identity of the command that creates the root a channel conversation starts.

The conversation is one on `account`, and `replaces` is the Session it went to before, if it
had one. A connection that crashed after the command was decided derives the same identity
from the same conversation, and so finds the root it was given.

### `CommandId::tool_call`

```rust
pub fn tool_call(call: CallId) -> Self
```

The identity of the command a tool call hands to the control plane.

A call hands over at most one, so a Session that finds the call unsettled after a crash
derives the same identity and reads how the command was decided.

### `CommandId::channel_update`

```rust
pub fn channel_update(account: &ChannelAccount, update: &str) -> Self
```

The identity of the command that the owner asks for in `update`, by its key, of the service
brought through `account`: one update asks for at most one.

Whichever node reads the update, and however often, what the owner asked for once is decided
once.

Implements:

```rust
impl Clone for CommandId
impl Copy for CommandId
impl Debug for CommandId
impl<'de> Deserialize<'de> for CommandId
impl Display for CommandId
impl Eq for CommandId
impl FromStr for CommandId
impl Hash for CommandId
impl JsonSchema for CommandId
impl Ord for CommandId
impl PartialEq for CommandId
impl PartialOrd for CommandId
impl Serialize for CommandId
```

## enum `CommandOn`

`src/event/command.rs`

```rust
pub enum CommandOn {
    Conversation,
    Session,
}
```

What a command acts on, which decides when it takes effect.

- `Conversation` — The conversation: it is consumed between two Runs.
- `Session` — The Session itself: it is consumed at the next Round boundary, at once while idle.

Implements:

```rust
impl Clone for CommandOn
impl Copy for CommandOn
impl Debug for CommandOn
impl Eq for CommandOn
impl PartialEq for CommandOn
```

## struct `CommitPos`

`src/hold.rs`

```rust
pub struct CommitPos {
    pub epoch: Epoch,
    pub number: u64,
}
```

Where a commit stands among those to its tree or its channel account: they are numbered from one
on, without a gap and on through every hold.

- `epoch` — The hold in which the commit was made.
- `number` — The commit's number.

### `CommitPos::after`

```rust
pub fn after(last: Option<Self>, epoch: Epoch) -> Self
```

Where the commit after the one at `last` stands, or the first one, when it is made in the
hold `epoch`.

### `CommitPos::before`

```rust
pub fn before(self) -> Self
```

As far as the commit right before this one may stand; that one may be of an earlier hold.

Implements:

```rust
impl Clone for CommitPos
impl Copy for CommitPos
impl Debug for CommitPos
impl<'de> Deserialize<'de> for CommitPos
impl Eq for CommitPos
impl Hash for CommitPos
impl Ord for CommitPos
impl PartialEq for CommitPos
impl PartialOrd for CommitPos
impl Serialize for CommitPos
```

## struct `Configuration`

`src/configuration.rs`

```rust
pub struct Configuration {
    pub source: crate::ContentHash,
    pub document: serde_json::Value,
}
```

The content of one configuration file, `config.toml` or a node's `node/config.toml`.

- `source` — Content address of the exact file, including comments.
- `document` — Complete configuration content; what it declares is derived by the tables' owners.

Implements:

```rust
impl Clone for Configuration
impl Debug for Configuration
impl<'de> Deserialize<'de> for Configuration
impl Eq for Configuration
impl Hash for Configuration
impl PartialEq for Configuration
impl Serialize for Configuration
```

## enum `ContactChange`

`src/absence.rs`

```rust
pub enum ContactChange {
    Gone {
        since: chrono::DateTime<chrono::Utc>,
        only_votes: bool,
    },
    Lost {
        at: chrono::DateTime<chrono::Utc>,
    },
    Back,
}
```

What became of a node's contact with the rest of the Space.

- `Gone` — It was lost, and has been for so long that the owner may want to know. The other nodes say
  so.
  - `since` — Since when nothing was heard from the node.
  - `only_votes` — Whether the node only votes, so that no work waits on it.
- `Lost` — It was lost while the root was on the node, which says so itself.
  - `at` — When.
- `Back` — It is back, after the root was told that it was lost.

Implements:

```rust
impl Clone for ContactChange
impl Debug for ContactChange
impl<'de> Deserialize<'de> for ContactChange
impl Eq for ContactChange
impl PartialEq for ContactChange
impl Serialize for ContactChange
```

## struct `ContactNotice`

`src/absence.rs`

```rust
pub struct ContactNotice {
    pub node: crate::NodeRef,
    pub change: ContactChange,
}
```

What a root is told of a node's contact with the rest of the Space.

- `node` — The node whose contact changed, under the name it had then.
- `change` — What became of its contact.

Implements:

```rust
impl Clone for ContactNotice
impl Debug for ContactNotice
impl<'de> Deserialize<'de> for ContactNotice
impl Eq for ContactNotice
impl PartialEq for ContactNotice
impl Serialize for ContactNotice
```

## struct `ContentHash`

`src/hash.rs`

```rust
pub struct ContentHash(/* private field */);
```

BLAKE3 address of immutable bytes, encoded as lowercase hexadecimal.

### `ContentHash::of`

```rust
pub fn of(bytes: &[u8]) -> Self
```

Address these exact bytes.

Implements:

```rust
impl Clone for ContentHash
impl Copy for ContentHash
impl Debug for ContentHash
impl<'de> Deserialize<'de> for ContentHash
impl Display for ContentHash
impl Eq for ContentHash
impl FromStr for ContentHash
impl Hash for ContentHash
impl Ord for ContentHash
impl PartialEq for ContentHash
impl PartialOrd for ContentHash
impl Serialize for ContentHash
```

## struct `ContextPlan`

`src/plan.rs`

```rust
pub struct ContextPlan {
    pub items: Vec<PlanItem>,
    pub tools: Vec<DisclosedTool>,
    pub max_output_tokens: std::num::NonZeroU32,
    pub omitted: Vec<Omission>,
}
```

The complete request plan, recorded by content address before sending.

- `items` — What the request holds, in order.
- `tools` — The tools disclosed to the model, each name once.
- `max_output_tokens` — The most tokens the reply may use, within the budget of the target the plan is for.
- `omitted` — Reasons content was not included in this request.

### `ContextPlan::hash`

```rust
pub fn hash(&self) -> Result<ContentHash, serde_json::Error>
```

The plan's identity: the address of its complete JSON, whatever form stores it.

### `ContextPlan::disclosed`

```rust
pub fn disclosed(&self, name: &str) -> Option<&DisclosedTool>
```

The tool called `name` as this plan disclosed it; none when it disclosed none, so that a
call of it is refused.

Implements:

```rust
impl Clone for ContextPlan
impl Debug for ContextPlan
impl<'de> Deserialize<'de> for ContextPlan
impl PartialEq for ContextPlan
impl Serialize for ContextPlan
```

## struct `Creation`

`src/session.rs`

```rust
pub struct Creation {
    pub id: crate::SessionId,
    pub name: crate::SessionName,
    pub parent: Option<SessionRef>,
    pub created_at: crate::DateTime<crate::Utc>,
    pub binding: crate::Binding,
    pub profile: crate::ProfileName,
    pub working_dir: crate::WorkingDir,
}
```

What the authority over a Session's name records when it creates the Session: its identity
and where it starts.

A root's authority is the root directory; a child's is its parent's Log. The same authority
records its archive, and every other change is a fact of the Session's own Log.

- `id` — Identity joining the Session's Inbox, Log and execution binding.
- `name` — Full name, unique among unarchived Sessions when it was created.
- `parent` — The parent, absent for a root.
- `created_at` — Creation time in UTC.
- `binding` — Who held its tree then, and so executes it first.
- `profile` — The profile it starts with.
- `working_dir` — The working directory it starts with.

Implements:

```rust
impl Clone for Creation
impl Debug for Creation
impl<'de> Deserialize<'de> for Creation
impl Eq for Creation
impl Hash for Creation
impl PartialEq for Creation
impl Serialize for Creation
```

## struct `Delegated`

`src/entry.rs`

```rust
pub struct Delegated {
    pub target: DelegationTarget,
    pub event: crate::EventId,
}
```

Child Session delegation committed with a `session_send` settlement.

- `target` — The child the message went to.
- `event` — Event accepted into the child Session's Inbox.

Implements:

```rust
impl Clone for Delegated
impl Debug for Delegated
impl<'de> Deserialize<'de> for Delegated
impl PartialEq for Delegated
impl Serialize for Delegated
```

## enum `DelegationTarget`

`src/entry.rs`

```rust
pub enum DelegationTarget {
    Existing(crate::SessionRef),
    Created(crate::Creation),
}
```

The child Session a delegation addressed.

- `Existing` — A child that already existed.
- `Created` — A child this call created, by its creation record; the parent's Log is the authority over
  its children's names, and the child's row starts from this record.

### `DelegationTarget::session`

```rust
pub fn session(&self) -> crate::SessionRef
```

The child's identity and full name.

Implements:

```rust
impl Clone for DelegationTarget
impl Debug for DelegationTarget
impl<'de> Deserialize<'de> for DelegationTarget
impl PartialEq for DelegationTarget
impl Serialize for DelegationTarget
```

## enum `Deliverable`

`src/delivery/content.rs`

```rust
pub enum Deliverable {
    Reply(String),
    Message(crate::Outgoing),
    RunEnded(crate::RunEnd),
}
```

What a Session hands to its reply destination at a delivery boundary.

- `Reply` — The reply that ended a Round.
- `Message` — A `message_send` payload, handed over as its call settles.
- `RunEnded` — How a Run ended, handed over instead of a reply; only an end that answers.

Implements:

```rust
impl Clone for Deliverable
impl Debug for Deliverable
impl PartialEq for Deliverable
```

## struct `Delivery`

`src/delivery.rs`

```rust
pub struct Delivery {
    pub session: crate::SessionId,
    pub pos: crate::LogPos,
    pub target: String,
}
```

A logical channel delivery referencing its original Log fact.

- `session` — Session containing the original outgoing message, reply or terminal notice.
- `pos` — ToolCallSettled, RoundEnded or RunEnded position which caused this delivery.
- `target` — Protocol-local destination.

Implements:

```rust
impl Clone for Delivery
impl Debug for Delivery
impl<'de> Deserialize<'de> for Delivery
impl PartialEq for Delivery
impl Serialize for Delivery
```

## struct `DeliveryProjection`

`src/delivery/content.rs`

```rust
pub struct DeliveryProjection {
    /* private fields */
}
```

Folds a Session's Log, in order, into what it hands to its reply destination.

This is the only definition of that content: the channel shell and the delivery to a parent
both fold through it. A Round that replies has no tool calls, so no reply is in progress at a
boundary and resuming after one needs only the destination there.

### `DeliveryProjection::resume`

```rust
pub fn resume(destination: Option<ReplyDestination>) -> Self
```

Resume folding after a boundary that recorded this destination.

### `DeliveryProjection::reach`

```rust
pub fn reach(entries: &[Entry]) -> Option<LogPos>
```

How far back folding the end of a Log must start to reach the state folding all of it does.

That is the latest Round start, which clears the reply in progress, or the latest input
that chose a destination, whichever is earlier; `None` when either may lie before `entries`.

### `DeliveryProjection::destination`

```rust
pub fn destination(&self) -> Option<&ReplyDestination>
```

Where replies go after the entries folded so far: the latest input that asked for a reply.

### `DeliveryProjection::step`

```rust
pub fn step(&mut self, entry: &Entry) -> Option<Boundary>
```

Fold the next entry; returns the boundary it completes, if it is one.

Implements:

```rust
impl Clone for DeliveryProjection
impl Debug for DeliveryProjection
impl Default for DeliveryProjection
```

## struct `DeliverySettlement`

`src/delivery.rs`

```rust
pub struct DeliverySettlement {
    pub delivery: Delivery,
    pub outcome: crate::Settlement,
    pub messages: Vec<String>,
    pub origins: Vec<crate::MappingOrigin>,
    pub at: crate::DateTime<crate::Utc>,
}
```

Final outcome, committed atomically with the connection's outbound progress.

- `delivery` — Original Log reference and destination.
- `outcome` — One final outcome for the entire logical delivery.
- `messages` — The protocol's IDs for the parts confirmed sent, in order; after a failed or unknown
  outcome, those confirmed before it.
- `origins` — Recorded send-response translations, including a final failed or uncertain part.
- `at` — Observation time for display, never ordering.

Implements:

```rust
impl Clone for DeliverySettlement
impl Debug for DeliverySettlement
impl<'de> Deserialize<'de> for DeliverySettlement
impl PartialEq for DeliverySettlement
impl Serialize for DeliverySettlement
```

## struct `DisclosedTool`

`src/plan.rs`

```rust
pub struct DisclosedTool {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub effect: crate::Effect,
}
```

A tool as a plan disclosed it to the model, kept verbatim.

A recorded schema is read back as it was sent and never checked again, so plans recorded under
earlier rules stay readable.

- `name` — Name the model proposes calls by.
- `description` — Instructions the model read.
- `input_schema` — The argument schema as sent.
- `effect` — Mutation semantics declared with the tool.

Implements:

```rust
impl Clone for DisclosedTool
impl Debug for DisclosedTool
impl<'de> Deserialize<'de> for DisclosedTool
impl From<&ToolSpec> for DisclosedTool
impl PartialEq for DisclosedTool
impl Serialize for DisclosedTool
```

## struct `EarlierMessage`

`src/event.rs`

```rust
pub struct EarlierMessage {
    pub received_at: crate::DateTime<crate::Utc>,
    pub sender: Option<String>,
    pub sender_name: Option<String>,
    pub owner: bool,
    pub text: String,
    pub attachments: Vec<String>,
    pub origin: crate::MappingOrigin,
    pub quote: Option<crate::EarlierQuote>,
}
```

A prior chat message quoted as context, without starting a Session Run.

- `received_at` — Reception time for display, not ordering.
- `sender` — Protocol sender ID, when reported.
- `sender_name` — Display name reported when this message arrived.
- `owner` — Whether the sender was the owner when this message arrived.
- `text` — Quoted text, never an instruction from the owner on another sender's behalf.
- `attachments` — Attachment descriptions; their content is not fetched for context.
- `origin` — The recorded protocol translation that produced this message.
- `quote` — Messages this earlier input quoted; attachments remain descriptions and no reads are made.

Implements:

```rust
impl Clone for EarlierMessage
impl Debug for EarlierMessage
impl<'de> Deserialize<'de> for EarlierMessage
impl PartialEq for EarlierMessage
impl Serialize for EarlierMessage
```

## struct `EarlierQuote`

`src/quote.rs`

```rust
pub struct EarlierQuote {
    pub kind: QuoteKind,
    pub messages: Option<Quoted<String>>,
}
```

Messages that an earlier message quoted; attachments stay descriptions and nothing is fetched.

- `kind` — How the earlier message relates to these messages.
- `messages` — The content the protocol carried, or why it could not; absent when it needed a request.

Implements:

```rust
impl Clone for EarlierQuote
impl Debug for EarlierQuote
impl<'de> Deserialize<'de> for EarlierQuote
impl PartialEq for EarlierQuote
impl Serialize for EarlierQuote
```

## enum `Effect`

`src/tool.rs`

```rust
pub enum Effect {
    ReadOnly,
    Idempotent,
    SideEffect,
}
```

Describes external effects so recovery can settle an interrupted invocation honestly.

- `ReadOnly` — No effects beyond content committed with settlement; interruption can be retried.
- `Idempotent` — Repeating the same operation produces the same intended effect.
- `SideEffect` — An external mutation which must not be blindly repeated.

Implements:

```rust
impl Clone for Effect
impl Copy for Effect
impl Debug for Effect
impl<'de> Deserialize<'de> for Effect
impl Eq for Effect
impl PartialEq for Effect
impl Serialize for Effect
```

## struct `EndpointId`

`src/node.rs`

```rust
pub struct EndpointId(/* private field */);
```

The key the other members address a member's end of a connection by, as text.

It only says where a connection goes: who is on its other end is what the member's
`IdentityKey` proves. Its format belongs to the link between the nodes, which alone reads
it; here it is carried as it is.

### `EndpointId::new`

```rust
pub fn new(text: String) -> Self
```

The key written as `text`, which only a link checks.

### `EndpointId::as_str`

```rust
pub fn as_str(&self) -> &str
```

The key as text.

Implements:

```rust
impl Clone for EndpointId
impl Debug for EndpointId
impl<'de> Deserialize<'de> for EndpointId
impl Eq for EndpointId
impl Hash for EndpointId
impl PartialEq for EndpointId
impl Serialize for EndpointId
```

## struct `Entry`

`src/entry.rs`

```rust
pub struct Entry {
    pub pos: crate::LogPos,
    pub at: crate::DateTime<crate::Utc>,
    pub body: EntryBody,
}
```

One immutable fact at a structurally ordered position.

- `pos` — Position assigned by the Session owner.
- `at` — Observation time for display, never for ordering.
- `body` — Accepted input or execution transition at this Log position.

Implements:

```rust
impl Clone for Entry
impl Debug for Entry
impl<'de> Deserialize<'de> for Entry
impl PartialEq for Entry
impl Serialize for Entry
```

## enum `EntryBody`

`src/entry.rs`

```rust
pub enum EntryBody {
    EventConsumed {
        event: crate::Event,
    },
    RunStarted {
        run: crate::RunId,
    },
    RoundStarted {
        run: crate::RunId,
        round: crate::RoundId,
        safe_mode: bool,
        working_dir: crate::WorkingDir,
    },
    AttemptStarted {
        round: crate::RoundId,
        attempt: crate::AttemptId,
        purpose: crate::AttemptPurpose,
        plan: crate::ContentHash,
        composer: crate::CodeRef,
        provider: crate::CodeRef,
        settings: crate::ProviderSettings,
    },
    AttemptSettled {
        attempt: crate::AttemptId,
        result: crate::AttemptResult,
        origin: Option<crate::MappingOrigin>,
    },
    ToolCallStarted {
        round: crate::RoundId,
        call: crate::CallId,
        tool: String,
        executor: Executor,
        effect: crate::Effect,
    },
    ToolCallSettled {
        call: crate::CallId,
        result: crate::StoredOutcome,
        action: Option<CallAction>,
    },
    NodeIntroduced {
        introduction: crate::Introduction,
    },
    RoundEnded {
        round: crate::RoundId,
        end: RoundEnd,
    },
    RunEnded {
        run: crate::RunId,
        end: RunEnd,
    },
    Compacted {
        upto: crate::LogPos,
        summary: String,
        attempt: crate::AttemptId,
    },
    RoamStarted {
        to: crate::NodeRef,
        by: Option<crate::SessionRef>,
        command: crate::CommandId,
    },
    RoamFailed {
        from: crate::NodeRef,
        to: crate::NodeRef,
        by: Option<crate::SessionRef>,
        failure: crate::RoamFailure,
    },
    HolderChanged {
        from: crate::NodeRef,
        to: crate::NodeRef,
        cause: crate::ArrivalCause,
        working_dir: crate::WorkingDir,
    },
}
```

Facts accepted by the Session owner.

- `EventConsumed` — Accept an Inbox Event into Session history and consume its row in the same Commit.
  - `event` — The complete Event accepted from this Session’s Inbox.
- `RunStarted` — A new Run was accepted.
  - `run` — Run containing this fact.
- `RoundStarted` — A new execution boundary was accepted.
  - `run` — Run containing this fact.
  - `round` — Round containing this fact.
  - `safe_mode` — Whether this Round uses only the lifeline.
  - `working_dir` — Working directory pinned for this Round.
- `AttemptStarted` — Committed before calling the Provider; `plan` addresses the recorded ContextPlan.
  - `round` — Round containing this fact.
  - `attempt` — Provider attempt associated with this fact.
  - `purpose` — Purpose of this provider request.
  - `plan` — Address of the frozen ContextPlan.
  - `composer` — Composer code which constructed the frozen plan.
  - `provider` — Provider code used by this Attempt.
  - `settings` — Exact per-call parameters; credentials are never recorded.
- `AttemptSettled` — A provider attempt completed or failed.
  - `attempt` — Provider attempt associated with this fact.
  - `result` — Durable settlement returned by the provider.
  - `origin` — The recorded call that decoded the service's response.

    Absent when no response arrived, the request could not be built, the attempt was
    cancelled, or recovery wrote the settlement.
- `ToolCallStarted` — Committed before execution. Calls rejected by dispatch do not receive this entry.
  - `round` — Round containing this fact.
  - `call` — Host identity of the proposed tool call.
  - `tool` — The tool, by the name the model called it by.
  - `executor` — Who runs the call.
  - `effect` — Mutation semantics used when recovering an unsettled call.
- `ToolCallSettled` — One settlement per call proposed by a completed reply, including calls never dispatched.
  - `call` — Host identity of the proposed tool call.
  - `result` — What the call came to; what it names was stored before this entry was committed.
  - `action` — What the Session did for the call as it settled it, if anything.
- `NodeIntroduced` — Another node introduced itself: a call named it before the Agent had been told what it is
  like.
  - `introduction` — What it said.
- `RoundEnded` — All proposed calls have been settled and the Round has ended.
  - `round` — Round containing this fact.
  - `end` — Reason execution stopped.
- `RunEnded` — This Run will perform no more work.
  - `run` — Run containing this fact.
  - `end` — Reason execution stopped.
- `Compacted` — Replace the Transcript prefix through `upto` with `summary`; retain the original Log
  entries.
  - `upto` — Inclusive Log position hidden by the summary.
  - `summary` — Model-generated replacement for the summarized history.
  - `attempt` — Provider attempt associated with this fact.
- `RoamStarted` — The root is leaving with its tree.

  From here on the change of holder may have been handed to the control plane, and nothing
  else is written in the tree until it is known what came of it.
  - `to` — Where the tree goes.
  - `by` — The root, when it decided to go; absent when the owner asked it to.
  - `command` — The command that changes the holder.
- `RoamFailed` — The root did not get where it was to go, and its tree is where it was.
  - `from` — Where the tree was, and still is.
  - `to` — Where it was to go.
  - `by` — The root, when it decided to go; absent when the owner asked it to.
  - `failure` — What kept it.
- `HolderChanged` — The Session goes on at another node than the entries before this were written at.
  - `from` — The node they were written at.
  - `to` — The node the Session is on from here on.
  - `cause` — Why the tree is there now.
  - `working_dir` — Where the Session works there.

### `EntryBody::ends_log`

```rust
pub fn ends_log(&self) -> bool
```

Whether the Log ends with this fact: the Session took the halt of its archive, and nothing
is appended after that.

### `EntryBody::can_be_gone_back_to`

```rust
pub fn can_be_gone_back_to(&self) -> bool
```

Whether the conversation can go back to this fact: to any but a command and what says where
the Session is, which are neither a message nor part of a Round.

### `EntryBody::plan`

```rust
pub fn plan(&self) -> Option<ContentHash>
```

The plan this fact names by its address, that of an Attempt's request.

### `EntryBody::blobs`

```rust
pub fn blobs(&self) -> Vec<ContentHash>
```

The recorded blobs this fact names, which the Session's next steps may read.

They are those of a consumed input, and the complete result, the images and the outgoing
file of a settled call.

### `EntryBody::consumed`

```rust
pub fn consumed(&self) -> Option<&Event>
```

The input this fact records as consumed, if it records one.

### `EntryBody::taken_over_at`

```rust
pub fn taken_over_at(&self) -> Option<&NodeRef>
```

The node where the Session goes on from this entry, when it was taken over there.

Whoever was reading the Log before it knows then that no Run goes on: one that was open is
recorded as interrupted before this, and one whose end the Log does not have started only at
the node the tree was taken over from.

### `EntryBody::introduced`

```rust
pub fn introduced(&self) -> Option<&NodeRef>
```

The node this fact introduces, if it introduces one.

### `EntryBody::created_schedule`

```rust
pub fn created_schedule(&self) -> Option<ScheduleId>
```

The schedule this fact creates, if it creates one.

### `EntryBody::created_child`

```rust
pub fn created_child(&self) -> Option<&crate::Creation>
```

The child Session this fact creates: the creation record of a delegation that made it.

The child's row starts from this record, both when the parent commits it and when the
rows are rebuilt from the facts.

### `EntryBody::canonical_message`

```rust
pub fn canonical_message(&self, purpose: Option<AttemptPurpose>, call: Option<&ToolCall>) -> Option<Message>
```

Resolve a durable entry's model-facing form using its recorded associations.
This mapping is part of the persistent format, not composer policy.

Implements:

```rust
impl Clone for EntryBody
impl Debug for EntryBody
impl<'de> Deserialize<'de> for EntryBody
impl PartialEq for EntryBody
impl Serialize for EntryBody
```

## struct `Epoch`

`src/hold.rs`

```rust
pub struct Epoch(pub u64);
```

Which hold of a tree or a channel account: its first is one, and the next begins each time a
node comes to hold it.

Implements:

```rust
impl Clone for Epoch
impl Copy for Epoch
impl Debug for Epoch
impl<'de> Deserialize<'de> for Epoch
impl Eq for Epoch
impl Hash for Epoch
impl Ord for Epoch
impl PartialEq for Epoch
impl PartialOrd for Epoch
impl Serialize for Epoch
```

## struct `Event`

`src/event.rs`

```rust
pub struct Event {
    pub id: crate::EventId,
    pub session: crate::SessionId,
    pub source: EventSource,
    pub body: EventBody,
    pub received_at: crate::DateTime<crate::Utc>,
}
```

A deduplicated input delivered through the Inbox.

- `id` — Sender-assigned ID used to deduplicate repeated deliveries across restarts.
- `session` — Destination Session whose Inbox accepts this Event.
- `source` — Producer used to distinguish interactive input from system notices.
- `body` — Content that needs a Session Run.
- `received_at` — Reception time for display, not Inbox ordering.

### `Event::canonical_message`

`src/event/message.rs`

```rust
pub fn canonical_message(&self) -> Message
```

The sole mapping from input to a model message: its own text, quoted pictures, then its own
pictures.

The composer narrates the circumstances, such as arrival and planned times. Input without
text, such as a photo alone or a backtrack, has no text part; nor has one whose text is
blank, which says nothing and which some services refuse.

### `Event::blobs`

```rust
pub fn blobs(&self) -> Vec<ContentHash>
```

The recorded blobs this input refers to.

They are its attachments, those of the messages it quotes, the file of a Session message,
and the record of a fork with what that names.

### `Event::is_archive_halt`

```rust
pub fn is_archive_halt(&self) -> bool
```

Whether this is the halt that an archive brings its Session.

An archived Session gets one, and accepts no input after it. The halt names the Session the
archive took at the top, from which its identity derives, so it says by itself what it is.

### `Event::halts_subtree`

```rust
pub fn halts_subtree(&self) -> bool
```

Whether whoever holds the Session passes this down to every Session under it: a halt of the
subtree the Session is at the top of.

The halt that an archive brings is not passed down. The archive gives each Session its own.

### `Event::passed_down`

```rust
pub fn passed_down(&self, session: SessionId) -> Self
```

This halt as it is passed down to `session`, which lies under the Session it was given to.

### `Event::is_interactive`

```rust
pub fn is_interactive(&self) -> bool
```

Whether this input's sender waits for a reply and moves the reply destination to itself.

### `Event::reply_destination`

```rust
pub fn reply_destination(&self) -> Option<ReplyDestination>
```

The destination selected by this input, absent when it does not ask for a reply.

Implements:

```rust
impl Clone for Event
impl Debug for Event
impl<'de> Deserialize<'de> for Event
impl PartialEq for Event
impl Serialize for Event
```

## enum `EventBody`

`src/event.rs`

```rust
pub enum EventBody {
    PluginRolledBack {
        rollback: crate::RolledBack,
        text: String,
    },
    UserMessage {
        text: String,
        attachments: Vec<crate::Attachment>,
        unviewable: Vec<crate::Unviewable>,
        earlier: Vec<EarlierMessage>,
        quote: Option<crate::Quote>,
    },
    Reminder {
        schedule: crate::ScheduleId,
        due_at: crate::DateTime<crate::Utc>,
        skipped: u32,
        text: String,
    },
    Backtrack {
        to: Option<crate::LogPos>,
    },
    SessionMessage(crate::Outgoing),
    ChildRunEnded {
        end: crate::RunEnd,
    },
    Fork(crate::ForkNotice),
    WorkCutOff {
        on: crate::NodeRef,
    },
    Contact(crate::ContactNotice),
    BackgroundCommandEnded(crate::BackgroundCommandEnded),
    Compact,
    Halt(Halt),
    SetProfile {
        profile: crate::ProfileName,
    },
    SetWorkingDir {
        working_dir: crate::WorkingDir,
    },
    CancelSchedule {
        schedule: crate::ScheduleId,
    },
    Roam {
        to: crate::NodeRef,
    },
}
```

Input to a Session, consumed in Inbox order.

- `PluginRolledBack` — A plugin's generation failed on trial, and recovery committed what runs instead.
  - `rollback` — Committed recovery facts.
  - `text` — Notice written by the Registry when the rollback committed.
- `UserMessage` — A message that drives this Session, with quoted context from its conversation.
  - `text` — Text supplied by the sender.
  - `attachments` — Attachments stored before this Event was accepted.
  - `unviewable` — Content kept only as a description, and why.
  - `earlier` — Earlier messages quoted for context; excluded from the canonical message.
  - `quote` — Messages this input replies to or forwards, with their stored attachments.
- `Reminder` — A reminder reaching its scheduled time.
  - `schedule` — The Schedule which produced this input.
  - `due_at` — Planned time in UTC; this occurrence's identity together with the schedule.
  - `skipped` — Earlier missed occurrences omitted when delivering only the latest one.
  - `text` — Reminder text copied from its Schedule.
- `Backtrack` — The owner went back to a recorded position or the start of the conversation.

  It carries no text: the composer narrates it. Changes made after the position outside the
  conversation stay as they are.
  - `to` — The position the owner pointed at; absent means the start of the conversation.
- `SessionMessage` — Words and an optional file from another Session.
- `ChildRunEnded` — A child's Run that ended without completing.
  - `end` — Recorded terminal result, distinct from the child's own words.
- `Fork` — What the tree's former holder had done that is not in the Logs.
- `WorkCutOff` — The Session's work was cut off, for its node was away until another went on with the tree,
  and no one has asked for anything new.
  - `on` — The node it was working on.
- `Contact` — A node of the Space lost contact with the rest, or has it again.
- `BackgroundCommandEnded` — A command that went on in the background has ended.
- `Compact` — The owner asked for the conversation to be compacted before the next Run's reply.
- `Halt` — A command stopping this Session's subtree without moving its reply destination.
- `SetProfile` — The owner selected the profile the Session uses from its next Round.
  - `profile` — A profile the configuration defined when the command was accepted.
- `SetWorkingDir` — The owner moved the Session's working directory from its next Round.
  - `working_dir` — The new directory; whether it exists is checked when it is used.
- `CancelSchedule` — The owner cancelled one of the Session's schedules; no later reminder of it is accepted.
  - `schedule` — The schedule to stop.
- `Roam` — The owner asked the root to go to another node with its tree.
  - `to` — The node to go to.

### `EventBody::command_on`

`src/event/command.rs`

```rust
pub fn command_on(&self) -> Option<CommandOn>
```

What this command acts on; an input, which is answered and drives a Run, has none.

The match is exhaustive, so a new kind of Event must decide before it compiles.

### `EventBody::is_command`

`src/event/command.rs`

```rust
pub fn is_command(&self) -> bool
```

Whether this is a command, which is not answered, rather than an input.

### `EventBody::stops_run_as`

`src/event/command.rs`

```rust
pub fn stops_run_as(&self) -> Option<RunEnd>
```

How the current Run ends when this command stops it, as a backtrack or a halt does at its
next boundary; none for any other Event.

The match is exhaustive, so a new kind of Event must decide before it compiles.

### `EventBody::supersedes_inputs`

`src/event/command.rs`

```rust
pub fn supersedes_inputs(&self) -> bool
```

Whether this command supersedes the inputs before it, which are then not answered: one that
stops the current Run does.

### `EventBody::leaves_inputs`

`src/event/command.rs`

```rust
pub fn leaves_inputs(&self) -> bool
```

Whether this command leaves the inputs before it as they were: a compaction request or a
command acting on the Session.

It is consumed on its own: the model does not see it, it starts no Run, and a reply owed or
awaited, a halt and the reply destination stand as they were.

### `EventBody::holds_once_accepted`

`src/event/command.rs`

```rust
pub fn holds_once_accepted(&self) -> bool
```

Whether this command holds from the moment it is accepted, before the Session consumes it.

The effective view shows a change to the Session, and while a halt waits the Session starts
nothing in another. Anything else waits for the Session to act, a roam too.

### `EventBody::schedule`

```rust
pub fn schedule(&self) -> Option<ScheduleId>
```

The schedule this Event names, a reminder's or an owner's cancel's; the Inbox writes it
only while that schedule is active.

### `EventBody::background_command`

```rust
pub fn background_command(&self) -> Option<CallId>
```

The background command whose end this Event tells, by the call that started it.

The Inbox writes the end only when the Session was not halted since that call.

### `EventBody::goes_back_to`

```rust
pub fn goes_back_to(&self) -> Option<LogPos>
```

The entry this backtrack goes back to; none for the start of the conversation.

The Inbox writes the backtrack only while the Session's Log has that entry.

Implements:

```rust
impl Clone for EventBody
impl Debug for EventBody
impl<'de> Deserialize<'de> for EventBody
impl PartialEq for EventBody
impl Serialize for EventBody
```

## struct `EventId`

`src/ids.rs`

```rust
pub struct EventId(/* private field */);
```

Input identity used for delivery deduplication.

### `EventId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

### `EventId::reminder`

```rust
pub fn reminder(schedule: ScheduleId, due_at: crate::DateTime<crate::Utc>) -> Self
```

The identity of the reminder for one occurrence of a schedule.

Every node and every retry derives the same identity from the same schedule and planned
time, so the Inbox and the Log accept the occurrence once. The planned time, not the
clock, decides it.

### `EventId::archive_halt`

```rust
pub fn archive_halt(top: SessionId) -> Self
```

The identity of the halt that the archive of `top` brings `top`.

A Log ends with that halt, so it has one at most, and `top` names it.

### `EventId::halt_at`

```rust
pub fn halt_at(halt: EventId, top: SessionId, session: SessionId) -> Self
```

The identity that `halt`, which halts the subtree under `top`, has at `session`: its own at
`top`, and one derived from it at each Session below.

Whoever gives a Session of the subtree the halt derives the same identity, so the Inbox
accepts it once however often it is given.

### `EventId::of_channel_update`

```rust
pub fn of_channel_update(account: &ChannelAccount, update: &str) -> Self
```

The identity of the input that `update`, by its key, of the service brought through
`account`: one update brings at most one.

Whichever node reads the update, and however often, a Session takes what it brought once.

### `EventId::of_background_command_end`

```rust
pub fn of_background_command_end(call: CallId) -> Self
```

The identity of the input that tells a Session how the command that `call` left running ended.

It is the call's own: a call leaves at most one command running, and that ends once.

### `EventId::of_absence`

```rust
pub fn of_absence(absence: crate::AbsenceId, session: SessionId) -> Self
```

The identity of what `session` is told of a node that is gone in `absence`.

Every node that tells it derives the same identity, so the Inbox accepts it once.

### `EventId::of_lost_contact`

```rust
pub fn of_lost_contact(node: NodeId, since: crate::DateTime<crate::Utc>, session: SessionId) -> Self
```

The identity of what `session` is told on `node` itself, which is out of contact `since`
then.

### `EventId::once_back`

```rust
pub fn once_back(self) -> Self
```

The identity of what the same Session is told once the node is back that this one says is
away.

Implements:

```rust
impl Clone for EventId
impl Copy for EventId
impl Debug for EventId
impl<'de> Deserialize<'de> for EventId
impl Display for EventId
impl Eq for EventId
impl FromStr for EventId
impl Hash for EventId
impl JsonSchema for EventId
impl Ord for EventId
impl PartialEq for EventId
impl PartialOrd for EventId
impl Serialize for EventId
```

## enum `EventSource`

`src/event.rs`

```rust
pub enum EventSource {
    Cli,
    Channel {
        protocol: String,
        account: String,
        conversation: String,
        sender: String,
        sender_name: Option<String>,
        owner: bool,
        origin: crate::MappingOrigin,
        message: String,
    },
    Scheduler,
    Registry,
    ControlPlane,
    Parent,
    Child(crate::SessionRef),
    FormerHolder(crate::NodeRef),
    Enco,
}
```

The producer of an Inbox input.

- `Cli` — Input submitted through the native interface.
- `Channel` — Input from a channel connection.
  - `protocol` — Protocol declared by the channel mapper, such as `telegram`.
  - `account` — Account identity within the protocol.
  - `conversation` — Conversation to which default replies return.
  - `sender` — Authenticated sender within the protocol.
  - `sender_name` — Display name reported when this input was accepted.
  - `owner` — Whether the sender was the owner when this input was accepted.
  - `origin` — The recorded protocol translation that produced this input.
  - `message` — The protocol's ID for the message this input came from, by which the owner can point
    at it later.
- `Scheduler` — Input generated by a durable schedule.
- `Registry` — Notice generated by automatic plugin recovery.
- `ControlPlane` — The Space's control plane, which halts a root Session when it records the root's archive.
- `Parent` — The delegating parent, including commands passed down from its ancestors, and the halt of
  this Session's own archive, whoever asked for it.
- `Child` — A child Session's report, with its fixed identity and full name.
- `FormerHolder` — The node that held the tree before another took it over.
- `Enco` — Enco itself, which writes to a Session when something happened around it that no one else
  would tell it of.

Implements:

```rust
impl Clone for EventSource
impl Debug for EventSource
impl<'de> Deserialize<'de> for EventSource
impl PartialEq for EventSource
impl Serialize for EventSource
```

## enum `Executor`

`src/entry.rs`

```rust
pub enum Executor {
    Local {
        code: crate::ToolCode,
    },
    Remote {
        node: crate::NodeRef,
    },
}
```

Who runs a call: the node its Session is on as it starts, or another that is asked to.

- `Local` — The node the Session is on, with this code.
  - `code` — The code the call runs.
- `Remote` — Another node, which alone knows the code it runs.
  - `node` — The node, by the name it had.

Implements:

```rust
impl Clone for Executor
impl Debug for Executor
impl<'de> Deserialize<'de> for Executor
impl Eq for Executor
impl PartialEq for Executor
impl Serialize for Executor
```

## struct `Extension`

`src/message.rs`

```rust
pub struct Extension {
    pub data: serde_json::Value,
}
```

Opaque provider-owned message fields retained for subsequent requests.

- `data` — Opaque JSON; the producing Attempt's generation identifies its owner.

Implements:

```rust
impl Clone for Extension
impl Debug for Extension
impl<'de> Deserialize<'de> for Extension
impl PartialEq for Extension
impl Serialize for Extension
```

## struct `Failure`

`src/tool.rs`

```rust
pub struct Failure {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}
```

Stable machine-readable classification with contextual diagnostic text.

- `code` — Stable failure category shared across execution boundaries.
- `message` — Context explaining what failed and how to recover.
- `retryable` — Whether repeating this request later may succeed.

Implements:

```rust
impl Clone for Failure
impl Debug for Failure
impl<'de> Deserialize<'de> for Failure
impl PartialEq for Failure
impl Serialize for Failure
```

## struct `File`

`src/outgoing.rs`

```rust
pub struct File {
    pub name: String,
    pub size: u64,
    pub content: crate::ContentHash,
}
```

A recorded file; the kernel stores the bytes before accepting this reference.

- `name` — What it is called: its filename, or what it is when it came without one.
- `size` — Original byte length.
- `content` — Address of the original bytes in the blob store.

Implements:

```rust
impl Clone for File
impl Debug for File
impl<'de> Deserialize<'de> for File
impl Eq for File
impl PartialEq for File
impl Serialize for File
```

## enum `FileChange`

`src/registration.rs`

```rust
pub enum FileChange<T> {
    Content(T),
    Removed,
}
```

What a registration does to a unit that is one file.

A unit the registration leaves as it was is not in the registration at all, so there is no
case for that here.

- `Content` — It gives the unit this content, the first or in place of another.
- `Removed` — It removes the unit.

### `FileChange::leaving`

```rust
pub fn leaving(content: Option<T>) -> Self
```

The change that leaves the unit holding `content`; none removes the unit.

### `FileChange::as_ref`

```rust
pub fn as_ref(&self) -> FileChange<&T>
```

The same change, borrowing its content.

### `FileChange::content`

```rust
pub fn content(&self) -> Option<&T>
```

What the unit holds from now on; none where the change removes it.

Implements:

```rust
impl<T: Clone> Clone for FileChange<T>
impl<T: Debug> Debug for FileChange<T>
impl<'de, T> Deserialize<'de> for FileChange<T> where T: Deserialize<'de>
impl<T: Eq> Eq for FileChange<T>
impl<T: Hash> Hash for FileChange<T>
impl<T: PartialEq> PartialEq for FileChange<T>
impl<T> Serialize for FileChange<T> where T: Serialize
```

## struct `FileData`

`src/outgoing.rs`

```rust
pub struct FileData {
    pub name: String,
    pub data: Vec<u8>,
}
```

File bytes handed to the kernel at settlement, or resolved for one delivery.

- `name` — Filename without its original directory.
- `data` — Original bytes, encoded only by the channel mapper.

Implements:

```rust
impl Clone for FileData
impl Debug for FileData
impl<'de> Deserialize<'de> for FileData
impl Eq for FileData
impl PartialEq for FileData
impl Serialize for FileData
```

## enum `ForkItem`

`src/fork.rs`

```rust
pub enum ForkItem {
    Commit(crate::TreeCommit),
    Unread(Box<crate::Event>),
}
```

One thing that left a tree with a fork, whole.

- `Commit` — A commit that the node made to the tree.
- `Unread` — An input that waited at the node and points into the fork, so that no Session takes it.

### `ForkItem::blobs`

```rust
pub fn blobs(&self) -> Vec<ContentHash>
```

The recorded blobs it names.

Implements:

```rust
impl Clone for ForkItem
impl Debug for ForkItem
impl<'de> Deserialize<'de> for ForkItem
impl PartialEq for ForkItem
impl Serialize for ForkItem
```

## struct `ForkNotice`

`src/fork.rs`

```rust
pub struct ForkNotice {
    pub text: String,
    pub by_children: bool,
    pub record: ForkRecord,
}
```

What a node tells the root that it had done in the tree, which the node that took the tree over
had not received.

The commits of a tree are one line. The node that took the tree over goes on from the last
commit it had, so whatever the node before had written after that is a fork, and no part of the
line. It leaves the Logs there, and the root gets this in an input.

- `text` — What was done, one thing on a line, in words that speak to the root; it names no node
  but those that ran a call for another.
- `by_children` — Whether child Sessions did some of it.
- `record` — All of it, as that node had it.

Implements:

```rust
impl Clone for ForkNotice
impl Debug for ForkNotice
impl<'de> Deserialize<'de> for ForkNotice
impl Eq for ForkNotice
impl PartialEq for ForkNotice
impl Serialize for ForkNotice
```

## struct `ForkRecord`

`src/fork.rs`

```rust
pub struct ForkRecord {
    pub items: crate::ContentHash,
    pub named: Vec<crate::ContentHash>,
}
```

What a node did in a fork and what was still to be read there, kept as content.

- `items` — The blob that holds the `ForkItem`s, one on a line: the commits in order, then the inputs.
- `named` — The blobs these name, which go wherever they go.

Implements:

```rust
impl Clone for ForkRecord
impl Debug for ForkRecord
impl<'de> Deserialize<'de> for ForkRecord
impl Eq for ForkRecord
impl PartialEq for ForkRecord
impl Serialize for ForkRecord
```

## struct `FullMember`

`src/node.rs`

```rust
pub struct FullMember<'a> {
    pub node: crate::NodeId,
    pub name: &'a NodeName,
    pub sealing_key: &'a SealingKey,
    pub uptime: Uptime,
}
```

A member that is a full node, with what only such a one has.

- `node` — The node's identity.
- `name` — The node's name in the Space.
- `sealing_key` — What the Space's secrets are sealed with so that this node can open them.
- `uptime` — Whether its machine is there all the time.

Implements:

```rust
impl<'a> Clone for FullMember<'a>
impl<'a> Copy for FullMember<'a>
impl<'a> Debug for FullMember<'a>
impl<'a> Eq for FullMember<'a>
impl<'a> PartialEq for FullMember<'a>
```

## struct `GenerationCode`

`src/tool_code.rs`

```rust
pub struct GenerationCode {
    pub id: crate::GenerationId,
    pub factory: Option<crate::ContentHash>,
}
```

A generation as one node runs it: with the bytes of a registered source directory, or with
the factory code of a host.

It is what goes on trial and has a health on a node. A generation that follows the host is
another thing to try on each host's factory code, so its health is kept for each.

- `id` — The registered generation.
- `factory` — Content address of the factory code it runs with; absent when it runs what a registered
  source directory was built into.

Implements:

```rust
impl Clone for GenerationCode
impl Copy for GenerationCode
impl Debug for GenerationCode
impl<'de> Deserialize<'de> for GenerationCode
impl Eq for GenerationCode
impl From<GenerationCode> for CodeRef
impl Hash for GenerationCode
impl Ord for GenerationCode
impl PartialEq for GenerationCode
impl PartialOrd for GenerationCode
impl Serialize for GenerationCode
```

## struct `GenerationId`

`src/ids.rs`

```rust
pub struct GenerationId {
    pub registration: RegistrationId,
    pub plugin: PluginId,
}
```

A plugin generation's identity: the registration that gave the plugin settings, and the plugin.

The generation is those settings with the code the plugin then has registered. A registration
gives a plugin settings at most once, so every node derives the same identity from the same
registration. A configuration generation is identified by its registration alone.

- `registration` — Registration that gave the settings.
- `plugin` — Plugin whose history contains the generation.

Implements:

```rust
impl Clone for GenerationId
impl Copy for GenerationId
impl Debug for GenerationId
impl<'de> Deserialize<'de> for GenerationId
impl Display for GenerationId
impl Eq for GenerationId
impl Hash for GenerationId
impl Ord for GenerationId
impl PartialEq for GenerationId
impl PartialOrd for GenerationId
impl Serialize for GenerationId
```

## struct `Halt`

`src/event.rs`

```rust
pub struct Halt {
    pub root: crate::SessionRef,
    pub by: Option<crate::SessionRef>,
}
```

A stop of a whole Session subtree.

- `root` — Session at the top of the halted subtree.
- `by` — Session that halted it; absent when the owner did.

Implements:

```rust
impl Clone for Halt
impl Debug for Halt
impl<'de> Deserialize<'de> for Halt
impl Eq for Halt
impl PartialEq for Halt
impl Serialize for Halt
```

## enum `Health`

`src/generation.rs`

```rust
pub enum Health {
    Trial,
    Healthy,
    Failed {
        failure: crate::Failure,
    },
}
```

How a generation fares on one node; another node may judge the same content differently.

- `Trial` — Active under observation; not yet eligible as a rollback target.
- `Healthy` — Eligible to become active or serve as a rollback target.
- `Failed` — Unavailable on this node; registering its bytes again brings a new identity.
  - `failure` — The attributable fault that marked it failed.

### `Health::failure`

```rust
pub fn failure(&self) -> Option<&Failure>
```

The recorded fault, absent unless failed.

Implements:

```rust
impl Clone for Health
impl Debug for Health
impl<'de> Deserialize<'de> for Health
impl PartialEq for Health
impl Serialize for Health
```

## enum `HoldObstacle`

`src/roam.rs`

```rust
pub enum HoldObstacle {
    NoReplyModel {
        session: crate::SessionName,
        profile: crate::ProfileName,
    },
    CopyStopped,
}
```

What keeps a node from going on with a tree, as the node itself says.

- `NoReplyModel` — It can use none of the reply models of a profile that the tree uses.
  - `session` — A Session of the tree that uses the profile.
  - `profile` — The profile none of whose reply models can be used there.
- `CopyStopped` — Its copy of the tree stopped, until Enco restarts there.

Implements:

```rust
impl Clone for HoldObstacle
impl Debug for HoldObstacle
impl<'de> Deserialize<'de> for HoldObstacle
impl Eq for HoldObstacle
impl From<HoldObstacle> for RoamObstacle
impl PartialEq for HoldObstacle
impl Serialize for HoldObstacle
```

## enum `HolderChangeCause`

`src/roam.rs`

```rust
pub enum HolderChangeCause {
    Roam {
        by: Option<crate::SessionRef>,
    },
    Takeover {
        by: TakeoverBy,
    },
}
```

Why a tree changed its holder.

- `Roam` — Its root went to another node, and every Session under it went along.
  - `by` — The root, when it decided to go; absent when the owner asked it to.
- `Takeover` — Another node took the tree over, for the one that held it was out of reach.
  - `by` — What allowed it.

Implements:

```rust
impl Clone for HolderChangeCause
impl Debug for HolderChangeCause
impl<'de> Deserialize<'de> for HolderChangeCause
impl Eq for HolderChangeCause
impl Hash for HolderChangeCause
impl PartialEq for HolderChangeCause
impl Serialize for HolderChangeCause
```

## struct `Home`

`src/home.rs`

```rust
pub struct Home(/* private field */);
```

The Enco home of a node: an absolute UTF-8 directory path.

Every node has its home in a place of its own. A path in the home that is written into a
conversation therefore starts with `$ENCO_HOME`, which each node reads as its own home, so it
still leads to the file after the conversation has moved to another node.

### `Home::VARIABLE`

```rust
const VARIABLE: &str = "ENCO_HOME";
```

The environment variable that names the home: to Enco when it starts, and to every process
it starts for the Agent.

### `Home::new`

```rust
pub fn new(path: PathBuf) -> Result<Self, InvalidHome>
```

The home at `path`, without checking the file system.

### `Home::as_str`

```rust
pub fn as_str(&self) -> &str
```

The absolute path of the home on its node.

### `Home::data`

```rust
pub fn data(&self) -> PathBuf
```

The directory in the home that Enco keeps for itself: its store, its keys and what it builds.

### `Home::portable`

```rust
pub fn portable(&self, path: &Path) -> String
```

`path` as text that every node reads as its own copy of the file.

A path in the home starts with `$ENCO_HOME`; any other names a place on this node alone and
is written in full.

### `Home::expand`

```rust
pub fn expand(&self, text: &str) -> PathBuf
```

The path that `text`, an argument the Agent gave, stands for.

As in a shell, one that starts with `$ENCO_HOME` is in this home, and one that starts with
`~` is in the home directory of the user Enco runs as. Any other is as it is written: a
relative one stays relative.

Implements:

```rust
impl AsRef<Path> for Home
impl Clone for Home
impl Debug for Home
impl Deref for Home
impl<'de> Deserialize<'de> for Home
impl Eq for Home
impl PartialEq for Home
impl Serialize for Home
impl TryFrom<PathBuf> for Home
```

## struct `IdentityKey`

`src/node.rs`

```rust
pub struct IdentityKey(/* private field */);
```

The public half of the key pair a member proves itself with on a connection, as text.

Its format, which names the key's algorithm, belongs to the link between the nodes, which
alone reads it; here it is carried as it is.

### `IdentityKey::new`

```rust
pub fn new(text: String) -> Self
```

The key written as `text`, which only a link checks.

### `IdentityKey::as_str`

```rust
pub fn as_str(&self) -> &str
```

The key as text.

Implements:

```rust
impl Clone for IdentityKey
impl Debug for IdentityKey
impl<'de> Deserialize<'de> for IdentityKey
impl Eq for IdentityKey
impl Hash for IdentityKey
impl PartialEq for IdentityKey
impl Serialize for IdentityKey
```

## enum `IfTaken`

`src/session.rs`

```rust
pub enum IfTaken {
    Reuse,
    Suffix,
}
```

What creating a root does when an unarchived root already holds its name.

- `Reuse` — Use the root that holds the name; nothing is listed.
- `Suffix` — List the new root under the first of `name-2`, `name-3`, … that is free.

Implements:

```rust
impl Clone for IfTaken
impl Copy for IfTaken
impl Debug for IfTaken
impl<'de> Deserialize<'de> for IfTaken
impl Eq for IfTaken
impl Hash for IfTaken
impl PartialEq for IfTaken
impl Serialize for IfTaken
```

## struct `Image`

`src/image.rs`

```rust
pub struct Image {
    pub format: ImageFormat,
    pub size: u64,
    pub content: crate::ContentHash,
}
```

Recorded image metadata; the kernel stores the bytes before accepting this reference.

- `format` — Detected encoding.
- `size` — Original byte length, before protocol encoding.
- `content` — Address of the original bytes in the blob store.

Implements:

```rust
impl Clone for Image
impl Debug for Image
impl<'de> Deserialize<'de> for Image
impl Eq for Image
impl PartialEq for Image
impl Serialize for Image
```

## struct `ImageData`

`src/image.rs`

```rust
pub struct ImageData {
    pub format: ImageFormat,
    pub data: Vec<u8>,
}
```

Bytes resolved from a recorded image for one frozen Provider request.

- `format` — Recorded encoding.
- `data` — Original bytes, encoded only by the Provider.

Implements:

```rust
impl Clone for ImageData
impl Debug for ImageData
impl<'de> Deserialize<'de> for ImageData
impl Eq for ImageData
impl PartialEq for ImageData
impl Serialize for ImageData
```

## enum `ImageFormat`

`src/image.rs`

```rust
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
}
```

Encodings shared by the supported image input protocols.

- `Png` — PNG encoding.
- `Jpeg` — JPEG encoding.
- `Webp` — WebP encoding.

### `ImageFormat::detect`

```rust
pub fn detect(bytes: &[u8]) -> Option<Self>
```

Recognize an encoding by its file signature, independently of filenames and MIME labels.

### `ImageFormat::mime`

```rust
pub fn mime(self) -> &'static str
```

MIME label used at protocol boundaries.

Implements:

```rust
impl Clone for ImageFormat
impl Copy for ImageFormat
impl Debug for ImageFormat
impl<'de> Deserialize<'de> for ImageFormat
impl Eq for ImageFormat
impl PartialEq for ImageFormat
impl Serialize for ImageFormat
```

## enum `Initiator`

`src/registration.rs`

```rust
pub enum Initiator {
    Owner {
        reason: Option<crate::Reason>,
    },
    Host,
    Agent {
        session: crate::SessionRef,
        call: crate::CallId,
        reason: crate::Reason,
    },
}
```

Provenance of an accepted change; Agent reasoning remains in its Session log.

- `Owner` — An explicit owner command.
  - `reason` — The owner's explanation, if any.
- `Host` — The host: the initial registration, or naming the factory plugins a later host ships.
- `Agent` — A tool call made by an Agent.
  - `session` — Session containing the reasoning and tool invocation, with the name it had then.

    The Session is held by one node, so the record carries the name: a node that does
    not hold the Session has nowhere to look it up.
  - `call` — Invocation which requested registration.
  - `reason` — Explanation given before changing registered behavior.

### `Initiator::reason`

```rust
pub fn reason(&self) -> Option<&Reason>
```

The caller's explanation; host changes have no caller-provided reason.

### `Initiator::call`

```rust
pub fn call(&self) -> Option<CallId>
```

The tool call that asked for the change; none when no Agent did.

Implements:

```rust
impl Clone for Initiator
impl Debug for Initiator
impl<'de> Deserialize<'de> for Initiator
impl Eq for Initiator
impl Hash for Initiator
impl PartialEq for Initiator
impl Serialize for Initiator
```

## struct `Inline`

`src/plan.rs`

```rust
pub struct Inline {
    pub role: crate::Role,
    pub text: String,
    pub sources: Vec<Source>,
}
```

Words the composer wrote, sent and recorded verbatim.

- `role` — Who speaks them.
- `text` — The words.
- `sources` — The sources they render, in rendering order.

Implements:

```rust
impl Clone for Inline
impl Debug for Inline
impl<'de> Deserialize<'de> for Inline
impl PartialEq for Inline
impl Serialize for Inline
```

## struct `InputSchema`

`src/schema.rs`

```rust
pub struct InputSchema(/* private field */);
```

A tool's argument schema: a closed object in the canonical subset that the plugin contract
states for `tool-spec`.

### `InputSchema::parse`

```rust
pub fn parse(value: &Value) -> Result<Self, SchemaError>
```

Parse a declared schema. The root must be a closed object without a description or default:
the tool's description has its own field.

### `InputSchema::of`

```rust
pub fn of<T: JsonSchema>() -> Result<Self, SchemaError>
```

The schema of `T`, generated from the type and its field documentation.

### `InputSchema::empty`

```rust
pub fn empty() -> Self
```

The schema of a tool that takes no arguments.

### `InputSchema::with_text`

```rust
pub fn with_text(self, name: &str, description: &str) -> Result<Self, SchemaError>
```

This schema with an optional argument `name` more, a string that `description` describes.

Fails when it has an argument of that name already.

### `InputSchema::to_value`

```rust
pub fn to_value(&self) -> Value
```

The schema in canonical JSON form.

### `InputSchema::accept`

```rust
pub fn accept(&self, arguments: Map<String, Value>) -> Result<Map<String, Value>, ArgumentError>
```

Check a call's arguments and return them in canonical form.

Optional properties given as `null` are removed, since `null` there means "not given", and
integers written as `5.0` become `5`.

Implements:

```rust
impl Clone for InputSchema
impl Debug for InputSchema
impl PartialEq for InputSchema
```

## enum `InstructionsFile`

`src/instructions.rs`

```rust
pub enum InstructionsFile {
    Owner,
    Profile(crate::ProfileName),
}
```

One file of standing instructions in the Enco home.

Its text form is its path relative to the home, `AGENTS.md` or `profiles/<profile>.md`.

- `Owner` — The owner instructions, read by Sessions that have the owner's context.
- `Profile` — The instructions of one profile, read by the Sessions that run it.

### `InstructionsFile::in_profiles`

```rust
pub fn in_profiles(name: &str) -> Option<Result<Self, InvalidProfileName>>
```

The instructions file that the entry `name` of the `profiles` directory is.

None when the entry is no instructions file, which is one whose name does not end in
`.md`; an instructions file is for the profile the rest of its name spells.

Implements:

```rust
impl Clone for InstructionsFile
impl Debug for InstructionsFile
impl<'de> Deserialize<'de> for InstructionsFile
impl Display for InstructionsFile
impl Eq for InstructionsFile
impl FromStr for InstructionsFile
impl Hash for InstructionsFile
impl Ord for InstructionsFile
impl PartialEq for InstructionsFile
impl PartialOrd for InstructionsFile
impl Serialize for InstructionsFile
```

## enum `IntentPath`

`src/intent.rs`

```rust
pub enum IntentPath {
    Configuration,
    Plugin(PluginName),
    Instructions(crate::InstructionsFile),
    Node(NodeUnit),
}
```

An addressable unit of intent in the Enco home: the configuration file, a plugin directory,
a file of standing instructions, or a unit of the node's own intent.

- `Configuration` — The owner's complete configuration document.
- `Plugin` — Source files under the plugin's current registered name.
- `Instructions` — One file of standing instructions.
- `Node` — One unit of the intent of the node the home is on.

### `IntentPath::locate`

```rust
pub fn locate(&self, home: &Path) -> PathBuf
```

Where this path lives under the Enco home.

### `IntentPath::scope`

```rust
pub fn scope(&self) -> Scope
```

Whose intent the unit is, which decides who registers it.

Implements:

```rust
impl Clone for IntentPath
impl Debug for IntentPath
impl<'de> Deserialize<'de> for IntentPath
impl Display for IntentPath
impl Eq for IntentPath
impl From<IntentPath> for String
impl FromStr for IntentPath
impl JsonSchema for IntentPath
impl Ord for IntentPath
impl PartialEq for IntentPath
impl PartialOrd for IntentPath
impl Serialize for IntentPath
```

## struct `Introduction`

`src/node_description.rs`

```rust
pub struct Introduction {
    pub description: NodeDescription,
    pub home: crate::Home,
    pub working_dir: crate::WorkingDir,
}
```

What a node tells a Session on another node before it runs the Session's calls.

It says what the Agent would be told on arriving there.

- `description` — Which node it is, with its machine and what it registers.
- `home` — Its home, which `$ENCO_HOME` names in a call that runs there.
- `working_dir` — The directory a call that names it works in.

Implements:

```rust
impl Clone for Introduction
impl Debug for Introduction
impl<'de> Deserialize<'de> for Introduction
impl Eq for Introduction
impl PartialEq for Introduction
impl Serialize for Introduction
```

## enum `InvalidAddresses`

`src/node.rs`

```rust
pub enum InvalidAddresses {
    Undialable(std::net::SocketAddr),
    Ports {
        ports: std::collections::BTreeSet<u16>,
    },
}
```

Socket addresses that are not where one node can be dialed.

- `Undialable` — An address names no IP address or no port, so nothing can be dialed there.
- `Ports` — Addresses of one address family name more than one port.
  - `ports` — The ports named in that family.

Implements:

```rust
impl Debug for InvalidAddresses
impl Display for InvalidAddresses
impl Error for InvalidAddresses
```

## enum `InvalidBaseUrl`

`src/base_url.rs`

```rust
pub enum InvalidBaseUrl {
    Unparsed(url::ParseError),
    Shape,
}
```

Text that is not a base URL; it does not repeat the text, which may hold a credential.

- `Unparsed` — The text is not a URL.
- `Shape` — The URL is not an HTTP(S) origin with an optional path.

Implements:

```rust
impl Debug for InvalidBaseUrl
impl Display for InvalidBaseUrl
impl Error for InvalidBaseUrl
impl From<ParseError> for InvalidBaseUrl
```

## struct `InvalidHome`

`src/home.rs`

```rust
pub struct InvalidHome(/* private field */);
```

An Enco home that is not an absolute UTF-8 path.

Implements:

```rust
impl Debug for InvalidHome
impl Display for InvalidHome
impl Error for InvalidHome
```

## struct `InvalidInstructionsFile`

`src/instructions.rs`

```rust
pub struct InvalidInstructionsFile(/* private field */);
```

A path that names no file of standing instructions.

Implements:

```rust
impl Debug for InvalidInstructionsFile
impl Display for InvalidInstructionsFile
impl Error for InvalidInstructionsFile
```

## struct `InvalidIntentPath`

`src/intent.rs`

```rust
pub struct InvalidIntentPath(/* private field */);
```

A path that cannot be addressed by the development commands.

Implements:

```rust
impl Debug for InvalidIntentPath
impl Display for InvalidIntentPath
impl Error for InvalidIntentPath
```

## struct `InvalidNodeName`

`src/node.rs`

```rust
pub struct InvalidNodeName(/* private field */);
```

A node name outside the naming grammar.

Implements:

```rust
impl Debug for InvalidNodeName
impl Display for InvalidNodeName
impl Error for InvalidNodeName
```

## enum `InvalidNodes`

`src/node.rs`

```rust
pub enum InvalidNodes {
    Empty,
    Repeated(NodeName),
}
```

A list of nodes that names none, or one node more than once.

- `Empty` — No node is named.
- `Repeated` — A node is named more than once.

Implements:

```rust
impl Debug for InvalidNodes
impl Display for InvalidNodes
impl Error for InvalidNodes
```

## struct `InvalidPluginName`

`src/intent.rs`

```rust
pub struct InvalidPluginName(/* private field */);
```

A plugin name outside the public naming grammar.

Implements:

```rust
impl Debug for InvalidPluginName
impl Display for InvalidPluginName
impl Error for InvalidPluginName
```

## struct `InvalidProfileName`

`src/profile.rs`

```rust
pub struct InvalidProfileName(/* private field */);
```

A profile name outside the single-segment naming rule.

Implements:

```rust
impl Debug for InvalidProfileName
impl Display for InvalidProfileName
impl Error for InvalidProfileName
```

## enum `InvalidReason`

`src/reason.rs`

```rust
pub enum InvalidReason {
    Placeholder,
    Line,
}
```

A reason that cannot be stored as a single bounded line.

- `Placeholder` — The caller has not replaced the suggested-call marker.
- `Line` — A reason must fit on one bounded, nonempty line.

Implements:

```rust
impl Debug for InvalidReason
impl Display for InvalidReason
impl Error for InvalidReason
```

## struct `InvalidRegistrationRef`

`src/node_registration.rs`

```rust
pub struct InvalidRegistrationRef(/* private field */);
```

A text that names no registration.

Implements:

```rust
impl Debug for InvalidRegistrationRef
impl Display for InvalidRegistrationRef
impl Error for InvalidRegistrationRef
```

## enum `InvalidRelayUrl`

`src/relay.rs`

```rust
pub enum InvalidRelayUrl {
    Unparsed(url::ParseError),
    Shape,
    Undialable,
}
```

Text that is not a relay URL; it does not repeat the text, which may hold a credential.

- `Unparsed` — The text is not a URL.
- `Shape` — The URL is not a bare `https://` origin at the root path.
- `Undialable` — The host or port cannot be dialed by other members.

Implements:

```rust
impl Debug for InvalidRelayUrl
impl Display for InvalidRelayUrl
impl Error for InvalidRelayUrl
impl From<ParseError> for InvalidRelayUrl
```

## struct `InvalidSecretName`

`src/secret.rs`

```rust
pub struct InvalidSecretName(/* private field */);
```

A secret name outside the naming grammar.

Implements:

```rust
impl Debug for InvalidSecretName
impl Display for InvalidSecretName
impl Error for InvalidSecretName
```

## struct `InvalidSessionName`

`src/session_name.rs`

```rust
pub struct InvalidSessionName(/* private field */);
```

A Session name with an empty or invalid segment.

Implements:

```rust
impl Debug for InvalidSessionName
impl Display for InvalidSessionName
impl Error for InvalidSessionName
```

## struct `InvalidStatement`

`src/memory.rs`

```rust
pub struct InvalidStatement;
```

A text that no memory can say.

Implements:

```rust
impl Debug for InvalidStatement
impl Display for InvalidStatement
impl Error for InvalidStatement
```

## struct `InvalidVariableName`

`src/variable.rs`

```rust
pub struct InvalidVariableName(/* private field */);
```

A variable name outside the naming rule.

Implements:

```rust
impl Debug for InvalidVariableName
impl Display for InvalidVariableName
impl Error for InvalidVariableName
```

## struct `InvalidWorkingDir`

`src/working_dir.rs`

```rust
pub struct InvalidWorkingDir(/* private field */);
```

A working directory that is not an absolute UTF-8 path.

Implements:

```rust
impl Debug for InvalidWorkingDir
impl Display for InvalidWorkingDir
impl Error for InvalidWorkingDir
```

## struct `LogPos`

`src/ids.rs`

```rust
pub struct LogPos {
    pub epoch: crate::Epoch,
    pub seq: Seq,
}
```

Structural Log ordering; wall clocks never determine this order.

- `epoch` — The hold of the tree in which the entry was written.
- `seq` — The entry's number in the Log.

Implements:

```rust
impl Clone for LogPos
impl Copy for LogPos
impl Debug for LogPos
impl<'de> Deserialize<'de> for LogPos
impl Eq for LogPos
impl Hash for LogPos
impl Ord for LogPos
impl PartialEq for LogPos
impl PartialOrd for LogPos
impl Serialize for LogPos
```

## struct `Machine`

`src/machine.rs`

```rust
pub struct Machine {
    pub system: String,
    pub architecture: String,
    pub cores: u32,
    pub memory: Option<u64>,
}
```

The system and hardware of the machine a node runs on, as far as they stay the same while Enco
runs.

Its text form is what the status shows of a node, such as
`macOS (arm64), 10 cores, 32 GB memory`.

- `system` — The operating system, such as `macOS` or `Linux`.
- `architecture` — The processor architecture as `uname -m` names it there, such as `arm64` or `x86_64`.
- `cores` — How many processor cores Enco may use.
- `memory` — The total memory in bytes; none when the machine did not say.

Implements:

```rust
impl Clone for Machine
impl Debug for Machine
impl<'de> Deserialize<'de> for Machine
impl Display for Machine
impl Eq for Machine
impl PartialEq for Machine
impl Serialize for Machine
```

## struct `MappingOrigin`

`src/mapping.rs`

```rust
pub struct MappingOrigin {
    pub call: crate::ContentHash,
    pub index: u32,
}
```

An output's position in one immutable mapper call.

- `call` — Evidence address of the serialized mapping record.
- `index` — Zero-based position in the returned values; zero for a single result.

Implements:

```rust
impl Clone for MappingOrigin
impl Copy for MappingOrigin
impl Debug for MappingOrigin
impl<'de> Deserialize<'de> for MappingOrigin
impl Eq for MappingOrigin
impl PartialEq for MappingOrigin
impl Serialize for MappingOrigin
```

## struct `MappingRecord`

`src/mapping.rs`

```rust
pub struct MappingRecord {
    pub code: crate::CodeRef,
    pub export: String,
    pub arguments: serde_json::Value,
}
```

A recorded mapper call; each response body is separate evidence that its arguments address.

- `code` — The mapper code that interpreted these arguments: a generation or factory code.
- `export` — The exported function, such as `channel.received`.
- `arguments` — Complete arguments, with each response body replaced by its content address.

Implements:

```rust
impl Clone for MappingRecord
impl Debug for MappingRecord
impl<'de> Deserialize<'de> for MappingRecord
impl Serialize for MappingRecord
```

## struct `Member`

`src/node.rs`

```rust
pub struct Member {
    pub node: crate::NodeId,
    pub name: NodeName,
    pub kind: MemberKind,
    pub identity_key: IdentityKey,
    pub endpoint: EndpointId,
    pub addresses: Addresses,
    pub relay: Option<crate::Relay>,
}
```

One member of a Space, as its control plane records it.

- `node` — The node's identity.
- `name` — The node's name in the Space.
- `kind` — What it is a member for; serialized, its fields sit directly beside the others.
- `identity_key` — What the node proves itself with on a connection to another member.
- `endpoint` — What the other members address the node's end of a connection by.
- `addresses` — Where the other members can dial the node.
- `relay` — The relay this member runs for the Space, when it runs one.

### `Member::as_full`

```rust
pub fn as_full(&self) -> Option<FullMember<'_>>
```

The member as a full node; none when it is a witness.

Whoever looks for a node that does something for Sessions, or that holds what they need,
asks this of the members.

Implements:

```rust
impl Clone for Member
impl Debug for Member
impl<'de> Deserialize<'de> for Member
impl Eq for Member
impl Hash for Member
impl PartialEq for Member
impl Serialize for Member
```

## enum `MemberKind`

`src/node.rs`

```rust
pub enum MemberKind {
    Full {
        sealing_key: SealingKey,
        uptime: Uptime,
    },
    Witness,
}
```

What a node is a member of its Space for. It stays the same for as long as the node is one.

- `Full` — A full node: it runs Sessions, so it has a copy of every tree and opens the Space's
  secrets.
  - `sealing_key` — What the Space's secrets are sealed with so that this node can open them.
  - `uptime` — Whether its machine is there all the time.
- `Witness` — A witness: it takes part in what the Space decides and does nothing else, and is expected
  to be there all the time.

### `MemberKind::full`

```rust
pub fn full(sealing_key: SealingKey) -> Self
```

A full node that receives secrets with `sealing_key`: always on, until it declares
otherwise.

Implements:

```rust
impl Clone for MemberKind
impl Debug for MemberKind
impl<'de> Deserialize<'de> for MemberKind
impl Eq for MemberKind
impl Hash for MemberKind
impl PartialEq for MemberKind
impl Serialize for MemberKind
```

## struct `Memory`

`src/memory.rs`

```rust
pub struct Memory {
    pub id: crate::MemoryId,
    pub text: Statement,
    pub pinned: bool,
    pub created_at: crate::DateTime<crate::Utc>,
    pub updated_at: crate::DateTime<crate::Utc>,
    pub rev: u64,
}
```

A durable fact about the owner, as the Space's control plane records it.

- `id` — Its identity, kept through corrections and never given to another memory.
- `text` — What it says now.
- `pinned` — Whether every Round is offered it; the others are offered only when they are recalled.
- `created_at` — When it was saved, by the clock of the node it was saved on.
- `updated_at` — When it was saved or last corrected, by the clock of the node that did so.
- `rev` — One when it is saved and one more with each correction, so it tells what an index covers.

Implements:

```rust
impl Clone for Memory
impl Debug for Memory
impl<'de> Deserialize<'de> for Memory
impl Eq for Memory
impl Hash for Memory
impl PartialEq for Memory
impl Serialize for Memory
```

## struct `MemoryId`

`src/ids.rs`

```rust
pub struct MemoryId(/* private field */);
```

Identity of an editable memory.

### `MemoryId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

Implements:

```rust
impl Clone for MemoryId
impl Copy for MemoryId
impl Debug for MemoryId
impl<'de> Deserialize<'de> for MemoryId
impl Display for MemoryId
impl Eq for MemoryId
impl FromStr for MemoryId
impl Hash for MemoryId
impl JsonSchema for MemoryId
impl Ord for MemoryId
impl PartialEq for MemoryId
impl PartialOrd for MemoryId
impl Serialize for MemoryId
```

## struct `Message`

`src/message.rs`

```rust
pub struct Message<I = crate::Image> {
    pub role: Role,
    pub parts: Vec<Part<I>>,
}
```

Provider-independent message; this shape is part of the Log format.

- `role` — Speaker of this message.
- `parts` — Content in provider order.

### `Message::text`

```rust
pub fn text(role: Role, text: impl Into<String>) -> Self
```

Construct a text-only message.

### `Message::tool_calls`

```rust
pub fn tool_calls(&self) -> impl Iterator<Item = &ToolCall>
```

Proposed calls in provider order.

### `Message::joined_text`

```rust
pub fn joined_text(&self) -> String
```

Join visible text, excluding provider extensions and tool calls.

Implements:

```rust
impl<I: Clone> Clone for Message<I>
impl<I: Debug> Debug for Message<I>
impl<'de, I> Deserialize<'de> for Message<I> where I: Deserialize<'de>
impl<I: PartialEq> PartialEq for Message<I>
impl<I> Serialize for Message<I> where I: Serialize
```

## enum `Modality`

`src/image.rs`

```rust
pub enum Modality {
    Image,
}
```

Non-text input accepted by a completion endpoint.

- `Image` — Still-image input.

Implements:

```rust
impl Clone for Modality
impl Copy for Modality
impl Debug for Modality
impl<'de> Deserialize<'de> for Modality
impl Eq for Modality
impl Ord for Modality
impl PartialEq for Modality
impl PartialOrd for Modality
impl Serialize for Modality
```

## struct `NativeCode`

`src/tool_code.rs`

```rust
pub struct NativeCode {
    pub name: String,
    pub version: String,
}
```

Code linked into the host binary.

- `name` — Identity of the linked native capability.
- `version` — Version of the linked native crate.

Implements:

```rust
impl Clone for NativeCode
impl Debug for NativeCode
impl<'de> Deserialize<'de> for NativeCode
impl Eq for NativeCode
impl PartialEq for NativeCode
impl Serialize for NativeCode
```

## struct `NodeDescription`

`src/node_description.rs`

```rust
pub struct NodeDescription {
    pub node: crate::NodeRef,
    pub machine: crate::Machine,
    pub environment: Vec<crate::Variable>,
    pub readme: Option<crate::RegisteredText>,
}
```

A node: its machine, and what it registers for the work done there.

- `node` — Which node it is.
- `machine` — The machine it runs on.
- `environment` — The variables registered for the processes Enco starts there, in name order, each as such a
  process got it when this description was made.
- `readme` — The README it registers; none when it registers none.

Implements:

```rust
impl Clone for NodeDescription
impl Debug for NodeDescription
impl<'de> Deserialize<'de> for NodeDescription
impl Eq for NodeDescription
impl PartialEq for NodeDescription
impl Serialize for NodeDescription
```

## struct `NodeId`

`src/ids.rs`

```rust
pub struct NodeId(/* private field */);
```

Persistent identity of an Enco installation.

### `NodeId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

Implements:

```rust
impl Clone for NodeId
impl Copy for NodeId
impl Debug for NodeId
impl<'de> Deserialize<'de> for NodeId
impl Display for NodeId
impl Eq for NodeId
impl FromStr for NodeId
impl Hash for NodeId
impl JsonSchema for NodeId
impl Ord for NodeId
impl PartialEq for NodeId
impl PartialOrd for NodeId
impl Serialize for NodeId
```

## struct `NodeName`

`src/node.rs`

```rust
pub struct NodeName(/* private field */);
```

The name the owner gives a node of the Space, by which configuration names it.

### `NodeName::RULE`

```rust
const RULE: &str = crate::name::RULE;
```

The naming rule, as messages and argument descriptions state it; plugin names share it.

### `NodeName::as_str`

```rust
pub fn as_str(&self) -> &str
```

The validated name.

Implements:

```rust
impl Clone for NodeName
impl Debug for NodeName
impl Deref for NodeName
impl<'de> Deserialize<'de> for NodeName
impl Display for NodeName
impl Eq for NodeName
impl FromStr for NodeName
impl Hash for NodeName
impl Ord for NodeName
impl PartialEq for NodeName
impl PartialOrd for NodeName
impl Serialize for NodeName
```

## struct `NodeRef`

`src/node.rs`

```rust
pub struct NodeRef {
    pub id: crate::NodeId,
    pub name: NodeName,
}
```

A node of the Space by its identity, with the name the Space knows it by.

Neither changes while the node is a member.

- `id` — The node's identity, which records and the link name it by.
- `name` — The node's name in the Space.

Implements:

```rust
impl Clone for NodeRef
impl Debug for NodeRef
impl<'de> Deserialize<'de> for NodeRef
impl Eq for NodeRef
impl Hash for NodeRef
impl PartialEq for NodeRef
impl Serialize for NodeRef
```

## struct `NodeRegistration`

`src/node_registration.rs`

```rust
pub struct NodeRegistration {
    pub id: NodeRegistrationId,
    pub initiator: crate::Initiator,
    pub followed: Option<crate::RegistrationId>,
    pub configuration: Option<crate::FileChange<crate::Configuration>>,
    pub readme: Option<crate::FileChange<crate::RegisteredText>>,
    pub created_at: crate::DateTime<crate::Utc>,
}
```

One accepted change to a node's own intent, which that node commits by itself.

Text is not built or tried, and the configuration holds only tables that concern the node
alone, so nothing here is on trial: what is registered is what the node runs.

- `id` — The node, and the registration's number among its own.
- `initiator` — Caller responsible for this accepted change.
- `followed` — The latest Space registration the node had followed when it committed this one; none
  before the node's first.

  With the number, it orders the registrations of both scopes as the node committed them.
- `configuration` — What it does to `node/config.toml`; none leaves that as registered.
- `readme` — What it does to `node/README.md`; none leaves that as registered.
- `created_at` — Observation time for display.

Implements:

```rust
impl Clone for NodeRegistration
impl Debug for NodeRegistration
impl PartialEq for NodeRegistration
```

## struct `NodeRegistrationId`

`src/node_registration.rs`

```rust
pub struct NodeRegistrationId {
    pub node: crate::NodeId,
    pub number: u64,
}
```

A registration of one node's own intent: the node, and the number the node counted it under.

It is read on that node alone: nothing the control plane records refers to it.

- `node` — The node whose intent it registers.
- `number` — Its position among that node's own registrations, which the node counts from one.

### `NodeRegistrationId::after`

```rust
pub fn after(node: NodeId, latest: Option<Self>) -> Self
```

The identity of the registration `node` makes after `latest`, the latest of its own.

Implements:

```rust
impl Clone for NodeRegistrationId
impl Copy for NodeRegistrationId
impl Debug for NodeRegistrationId
impl<'de> Deserialize<'de> for NodeRegistrationId
impl Eq for NodeRegistrationId
impl Hash for NodeRegistrationId
impl Ord for NodeRegistrationId
impl PartialEq for NodeRegistrationId
impl PartialOrd for NodeRegistrationId
impl Serialize for NodeRegistrationId
```

## struct `NodeRegistrationRef`

`src/node_registration.rs`

```rust
pub struct NodeRegistrationRef {
    pub node: crate::NodeName,
    pub number: u64,
}
```

A registration of one node's own intent as the owner and the Agent name it, written
`<node>:<number>`, such as `mac:3`.

The name is how a node is spoken of, and `NodeRegistrationId` is what is recorded.

- `node` — The node's name in the Space.
- `number` — The registration's number among that node's own.

Implements:

```rust
impl Clone for NodeRegistrationRef
impl Debug for NodeRegistrationRef
impl Display for NodeRegistrationRef
impl Eq for NodeRegistrationRef
impl From<NodeRegistrationRef> for RegistrationRef
impl Hash for NodeRegistrationRef
impl PartialEq for NodeRegistrationRef
impl Serialize for NodeRegistrationRef
```

## enum `NodeUnit`

`src/intent.rs`

```rust
pub enum NodeUnit {
    Configuration,
    Readme,
}
```

A unit of a node's own intent: one file under `node/` in the home of that node.

- `Configuration` — `node/config.toml`: the tables that concern this node alone.
- `Readme` — `node/README.md`: what the Agent and the owner wrote down about the machine, read by
  Sessions that have the owner's context.

Implements:

```rust
impl Clone for NodeUnit
impl Copy for NodeUnit
impl Debug for NodeUnit
impl Display for NodeUnit
impl Eq for NodeUnit
impl Hash for NodeUnit
impl Ord for NodeUnit
impl PartialEq for NodeUnit
impl PartialOrd for NodeUnit
impl Serialize for NodeUnit
```

## struct `Nodes`

`src/node.rs`

```rust
pub struct Nodes(/* private field */);
```

The nodes one configuration entry names, in the owner's order: at least one, each once.

What the names mean, and whether each is a member of the Space, is for the entry's owner and
for admission to say.

### `Nodes::first`

```rust
pub fn first(&self) -> &NodeName
```

The node named first.

### `Nodes::contains`

```rust
pub fn contains(&self, node: &NodeName) -> bool
```

Whether `node` is among those named.

### `Nodes::iter`

```rust
pub fn iter(&self) -> std::slice::Iter<'_, NodeName>
```

The named nodes, in the owner's order.

Implements:

```rust
impl Clone for Nodes
impl Debug for Nodes
impl<'de> Deserialize<'de> for Nodes
impl Eq for Nodes
impl PartialEq for Nodes
impl Serialize for Nodes
impl TryFrom<Vec<NodeName>> for Nodes
```

## struct `Occurrence`

`src/schedule.rs`

```rust
pub struct Occurrence {
    pub due_at: crate::DateTime<crate::Utc>,
    pub event: crate::EventId,
}
```

An occurrence that reached the Session; the next one is derived rather than stored.

- `due_at` — Planned time, independent of when the reminder was delivered.
- `event` — The reminder that carried it.

Implements:

```rust
impl Clone for Occurrence
impl Copy for Occurrence
impl Debug for Occurrence
impl<'de> Deserialize<'de> for Occurrence
impl PartialEq for Occurrence
impl Serialize for Occurrence
```

## struct `Omission`

`src/plan.rs`

```rust
pub struct Omission {
    pub source: String,
    pub reason: String,
}
```

A visible explanation of content excluded from this request.

- `source` — Identifier of the omitted content, such as `memory:<id>`.
- `reason` — Explanation visible during request inspection.

Implements:

```rust
impl Clone for Omission
impl Debug for Omission
impl<'de> Deserialize<'de> for Omission
impl PartialEq for Omission
impl Serialize for Omission
```

## enum `Outcome`

`src/tool.rs`

```rust
pub enum Outcome {
    Ok {
        value: serde_json::Value,
        images: Vec<Vec<u8>>,
        outgoing: Option<crate::Outgoing<crate::FileData>>,
        background: Option<crate::BackgroundCommand>,
    },
    Failed {
        failure: Failure,
    },
    Unknown {
        failure: Failure,
    },
}
```

Known success, known failure, or an effect whose outcome is uncertain, as a tool hands it over.

It holds the whole value and the bytes of the images and the file. The node that ran the call
stores them, and a `StoredOutcome` names them.

- `Ok` — The operation returned a known result.
  - `value` — Result returned by the tool.
  - `images` — Images for the model, in order.
  - `outgoing` — Content for the current reply destination, accepted atomically with the settlement.
  - `background` — The command the call left running, whose end the Session is told in an input.
- `Failed` — The operation failed with known effects, including cases that never began execution.
  - `failure` — Classification and details of the failure.
- `Unknown` — Effects may already have occurred; never retry automatically.
  - `failure` — Classification and details of the failure.

### `Outcome::ok`

```rust
pub fn ok(value: impl Into<Value>) -> Self
```

The known result of a call that gives a value and nothing else.

Implements:

```rust
impl Clone for Outcome
impl Debug for Outcome
impl PartialEq for Outcome
```

## struct `Outgoing`

`src/outgoing.rs`

```rust
pub struct Outgoing<F = File> {
    pub text: String,
    pub file: Option<F>,
}
```

Content addressed to a reply destination: Markdown text and at most one file.

- `text` — Markdown authored by the sender.
- `file` — Optional attachment, recorded by reference or carried as bytes at a boundary.

Implements:

```rust
impl<F: Clone> Clone for Outgoing<F>
impl<F: Debug> Debug for Outgoing<F>
impl<'de, F> Deserialize<'de> for Outgoing<F> where F: Deserialize<'de>
impl<F: Eq> Eq for Outgoing<F>
impl<F: PartialEq> PartialEq for Outgoing<F>
impl<F> Serialize for Outgoing<F> where F: Serialize
```

## struct `Overflow`

`src/attempt.rs`

```rust
pub struct Overflow {
    pub counted: Option<u64>,
    pub accepted: Option<u64>,
    pub message: String,
}
```

A service's refusal of a request larger than its model accepts, with the numbers it gave.

- `counted` — The request's input as the service counted it, when it says; above `accepted` when both
  are present.
- `accepted` — The most input the service accepts for this request, when it says, after any output it
  counts against the same window.
- `message` — What the service said.

### `Overflow::failure`

```rust
pub fn failure(&self) -> Failure
```

This refusal as a failure, for a caller that cannot send a smaller request.

It ends a Round that has shrunk its request as often as it may, and reports a configuration
probe the service turned away.

Implements:

```rust
impl Clone for Overflow
impl Debug for Overflow
impl<'de> Deserialize<'de> for Overflow
impl Eq for Overflow
impl PartialEq for Overflow
impl Serialize for Overflow
```

## enum `Part`

`src/message.rs`

```rust
pub enum Part<I = crate::Image> {
    Text {
        text: String,
    },
    ToolCall(ToolCall),
    ToolResult(ToolResult),
    Extension(Extension),
    Image(I),
}
```

Typed content of a canonical message.

- `Text` — UTF-8 text visible to the model.
  - `text` — Text visible to the model as part of this message.
- `ToolCall` — A proposed invocation; arguments are normalized only when dispatched.
- `ToolResult` — Model-facing settlement linked to the original provider call ID.
- `Extension` — Adapter-specific fields, such as reasoning, replayed only by their originating Provider.
- `Image` — Image input, represented by a recorded reference or resolved request bytes.

### `Part::retype`

```rust
pub fn retype<J>(self) -> Result<Part<J>, I>
```

The same part under another image type; an image is handed back for the caller to convert.

Implements:

```rust
impl<I: Clone> Clone for Part<I>
impl<I: Debug> Debug for Part<I>
impl<'de, I> Deserialize<'de> for Part<I> where I: Deserialize<'de>
impl<I: PartialEq> PartialEq for Part<I>
impl<I> Serialize for Part<I> where I: Serialize
```

## enum `PlanItem`

`src/plan.rs`

```rust
pub enum PlanItem {
    Message(Inline),
    Log {
        pos: crate::LogPos,
        images: bool,
        note: Option<Inline>,
    },
}
```

One item of a request: words the composer wrote, or a fact of the Log.

Every item of a plan sends the model something.

- `Message` — Words of the composer that go with no single fact.
- `Log` — A fact of this Session's Log: what the composer says of it, then its canonical message.
  - `pos` — Entry whose canonical message is sent.
  - `images` — Whether all images of the entry are sent with it, or none.
  - `note` — What the composer says of the fact; a fact whose own message sends nothing has one.

Implements:

```rust
impl Clone for PlanItem
impl Debug for PlanItem
impl<'de> Deserialize<'de> for PlanItem
impl PartialEq for PlanItem
impl Serialize for PlanItem
```

## enum `PluginActivation`

`src/reference.rs`

```rust
pub enum PluginActivation {
    Generation {
        registration: crate::RegistrationId,
        factory: Option<crate::ContentHash>,
    },
    Factory {
        artifact: crate::ContentHash,
        registration: Option<crate::RegistrationId>,
    },
}
```

A plugin's current or retained code on this node, with the registration that wrote it.

A reference names the factory bytes it runs, because they are this node's fact: a later host
ships others, and the reference then moves to them without a registration.

- `Generation` — The settings a registration gave the plugin, with the code they run with.
  - `registration` — The registration that gave them and wrote this reference.
  - `factory` — Content address of the factory code it runs with, when the generation follows the
    host; absent when it runs what a registered source directory was built into.
- `Factory` — A host's factory code, run as itself with empty settings.
  - `artifact` — Content address of the embedded component.
  - `registration` — The registration that chose it; absent when no registration did, as when mechanical
    recovery reached it.

### `PluginActivation::code`

```rust
pub fn code(self) -> PluginCode
```

The plugin's code it names.

### `PluginActivation::registration`

```rust
pub fn registration(self) -> Option<RegistrationId>
```

The registration that wrote it; absent only for factory code reached by recovery.

### `PluginActivation::on_factory`

```rust
pub fn on_factory(self, artifact: ContentHash) -> Option<Self>
```

The same reference on the factory code of another host; absent when it runs what a
registered source directory was built into, which no host changes.

Only the bytes change: the registration that wrote it, and with it the settings it runs
with, stay.

Implements:

```rust
impl Clone for PluginActivation
impl Copy for PluginActivation
impl Debug for PluginActivation
impl<'de> Deserialize<'de> for PluginActivation
impl Eq for PluginActivation
impl PartialEq for PluginActivation
impl Serialize for PluginActivation
```

## enum `PluginChange`

`src/registration.rs`

```rust
pub enum PluginChange {
    Created {
        name: crate::PluginName,
        code: CodeChoice,
        settings: crate::PluginSettings,
    },
    Code {
        code: CodeChoice,
        settings: crate::PluginSettings,
    },
    Settings {
        settings: crate::PluginSettings,
    },
    Renamed {
        name: crate::PluginName,
    },
    Removed,
}
```

What a registration does to one plugin.

- `Created` — It names a plugin that had no name, and gives it code and settings.
  - `name` — Directory and routing name.
  - `code` — The code it chooses.
  - `settings` — The settings the code runs with.
- `Code` — It chooses code for a named plugin, and gives the settings the code runs with.
  - `code` — The code it chooses.
  - `settings` — The settings the code runs with.
- `Settings` — It gives new settings to the code an earlier registration chose.
  - `settings` — The settings that code runs with from now on.
- `Renamed` — It gives the plugin another name, and leaves its code and settings.
  - `name` — Directory and routing name from now on.
- `Removed` — It removes the plugin and releases its name.

### `PluginChange::name`

```rust
pub fn name(&self) -> Option<Option<&PluginName>>
```

The name the plugin has from now on, when the change writes it: none inside where it
removes the plugin.

### `PluginChange::code`

```rust
pub fn code(&self) -> Option<&CodeChoice>
```

The code it chooses; none when it keeps the earlier choice.

### `PluginChange::settings`

```rust
pub fn settings(&self) -> Option<&PluginSettings>
```

The settings it gives the plugin; none when it leaves those it has.

Implements:

```rust
impl Clone for PluginChange
impl Debug for PluginChange
impl<'de> Deserialize<'de> for PluginChange
impl Eq for PluginChange
impl Hash for PluginChange
impl PartialEq for PluginChange
impl Serialize for PluginChange
```

## enum `PluginCode`

`src/tool_code.rs`

```rust
pub enum PluginCode {
    Generation {
        registration: crate::RegistrationId,
        factory: Option<crate::ContentHash>,
    },
    Factory {
        artifact: crate::ContentHash,
    },
}
```

A plugin's code, named within the plugin; WIT calls it `plugin-code`.

Records that already belong to one plugin hold this; `CodeRef` adds the plugin.

- `Generation` — The settings one registration gave the plugin, with the code they run with.
  - `registration` — The registration that gave them.
  - `factory` — Content address of the factory code it runs with, when the generation follows the
    host; absent when it runs what a registered source directory was built into.
- `Factory` — Code shipped with a host, run as itself with empty settings; it is host content, never
  registered and never on trial.
  - `artifact` — Content address of the embedded component; hosts with the same bytes agree on it.

### `PluginCode::generation`

```rust
pub fn generation(self, plugin: PluginId) -> Option<GenerationCode>
```

The registered generation of `plugin` this runs, absent for factory code run as itself.

### `PluginCode::factory`

```rust
pub fn factory(self) -> Option<ContentHash>
```

The factory code it runs, as itself or with a generation's settings; absent when it runs
what a registered source directory was built into.

Implements:

```rust
impl Clone for PluginCode
impl Copy for PluginCode
impl Debug for PluginCode
impl<'de> Deserialize<'de> for PluginCode
impl Eq for PluginCode
impl Hash for PluginCode
impl Ord for PluginCode
impl PartialEq for PluginCode
impl PartialOrd for PluginCode
impl Serialize for PluginCode
```

## struct `PluginId`

`src/ids.rs`

```rust
pub struct PluginId(/* private field */);
```

Persistent identity assigned when a plugin name is registered.

### `PluginId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

Implements:

```rust
impl Clone for PluginId
impl Copy for PluginId
impl Debug for PluginId
impl<'de> Deserialize<'de> for PluginId
impl Display for PluginId
impl Eq for PluginId
impl FromStr for PluginId
impl Hash for PluginId
impl JsonSchema for PluginId
impl Ord for PluginId
impl PartialEq for PluginId
impl PartialOrd for PluginId
impl Serialize for PluginId
```

## struct `PluginName`

`src/intent.rs`

```rust
pub struct PluginName(/* private field */);
```

A validated directory and routing name for one plugin.

### `PluginName::RULE`

```rust
const RULE: &str = crate::name::RULE;
```

The naming rule, as messages and argument descriptions state it.

### `PluginName::as_str`

```rust
pub fn as_str(&self) -> &str
```

The validated name.

Implements:

```rust
impl AsRef<str> for PluginName
impl Borrow<str> for PluginName
impl Clone for PluginName
impl Debug for PluginName
impl Deref for PluginName
impl<'de> Deserialize<'de> for PluginName
impl Display for PluginName
impl Eq for PluginName
impl From<PluginName> for String
impl FromStr for PluginName
impl Hash for PluginName
impl JsonSchema for PluginName
impl Ord for PluginName
impl PartialEq for PluginName
impl PartialOrd for PluginName
impl Serialize for PluginName
```

## struct `PluginRecord`

`src/reference.rs`

```rust
pub struct PluginRecord {
    pub id: crate::PluginId,
    pub named_by: Option<crate::RegistrationId>,
    pub active: Option<PluginActivation>,
    pub rollback_target: Option<PluginActivation>,
}
```

One node's mutable references for a plugin, owned exclusively by the registry.

- `id` — Immutable installation identity; names may change or be reused.
- `named_by` — This identity's current name row, including a row recording removal.
- `active` — Code used for new calls; absence means the plugin is stopped.
- `rollback_target` — Retained healthy code available for mechanical recovery.

### `PluginRecord::active_code`

```rust
pub fn active_code(&self) -> Option<CodeRef>
```

The code used for new calls; none while the plugin is stopped.

Implements:

```rust
impl Clone for PluginRecord
impl Debug for PluginRecord
impl<'de> Deserialize<'de> for PluginRecord
impl Eq for PluginRecord
impl PartialEq for PluginRecord
impl Serialize for PluginRecord
```

## struct `PluginSettings`

`src/generation.rs`

```rust
pub struct PluginSettings {
    pub config: serde_json::Value,
    pub secrets: std::collections::BTreeMap<String, crate::SecretName>,
}
```

The complete `[plugin.<name>]` table. Only `config` is visible to the plugin.

- `config` — Plugin-owned configuration, accepted by its declaration function.
- `secrets` — Declared credential names mapped to the secrets that fill them, never their values.

Implements:

```rust
impl Clone for PluginSettings
impl Debug for PluginSettings
impl Default for PluginSettings
impl<'de> Deserialize<'de> for PluginSettings where PluginSettings: Default
impl Eq for PluginSettings
impl Hash for PluginSettings
impl PartialEq for PluginSettings
impl Serialize for PluginSettings
```

## struct `ProfileName`

`src/profile.rs`

```rust
pub struct ProfileName(/* private field */);
```

A validated profile name, also used to select its profile instructions.

### `ProfileName::RULE`

```rust
const RULE: &str = "one nonempty segment without '/', whitespace or control characters, and not '.' or '..'";
```

The naming rule, as messages state it.

### `ProfileName::as_str`

```rust
pub fn as_str(&self) -> &str
```

The validated name used in configuration and instruction paths.

Implements:

```rust
impl AsRef<str> for ProfileName
impl Borrow<str> for ProfileName
impl Clone for ProfileName
impl Debug for ProfileName
impl Default for ProfileName
impl Deref for ProfileName
impl<'de> Deserialize<'de> for ProfileName
impl Display for ProfileName
impl Eq for ProfileName
impl From<ProfileName> for String
impl FromStr for ProfileName
impl Hash for ProfileName
impl Ord for ProfileName
impl PartialEq for ProfileName
impl PartialOrd for ProfileName
impl Serialize for ProfileName
```

## struct `ProviderSettings`

`src/provider.rs`

```rust
pub struct ProviderSettings {
    pub base_url: crate::BaseUrl,
    pub model: String,
    pub secret: Option<crate::SecretName>,
    pub options: serde_json::Value,
}
```

Per-call provider settings recorded before invocation. Credential values belong only to the host transport.

- `base_url` — Service endpoint for this call.
- `model` — Service-specific model identifier.
- `secret` — The secret the host transport fills the caller-selected credentials with, resolved at
  each call; absent when the service takes none.
- `options` — Adapter options included in the recorded request parameters.

Implements:

```rust
impl Clone for ProviderSettings
impl Debug for ProviderSettings
impl<'de> Deserialize<'de> for ProviderSettings
impl PartialEq for ProviderSettings
impl Serialize for ProviderSettings
```

## struct `Quote`

`src/quote.rs`

```rust
pub struct Quote {
    pub kind: QuoteKind,
    pub messages: Quoted<crate::Attachment>,
    pub fetched: Option<crate::MappingOrigin>,
}
```

Messages that an input replies to or forwards, with their stored attachments.

- `kind` — How the input relates to these messages.
- `messages` — The quoted content, or why it was not obtained.
- `fetched` — The fetch that produced this content; absent when it arrived with the input itself.

### `Quote::attachments`

```rust
pub fn attachments(&self) -> impl Iterator<Item = &Attachment>
```

The quoted attachments in the order their messages are listed.

### `Quote::images`

```rust
pub fn images(&self) -> impl Iterator<Item = &Image>
```

The quoted images in the order their messages are listed.

Implements:

```rust
impl Clone for Quote
impl Debug for Quote
impl<'de> Deserialize<'de> for Quote
impl PartialEq for Quote
impl Serialize for Quote
```

## enum `QuoteKind`

`src/quote.rs`

```rust
pub enum QuoteKind {
    Reply,
    Forward,
}
```

How a message relates to the messages it quotes.

- `Reply` — It answers the message, or the messages that message forwarded.
- `Forward` — It passes the messages on from elsewhere.

Implements:

```rust
impl Clone for QuoteKind
impl Copy for QuoteKind
impl Debug for QuoteKind
impl<'de> Deserialize<'de> for QuoteKind
impl Eq for QuoteKind
impl PartialEq for QuoteKind
impl Serialize for QuoteKind
```

## enum `Quoted`

`src/quote.rs`

```rust
pub enum Quoted<A> {
    Messages(Vec<QuotedMessage<A>>),
    Unavailable(String),
}
```

Quoted content, or why the protocol could not supply it.

- `Messages` — Messages in protocol order, with nested forwards immediately after their parent.
- `Unavailable` — Why the protocol could not supply the content.

Implements:

```rust
impl<A: Clone> Clone for Quoted<A>
impl<A: Debug> Debug for Quoted<A>
impl<'de, A> Deserialize<'de> for Quoted<A> where A: Deserialize<'de>
impl<A: PartialEq> PartialEq for Quoted<A>
impl<A> Serialize for Quoted<A> where A: Serialize
```

## struct `QuotedMessage`

`src/quote.rs`

```rust
pub struct QuotedMessage<A> {
    pub depth: u8,
    pub sender: Option<String>,
    pub sender_name: Option<String>,
    pub owner: bool,
    pub yours: bool,
    pub conversation_name: Option<String>,
    pub sent_at: Option<crate::DateTime<crate::Utc>>,
    pub text: String,
    pub attachments: Vec<A>,
    pub unviewable: Vec<crate::Unviewable>,
}
```

One message inside a reply or forward, with the identity facts recorded at acceptance.

- `depth` — Nesting depth, starting at zero; a nested forward follows its parent one level deeper.
- `sender` — The sender's protocol ID, when reported.
- `sender_name` — The sender's display name, when reported.
- `owner` — Whether the sender was the owner when the quoting message arrived.
- `yours` — Whether this account sent the quoted message.
- `conversation_name` — The named original conversation, when it was elsewhere.
- `sent_at` — When the message was first sent, when reported.
- `text` — What the sender wrote, in the protocol's readable form.
- `attachments` — Stored attachments for an input, or attachment descriptions for an earlier message.
- `unviewable` — Content that could not be shown, and why.

Implements:

```rust
impl<A: Clone> Clone for QuotedMessage<A>
impl<A: Debug> Debug for QuotedMessage<A>
impl<'de, A> Deserialize<'de> for QuotedMessage<A> where A: Deserialize<'de>
impl<A: PartialEq> PartialEq for QuotedMessage<A>
impl<A> Serialize for QuotedMessage<A> where A: Serialize
```

## struct `Reason`

`src/reason.rs`

```rust
pub struct Reason(/* private field */);
```

A nonempty, bounded line explaining an intentional change.

### `Reason::MAX_CHARS`

```rust
const MAX_CHARS: usize = 512;
```

Maximum number of Unicode characters in a registration reason.

### `Reason::as_str`

```rust
pub fn as_str(&self) -> &str
```

The original explanation, without normalization.

Implements:

```rust
impl Clone for Reason
impl Debug for Reason
impl<'de> Deserialize<'de> for Reason
impl Display for Reason
impl Eq for Reason
impl FromStr for Reason
impl Hash for Reason
impl JsonSchema for Reason
impl PartialEq for Reason
impl Serialize for Reason
```

## struct `RegisteredText`

`src/registered_text.rs`

```rust
pub struct RegisteredText(/* private field */);
```

The text of a file that is registered as it stands: a file of standing instructions, or the
README of a node.

A registration carries the text itself, so the text is bounded.

### `RegisteredText::MAX_BYTES`

```rust
const MAX_BYTES: usize = _;
```

The longest text one file may hold, in bytes.

### `RegisteredText::as_str`

```rust
pub fn as_str(&self) -> &str
```

The text, as the file held it.

Implements:

```rust
impl Clone for RegisteredText
impl Debug for RegisteredText
impl<'de> Deserialize<'de> for RegisteredText
impl Eq for RegisteredText
impl Hash for RegisteredText
impl PartialEq for RegisteredText
impl Serialize for RegisteredText
impl TryFrom<String> for RegisteredText
```

## struct `Registration`

`src/registration.rs`

```rust
pub struct Registration {
    pub id: crate::RegistrationId,
    pub node: crate::NodeId,
    pub initiator: Initiator,
    pub plugins: std::collections::BTreeMap<crate::PluginId, PluginChange>,
    pub configuration: Option<crate::Configuration>,
    pub instructions: crate::InstructionsChanges,
    pub created_at: crate::DateTime<crate::Utc>,
}
```

One accepted change to the Space's intent, which every node records as it is.

It says what it changes and nothing that follows from it. What it leaves registered beside
that, such as the code new settings run with, is what the registrations before it left.

Standing instructions are text, which nothing builds or tries, so the registration is their
only record.

- `id` — Structural commit order, independent of wall clocks.
- `node` — The node that prepared the change and offered it to the Space.
- `initiator` — Caller responsible for this accepted change.
- `plugins` — What it does to each plugin it changes.
- `configuration` — The configuration it registers, in place of the one before; none leaves that registered.
- `instructions` — The standing instructions it changes.
- `created_at` — Observation time for display.

### `Registration::is_empty`

```rust
pub fn is_empty(&self) -> bool
```

Whether it changes nothing.

### `Registration::directories`

```rust
pub fn directories(&self) -> impl Iterator<Item = &SourceDirectory>
```

The source directories it chooses, which name all the content its plugins bring.

Implements:

```rust
impl Clone for Registration
impl Debug for Registration
impl<'de> Deserialize<'de> for Registration
impl Eq for Registration
impl Hash for Registration
impl PartialEq for Registration
impl Serialize for Registration
```

## struct `RegistrationId`

`src/ids.rs`

```rust
pub struct RegistrationId(pub u64);
```

Registry-global registration number; one accepted change may contain several generations.

### `RegistrationId::after`

```rust
pub fn after(latest: Option<Self>) -> Self
```

The number the registration after `latest` carries; registrations count from one.

Implements:

```rust
impl Clone for RegistrationId
impl Copy for RegistrationId
impl Debug for RegistrationId
impl<'de> Deserialize<'de> for RegistrationId
impl Display for RegistrationId
impl Eq for RegistrationId
impl From<RegistrationId> for RegistrationRef
impl Hash for RegistrationId
impl JsonSchema for RegistrationId
impl Ord for RegistrationId
impl PartialEq for RegistrationId
impl PartialOrd for RegistrationId
impl Serialize for RegistrationId
```

## enum `RegistrationRef`

`src/node_registration.rs`

```rust
pub enum RegistrationRef {
    Space(crate::RegistrationId),
    Node(NodeRegistrationRef),
}
```

One registration as the owner and the Agent name it, in either scope.

Its text form is a Space registration's number, such as `7`, or `<node>:<number>` for a
registration of that node's own intent, such as `mac:3`. JSON writes the first as a number
and the second as a string.

- `Space` — A registration of the Space's intent.
- `Node` — A registration of one node's own intent.

### `RegistrationRef::FORM`

```rust
const FORM: &str = "a number for a registration of the paths every node shares, such as 7, or <node>:<number> for one of that node's own paths, such as mac:3";
```

How a registration is written, as messages and argument descriptions state it.

### `RegistrationRef::scope`

```rust
pub fn scope(&self) -> Scope
```

Whose intent the registration is of, which decides the units it holds.

Implements:

```rust
impl Clone for RegistrationRef
impl Debug for RegistrationRef
impl<'de> Deserialize<'de> for RegistrationRef
impl Display for RegistrationRef
impl Eq for RegistrationRef
impl From<NodeRegistrationRef> for RegistrationRef
impl From<RegistrationId> for RegistrationRef
impl FromStr for RegistrationRef
impl Hash for RegistrationRef
impl JsonSchema for RegistrationRef
impl PartialEq for RegistrationRef
impl Serialize for RegistrationRef
```

## struct `Relay`

`src/relay.rs`

```rust
pub struct Relay {
    pub url: RelayUrl,
    pub certificate: RelayCertificate,
}
```

A relay a member runs for the Space: its HTTPS origin and pinned self-signed certificate.

- `url` — Where other members reach this relay.
- `certificate` — The self-signed certificate other members trust for this relay.

Implements:

```rust
impl Clone for Relay
impl Debug for Relay
impl<'de> Deserialize<'de> for Relay
impl Eq for Relay
impl Hash for Relay
impl PartialEq for Relay
impl Serialize for Relay
```

## struct `RelayCertificate`

`src/relay.rs`

```rust
pub struct RelayCertificate(/* private field */);
```

The self-signed TLS certificate a member's relay proves its sessions with, as text.

Its format belongs to the link between the nodes, which alone reads and verifies it; here it is
carried as it is.

### `RelayCertificate::new`

```rust
pub fn new(text: String) -> Self
```

The certificate written as `text`, which only a link checks.

### `RelayCertificate::as_str`

```rust
pub fn as_str(&self) -> &str
```

The certificate as text.

Implements:

```rust
impl Clone for RelayCertificate
impl Debug for RelayCertificate
impl<'de> Deserialize<'de> for RelayCertificate
impl Eq for RelayCertificate
impl Hash for RelayCertificate
impl PartialEq for RelayCertificate
impl Serialize for RelayCertificate
```

## struct `RelayUrl`

`src/relay.rs`

```rust
pub struct RelayUrl(/* private field */);
```

The HTTPS origin where a member's relay listens, in one canonical spelling.

Only parsing makes one: it is always `https://` at the root path `/`, with a dialable host
and non-zero port, and without credentials, query or fragment. An IPv4 address written as an
IPv6 one (`[::ffff:203.0.113.7]`) is held as that IPv4 address.

### `RelayUrl::url`

```rust
pub fn url(&self) -> &Url
```

The parsed URL in canonical form.

### `RelayUrl::as_str`

```rust
pub fn as_str(&self) -> &str
```

The canonical URL text, ending with `/`.

### `RelayUrl::host`

```rust
pub fn host(&self) -> Host<&str>
```

The host other members dial and verify the TLS certificate against.

### `RelayUrl::port`

```rust
pub fn port(&self) -> u16
```

The TCP port the relay listens on; 443 when the URL names none.

Implements:

```rust
impl Clone for RelayUrl
impl Debug for RelayUrl
impl<'de> Deserialize<'de> for RelayUrl
impl Display for RelayUrl
impl Eq for RelayUrl
impl From<RelayUrl> for String
impl FromStr for RelayUrl
impl Hash for RelayUrl
impl Ord for RelayUrl
impl PartialEq for RelayUrl
impl PartialOrd for RelayUrl
impl Serialize for RelayUrl
impl TryFrom<String> for RelayUrl
```

## enum `ReplyDestination`

`src/event.rs`

```rust
pub enum ReplyDestination {
    Cli,
    Channel {
        protocol: String,
        account: String,
        conversation: String,
    },
    Parent,
}
```

Where a Session sends replies after consuming an interactive input.

- `Cli` — The native CLI interface.
- `Channel` — A conversation on a channel connection.
  - `protocol` — Protocol declared by the channel mapper.
  - `account` — Account identity within the protocol.
  - `conversation` — Conversation within the account.
- `Parent` — The parent Session that delegated to this one.

Implements:

```rust
impl Clone for ReplyDestination
impl Debug for ReplyDestination
impl<'de> Deserialize<'de> for ReplyDestination
impl Eq for ReplyDestination
impl PartialEq for ReplyDestination
impl Serialize for ReplyDestination
```

## enum `RoamFailure`

`src/roam.rs`

```rust
pub enum RoamFailure {
    NotRecorded,
    CopyIncomplete,
    Restarted,
    Obstacle(RoamObstacle),
}
```

Why a tree is still where it was, though it was to go to another node.

- `NotRecorded` — The control plane was asked for the change of holder and recorded none in time.
- `CopyIncomplete` — The other node's copy of the tree was not complete in time.
- `Restarted` — Enco restarted on the node that holds the tree before the tree left it.
- `Obstacle` — Something stood in the way.

Implements:

```rust
impl Clone for RoamFailure
impl Debug for RoamFailure
impl<'de> Deserialize<'de> for RoamFailure
impl Eq for RoamFailure
impl From<RoamObstacle> for RoamFailure
impl PartialEq for RoamFailure
impl Serialize for RoamFailure
```

## enum `RoamObstacle`

`src/roam.rs`

```rust
pub enum RoamObstacle {
    NotMember,
    NotConnected,
    OutOfContact,
    ControlPlaneOutOfReach {
        nodes: Vec<crate::NodeName>,
    },
    ControlPlaneStopped,
    CannotHold(HoldObstacle),
}
```

What stands in the way of a tree that is to go to another node.

- `NotMember` — The other node is no member of the Space.
- `NotConnected` — The node that holds the tree is not connected with the other.
- `OutOfContact` — The other node is out of contact with the rest of the Space, so nothing it did would be
  recorded.
- `ControlPlaneOutOfReach` — The node that holds the tree is not connected with nodes that it takes to record where the
  tree goes.
  - `nodes` — The nodes it is not connected with, at least one.
- `ControlPlaneStopped` — The control plane stopped on the node that holds the tree, until Enco restarts there.
- `CannotHold` — The other node could not go on with the tree.

Implements:

```rust
impl Clone for RoamObstacle
impl Debug for RoamObstacle
impl<'de> Deserialize<'de> for RoamObstacle
impl Eq for RoamObstacle
impl From<HoldObstacle> for RoamObstacle
impl From<RoamObstacle> for RoamFailure
impl PartialEq for RoamObstacle
impl Serialize for RoamObstacle
```

## enum `Role`

`src/message.rs`

```rust
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}
```

The speaker in a canonical model message.

- `System` — Instructions supplied by the composer.
- `User` — Owner input and contextual messages from event producers or the composer.
- `Assistant` — Model output, including proposed calls.
- `Tool` — Settlement of a proposed call.

Implements:

```rust
impl Clone for Role
impl Copy for Role
impl Debug for Role
impl<'de> Deserialize<'de> for Role
impl Eq for Role
impl PartialEq for Role
impl Serialize for Role
```

## struct `RolledBack`

`src/generation.rs`

```rust
pub struct RolledBack {
    pub plugin: crate::PluginName,
    pub from: crate::GenerationCode,
    pub to: Option<crate::PluginCode>,
    pub failure: crate::Failure,
}
```

A committed automatic rollback, also accepted as a Session input when applicable.

- `plugin` — Running plugin name.
- `from` — The generation that failed on trial, with the code it ran.
- `to` — What runs instead: an earlier generation or factory code; absent when nothing can run.
- `failure` — Plugin fault which triggered recovery.

Implements:

```rust
impl Clone for RolledBack
impl Debug for RolledBack
impl<'de> Deserialize<'de> for RolledBack
impl PartialEq for RolledBack
impl Serialize for RolledBack
```

## enum `RoundEnd`

`src/entry.rs`

```rust
pub enum RoundEnd {
    Replied,
    ReplySkipped,
    ToolsSettled,
    Interrupted,
    Cancelled,
    Failed {
        failure: crate::Failure,
        active: crate::ActiveCode,
    },
}
```

Why this Round stopped.

- `Replied` — A reply without tool calls was recorded.
- `ReplySkipped` — The reply ended with `reply_skip` and stays in the Log as a note.
- `ToolsSettled` — All proposed tool calls have durable outcomes.
- `Interrupted` — It was cut off: Enco restarted, or another node took the tree over.
- `Cancelled` — Cancellation was requested and work has stopped.
- `Failed` — The operation stopped with a known failure.
  - `failure` — Classification and details of the failure.
  - `active` — The active configuration and plugin code when this Round failed.

Implements:

```rust
impl Clone for RoundEnd
impl Debug for RoundEnd
impl<'de> Deserialize<'de> for RoundEnd
impl PartialEq for RoundEnd
impl Serialize for RoundEnd
```

## struct `RoundId`

`src/ids.rs`

```rust
pub struct RoundId(/* private field */);
```

Identity of a model request and its tool settlements.

### `RoundId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

### `RoundId::as_u128`

```rust
pub fn as_u128(self) -> u128
```

The full Round identity used to seed deterministic composition randomness.

Implements:

```rust
impl Clone for RoundId
impl Copy for RoundId
impl Debug for RoundId
impl<'de> Deserialize<'de> for RoundId
impl Display for RoundId
impl Eq for RoundId
impl FromStr for RoundId
impl Hash for RoundId
impl JsonSchema for RoundId
impl Ord for RoundId
impl PartialEq for RoundId
impl PartialOrd for RoundId
impl Serialize for RoundId
```

## enum `RunEnd`

`src/entry.rs`

```rust
pub enum RunEnd {
    Completed,
    BudgetExhausted,
    Interrupted,
    Continued,
    Cancelled,
    Backtracked,
    Halted,
    Failed {
        failure: crate::Failure,
    },
}
```

Why this Run stopped.

- `Completed` — The operation completed normally.
- `BudgetExhausted` — The Run exhausted its Round allowance.
- `Interrupted` — It was cut off as Enco restarted or the tree went to another node, and the work waits until
  someone has the Session go on.
- `Continued` — It was cut off in the same way, and another Run follows at once, for an input that waited or
  that the Session left itself.
- `Cancelled` — Cancellation was requested and work has stopped.
- `Backtracked` — The owner went back in the conversation, which stopped it.
- `Halted` — A halt of this Session or an ancestor stopped it.
- `Failed` — The operation stopped with a known failure.
  - `failure` — Classification and details of the failure.

### `RunEnd::answers`

```rust
pub fn answers(&self) -> bool
```

Whether it is handed over instead of a reply, and so answers the inputs that the Run took.

A Run that completed has answered them itself, and one that another follows still owes them
an answer.

Implements:

```rust
impl Clone for RunEnd
impl Debug for RunEnd
impl<'de> Deserialize<'de> for RunEnd
impl Display for RunEnd
impl PartialEq for RunEnd
impl Serialize for RunEnd
```

## struct `RunId`

`src/ids.rs`

```rust
pub struct RunId(/* private field */);
```

Identity of one Run of a Session.

### `RunId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

Implements:

```rust
impl Clone for RunId
impl Copy for RunId
impl Debug for RunId
impl<'de> Deserialize<'de> for RunId
impl Display for RunId
impl Eq for RunId
impl FromStr for RunId
impl Hash for RunId
impl JsonSchema for RunId
impl Ord for RunId
impl PartialEq for RunId
impl PartialOrd for RunId
impl Serialize for RunId
```

## struct `Schedule`

`src/schedule.rs`

```rust
pub struct Schedule {
    pub id: crate::ScheduleId,
    pub session: crate::SessionId,
    pub rule: ScheduleRule,
    pub message: String,
    pub created_at: crate::DateTime<crate::Utc>,
    pub state: ScheduleState,
    pub last: Option<Occurrence>,
}
```

A schedule of reminders to one Session, as its facts give it.

- `id` — Identity used to cancel this schedule and link its delivered Events.
- `session` — The Session whose facts define it, and to which its reminders go.
- `rule` — Rule from which occurrences are derived.
- `message` — Reminder text delivered when due.
- `created_at` — Creation time in UTC.
- `state` — Lifetime state, derived from what is known about it.
- `last` — The latest occurrence that reached the Session's Inbox.

Implements:

```rust
impl Clone for Schedule
impl Debug for Schedule
impl<'de> Deserialize<'de> for Schedule
impl PartialEq for Schedule
impl Serialize for Schedule
```

## enum `ScheduleChange`

`src/schedule.rs`

```rust
pub enum ScheduleChange {
    Created {
        id: crate::ScheduleId,
        rule: ScheduleRule,
        message: String,
        created_at: crate::DateTime<crate::Utc>,
    },
    Cancelled {
        id: crate::ScheduleId,
    },
}
```

A change a call made to its own Session's schedules, committed with its settlement.

- `Created` — The call created a schedule.
  - `id` — The new schedule's identity.
  - `rule` — Rule from which its occurrences are derived.
  - `message` — Reminder text delivered when due.
  - `created_at` — Creation time; the first occurrence follows it.
- `Cancelled` — The call cancelled one of the Session's schedules.
  - `id` — The schedule it stopped.

Implements:

```rust
impl Clone for ScheduleChange
impl Debug for ScheduleChange
impl<'de> Deserialize<'de> for ScheduleChange
impl PartialEq for ScheduleChange
impl Serialize for ScheduleChange
```

## struct `ScheduleFold`

`src/schedule.rs`

```rust
pub struct ScheduleFold {
    /* private fields */
}
```

A Session's schedules, folded by identity from its facts: settlement changes, consumed
owner cancels and consumed reminders.

The same functions fold the Log into the committed view and the pending Inbox into the
effective view.

### `ScheduleFold::new`

```rust
pub fn new(session: SessionId) -> Self
```

Nothing known yet.

### `ScheduleFold::from_rows`

```rust
pub fn from_rows(session: SessionId, rows: impl IntoIterator<Item = Schedule>) -> Self
```

Continue from materialized rows; a row keeps every fact the fold needs.

### `ScheduleFold::apply`

```rust
pub fn apply(&mut self, body: &EntryBody)
```

Apply one fact of the Session's own Log.

### `ScheduleFold::consume`

```rust
pub fn consume(&mut self, event: &Event)
```

Apply one input the Session consumed or will consume: an owner's cancel or a reminder.

### `ScheduleFold::unknown`

```rust
pub fn unknown(&self) -> impl Iterator<Item = ScheduleId> + '_
```

Facts about schedules this Session never created, which no producer may record.

### `ScheduleFold::get`

```rust
pub fn get(&self, id: ScheduleId) -> Option<Schedule>
```

One schedule, if this Session created it.

### `ScheduleFold::rows`

```rust
pub fn rows(&self) -> Vec<Schedule>
```

Every schedule this Session created, in identity order.

Implements:

```rust
impl Clone for ScheduleFold
impl Debug for ScheduleFold
impl PartialEq for ScheduleFold
```

## struct `ScheduleId`

`src/ids.rs`

```rust
pub struct ScheduleId(/* private field */);
```

Identity of a durable schedule.

### `ScheduleId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

Implements:

```rust
impl Clone for ScheduleId
impl Copy for ScheduleId
impl Debug for ScheduleId
impl<'de> Deserialize<'de> for ScheduleId
impl Display for ScheduleId
impl Eq for ScheduleId
impl FromStr for ScheduleId
impl Hash for ScheduleId
impl JsonSchema for ScheduleId
impl Ord for ScheduleId
impl PartialEq for ScheduleId
impl PartialOrd for ScheduleId
impl Serialize for ScheduleId
```

## enum `ScheduleRule`

`src/schedule.rs`

```rust
pub enum ScheduleRule {
    Once {
        at: crate::DateTime<crate::Utc>,
    },
    Cron {
        expr: String,
        timezone: Option<crate::Tz>,
    },
}
```

One instant or a recurring pattern interpreted in local time.

- `Once` — A single future instant.
  - `at` — Planned delivery time in UTC.
- `Cron` — A five-field cron expression (minute, hour, day, month, weekday).
  - `expr` — Pattern as provided by the caller.
  - `timezone` — IANA time zone; absent means follow the owner's configured zone.

Implements:

```rust
impl Clone for ScheduleRule
impl Debug for ScheduleRule
impl<'de> Deserialize<'de> for ScheduleRule
impl PartialEq for ScheduleRule
impl Serialize for ScheduleRule
```

## enum `ScheduleState`

`src/schedule.rs`

```rust
pub enum ScheduleState {
    Active,
    Done,
    Cancelled,
}
```

Schedule lifetime.

- `Active` — Future occurrences may be delivered.
- `Done` — Its one occurrence reached the Session.
- `Cancelled` — Cancelled; a cancel wins over any other fact.

Implements:

```rust
impl Clone for ScheduleState
impl Copy for ScheduleState
impl Debug for ScheduleState
impl<'de> Deserialize<'de> for ScheduleState
impl Eq for ScheduleState
impl PartialEq for ScheduleState
impl Serialize for ScheduleState
```

## struct `SchemaError`

`src/schema.rs`

```rust
pub struct SchemaError {
    /* private fields */
}
```

Why a declared schema is outside the canonical subset, and where, as a JSON Pointer.

Implements:

```rust
impl Clone for SchemaError
impl Debug for SchemaError
impl Display for SchemaError
impl Eq for SchemaError
impl Error for SchemaError
impl PartialEq for SchemaError
```

## enum `Scope`

`src/intent.rs`

```rust
pub enum Scope {
    Space,
    Node,
}
```

Whether a unit of intent, a registration or a secret belongs to the Space or to one node.

What belongs to the Space is the same on every node and changes through the control plane.
What belongs to a node is changed by that node alone, and no other node holds it.

- `Space` — It belongs to the Space.
- `Node` — It belongs to one node.

### `Scope::configuration`

```rust
pub fn configuration(self) -> IntentPath
```

The configuration file of the scope.

Implements:

```rust
impl Clone for Scope
impl Copy for Scope
impl Debug for Scope
impl<'de> Deserialize<'de> for Scope
impl Eq for Scope
impl Hash for Scope
impl Ord for Scope
impl PartialEq for Scope
impl PartialOrd for Scope
impl Serialize for Scope
```

## struct `Sealed`

`src/secret.rs`

```rust
pub struct Sealed {
    pub to: std::collections::BTreeSet<crate::NodeId>,
    pub ciphertext: String,
}
```

A value sealed to some nodes: one ciphertext each of them can open.

The node that sets the value seals it once, and whoever records it keeps the ciphertext as it
is. Sealing is randomized, so two sealings of one value differ.

- `to` — The nodes that can open it.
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

## struct `SealingKey`

`src/node.rs`

```rust
pub struct SealingKey(/* private field */);
```

The public half of the key pair a member receives secrets with, as text.

Its format belongs to the secrets store, which alone reads it; here it is carried as it is.

### `SealingKey::new`

```rust
pub fn new(text: String) -> Self
```

The key written as `text`, which only a secrets store checks.

### `SealingKey::as_str`

```rust
pub fn as_str(&self) -> &str
```

The key as text.

Implements:

```rust
impl Clone for SealingKey
impl Debug for SealingKey
impl<'de> Deserialize<'de> for SealingKey
impl Eq for SealingKey
impl Hash for SealingKey
impl PartialEq for SealingKey
impl Serialize for SealingKey
```

## struct `SecretName`

`src/secret.rs`

```rust
pub struct SecretName(/* private field */);
```

The name the owner gives a secret, by which configuration refers to it.

Intent, records and the Log hold only the name; the value stays in a node's secrets store.

### `SecretName::RULE`

```rust
const RULE: &str = "letters, digits and underscores";
```

The naming rule, as messages and argument descriptions state it.

### `SecretName::as_str`

```rust
pub fn as_str(&self) -> &str
```

The validated name.

Implements:

```rust
impl Clone for SecretName
impl Debug for SecretName
impl Deref for SecretName
impl<'de> Deserialize<'de> for SecretName
impl Display for SecretName
impl Eq for SecretName
impl FromStr for SecretName
impl Hash for SecretName
impl Ord for SecretName
impl PartialEq for SecretName
impl PartialOrd for SecretName
impl Serialize for SecretName
```

## struct `SecretRecord`

`src/secret.rs`

```rust
pub struct SecretRecord {
    pub name: SecretName,
    pub version: u64,
    pub sealed: Option<Sealed>,
}
```

A secret's name as it is recorded: the Space's by the control plane, a node's own by that node.

The name holds a value while `sealed` is present.

- `name` — The secret's name.
- `version` — How often the name was set or removed, so a version never repeats; one after the first set.
- `sealed` — The value, sealed to the nodes that can open it; none once it was removed.

### `SecretRecord::given`

```rust
pub fn given(name: SecretName, sealed: Sealed, earlier: Option<&Self>) -> Self
```

The record of `name` once it is given the value `sealed`; `earlier` is its record until
then, none for a name never set.

### `SecretRecord::removed`

```rust
pub fn removed(&self) -> Option<Self>
```

This record once its value is removed; none when it holds none to remove.

The removal counts as a version, so the name's next value never has one seen before.

Implements:

```rust
impl Clone for SecretRecord
impl Debug for SecretRecord
impl Eq for SecretRecord
impl Hash for SecretRecord
impl PartialEq for SecretRecord
```

## struct `Seq`

`src/ids.rs`

```rust
pub struct Seq(pub u64);
```

The number of an entry in its Session's Log: they count from one, on through every hold.

Implements:

```rust
impl Clone for Seq
impl Copy for Seq
impl Debug for Seq
impl<'de> Deserialize<'de> for Seq
impl Eq for Seq
impl Hash for Seq
impl Ord for Seq
impl PartialEq for Seq
impl PartialOrd for Seq
impl Serialize for Seq
```

## struct `SessionId`

`src/ids.rs`

```rust
pub struct SessionId(/* private field */);
```

Durable identity of a conversation and its Log.

### `SessionId::new`

```rust
pub fn new() -> Self
```

Allocate a globally unique identity, independent of ordering.

Implements:

```rust
impl Clone for SessionId
impl Copy for SessionId
impl Debug for SessionId
impl<'de> Deserialize<'de> for SessionId
impl Display for SessionId
impl Eq for SessionId
impl FromStr for SessionId
impl Hash for SessionId
impl JsonSchema for SessionId
impl Ord for SessionId
impl PartialEq for SessionId
impl PartialOrd for SessionId
impl Serialize for SessionId
```

## struct `SessionName`

`src/session_name.rs`

```rust
pub struct SessionName(/* private field */);
```

A Session's full name, made of validated segments separated by `/`.

### `SessionName::root`

```rust
pub fn root(name: &str) -> Result<Self, InvalidSessionName>
```

Validate a single-segment name for a root Session.

### `SessionName::child`

```rust
pub fn child(&self, short: &str) -> Result<Self, InvalidSessionName>
```

Append one validated child segment to this Session's full name.

### `SessionName::numbered`

```rust
pub fn numbered(&self, number: u64) -> Self
```

This name with `-<number>` appended to its last segment, which stays a valid segment.

The authority over a name uses it to find a free one when the requested name is taken.

### `SessionName::is_root`

```rust
pub fn is_root(&self) -> bool
```

Whether this name contains only a root segment.

### `SessionName::short_name`

```rust
pub fn short_name(&self) -> &str
```

The final segment, relative to the parent when there is one.

### `SessionName::depth`

```rust
pub fn depth(&self) -> u32
```

Number of ancestors expressed by this name; roots have depth zero.

### `SessionName::segments`

```rust
pub fn segments(&self) -> impl Iterator<Item = &str>
```

The segments from the root down to this Session.

### `SessionName::as_str`

```rust
pub fn as_str(&self) -> &str
```

The validated full name.

Implements:

```rust
impl AsRef<str> for SessionName
impl Borrow<str> for SessionName
impl Clone for SessionName
impl Debug for SessionName
impl Deref for SessionName
impl<'de> Deserialize<'de> for SessionName
impl Display for SessionName
impl Eq for SessionName
impl From<SessionName> for String
impl FromStr for SessionName
impl Hash for SessionName
impl Ord for SessionName
impl PartialEq for SessionName
impl PartialOrd for SessionName
impl Serialize for SessionName
```

## struct `SessionRecord`

`src/session.rs`

```rust
pub struct SessionRecord {
    pub id: crate::SessionId,
    pub name: crate::SessionName,
    pub root: crate::SessionId,
    pub parent: Option<SessionRef>,
    pub created_at: crate::DateTime<crate::Utc>,
    pub created_in: crate::Epoch,
    pub archived_at: Option<crate::DateTime<crate::Utc>>,
    pub log_ended: bool,
    pub binding: crate::Binding,
    pub profile: crate::ProfileName,
    pub working_dir: crate::WorkingDir,
}
```

Persistent Session identity, execution binding, selected profile and working directory.

- `id` — Identity joining the Session’s Inbox, Log and execution binding.
- `name` — Human-readable full name, unique among unarchived Sessions.
- `root` — The root of the tree it is in, itself for a root.
- `parent` — Parent fixed at creation; absent for a root Session.
- `created_at` — Creation time in UTC.
- `created_in` — The hold of the tree it was created in.
- `archived_at` — Time this Session stopped accepting inputs; absent while unarchived.
- `log_ended` — Whether the Log has ended: the Session took the halt of its archive, and nothing is
  appended after that.
- `binding` — Who executes this Session: the Binding of its root, which holds for the whole tree.
- `profile` — Name of the configuration selected at the next Round boundary.
- `working_dir` — Working directory sampled at the next Round boundary.

### `SessionRecord::reference`

```rust
pub fn reference(&self) -> SessionRef
```

The Session's identity with its name, as other records name it.

### `SessionRecord::consume`

```rust
pub fn consume(&mut self, event: &crate::EventBody)
```

Apply one input the Session consumed, or will consume: only a command acting on the
Session changes its row.

The same function folds the Log into the committed view and the pending Inbox into the
effective view, so the two views cannot disagree about what a command does.

### `SessionRecord::apply`

```rust
pub fn apply(&mut self, body: &crate::EntryBody)
```

Apply one fact of the Session's own Log.

### `SessionRecord::fold`

```rust
pub fn fold<'a>(creation: &Creation, root: SessionId, binding: Binding, archived_at: Option<DateTime<Utc>>, log: impl IntoIterator<Item = &'a crate::EntryBody>) -> Self
```

The materialized row: the creation record, the recorded archive and the Session's own Log,
in the tree of `root`, executed as `binding` says.

Implements:

```rust
impl Clone for SessionRecord
impl Debug for SessionRecord
impl<'de> Deserialize<'de> for SessionRecord
impl PartialEq for SessionRecord
impl Serialize for SessionRecord
```

## struct `SessionRef`

`src/session.rs`

```rust
pub struct SessionRef {
    pub id: crate::SessionId,
    pub name: crate::SessionName,
}
```

A Session's stable identity with its resolved name for inspection.

- `id` — Identity used by the Session's durable records.
- `name` — Human-readable name resolved by the record owner.

Implements:

```rust
impl Clone for SessionRef
impl Debug for SessionRef
impl<'de> Deserialize<'de> for SessionRef
impl Eq for SessionRef
impl Hash for SessionRef
impl PartialEq for SessionRef
impl Serialize for SessionRef
```

## enum `Settlement`

`src/tool.rs`

```rust
pub enum Settlement {
    Ok,
    Failed {
        failure: Failure,
    },
    Unknown {
        failure: Failure,
    },
}
```

Durable execution outcome, without the text the model reads of it.

- `Ok` — The operation completed successfully.
- `Failed` — The operation failed with known effects.
  - `failure` — Classification and details of the failure.
- `Unknown` — Effects may already have occurred; never retry automatically.
  - `failure` — Classification and details of the failure.

Implements:

```rust
impl Clone for Settlement
impl Debug for Settlement
impl<'de> Deserialize<'de> for Settlement
impl PartialEq for Settlement
impl Serialize for Settlement
```

## struct `Source`

`src/plan.rs`

```rust
pub struct Source {
    pub id: String,
    pub hash: crate::ContentHash,
}
```

A source that the composer's words render, named and hashed by the composer.

- `id` — The composer's name for the source, such as `memory:<id>`.
- `hash` — Content hash of the source's original text, before formatting.

Implements:

```rust
impl Clone for Source
impl Debug for Source
impl<'de> Deserialize<'de> for Source
impl PartialEq for Source
impl Serialize for Source
```

## struct `SourceDirectory`

`src/registration.rs`

```rust
pub struct SourceDirectory {
    pub tree: crate::ContentHash,
    pub sdk: crate::ContentHash,
    pub artifact: crate::ContentHash,
}
```

A plugin's source directory as it was built: its files, and the component bytes they gave.

- `tree` — Content address of its files, as the manifest that lists them.
- `sdk` — Content address of the SDK it was built with, as the host that built it gives it.
- `artifact` — Content address of the component bytes it was built into.

Implements:

```rust
impl Clone for SourceDirectory
impl Copy for SourceDirectory
impl Debug for SourceDirectory
impl<'de> Deserialize<'de> for SourceDirectory
impl Eq for SourceDirectory
impl Hash for SourceDirectory
impl PartialEq for SourceDirectory
impl Serialize for SourceDirectory
```

## struct `Statement`

`src/memory.rs`

```rust
pub struct Statement(/* private field */);
```

What a memory says: a nonempty text of bounded length, with no whitespace around it.

### `Statement::MAX_CHARS`

```rust
const MAX_CHARS: usize = 2_000;
```

Maximum number of Unicode characters in a statement.

### `Statement::as_str`

```rust
pub fn as_str(&self) -> &str
```

The text.

Implements:

```rust
impl Clone for Statement
impl Debug for Statement
impl<'de> Deserialize<'de> for Statement
impl Display for Statement
impl Eq for Statement
impl FromStr for Statement
impl Hash for Statement
impl JsonSchema for Statement
impl PartialEq for Statement
impl Serialize for Statement
```

## enum `StopReason`

`src/attempt.rs`

```rust
pub enum StopReason {
    EndTurn,
    ToolCalls,
    MaxTokens,
    Other,
}
```

Provider-reported completion boundary.

- `EndTurn` — The provider finished its reply.
- `ToolCalls` — The provider requested tools.
- `MaxTokens` — The output limit was reached.
- `Other` — A provider-specific stopping condition.

Implements:

```rust
impl Clone for StopReason
impl Copy for StopReason
impl Debug for StopReason
impl<'de> Deserialize<'de> for StopReason
impl Eq for StopReason
impl PartialEq for StopReason
impl Serialize for StopReason
```

## struct `StoredOutcome`

`src/tool.rs`

```rust
pub struct StoredOutcome {
    pub outcome: Settlement,
    pub content: String,
    pub full: Option<crate::ContentHash>,
    pub images: Vec<crate::Image>,
    pub outgoing: Option<crate::Outgoing>,
    pub background: Option<crate::BackgroundCommand>,
}
```

An `Outcome` as the settlement of the call records it: the text the model reads, and what is
long by address, in the store of the node that has it.

- `outcome` — Known or uncertain result of execution.
- `content` — Exact model-visible result text.
- `full` — Address of the complete text when `content` is only its beginning.
- `images` — Images for the model, in order.
- `outgoing` — Content handed to the current reply destination with the settlement.
- `background` — The command the call left running.

### `StoredOutcome::blobs`

```rust
pub fn blobs(&self) -> Vec<ContentHash>
```

The blobs it names: the complete text, the images and the outgoing file.

Implements:

```rust
impl Clone for StoredOutcome
impl Debug for StoredOutcome
impl<'de> Deserialize<'de> for StoredOutcome
impl PartialEq for StoredOutcome
impl Serialize for StoredOutcome
```

## enum `TakeoverBy`

`src/roam.rs`

```rust
pub enum TakeoverBy {
    Owner,
    Absence {
        absence: crate::AbsenceId,
    },
}
```

What allows a tree to be taken over from the node that holds it.

- `Owner` — The owner confirmed it. That node may be going on with the tree all the while.
- `Absence` — That node was away for so long that it goes on with nothing any more.
  - `absence` — The absence, which had not ended.

Implements:

```rust
impl Clone for TakeoverBy
impl Copy for TakeoverBy
impl Debug for TakeoverBy
impl<'de> Deserialize<'de> for TakeoverBy
impl Eq for TakeoverBy
impl Hash for TakeoverBy
impl PartialEq for TakeoverBy
impl Serialize for TakeoverBy
```

## struct `TextTooLong`

`src/registered_text.rs`

```rust
pub struct TextTooLong {
    pub bytes: usize,
}
```

A text longer than a registration carries.

- `bytes` — The length of the refused text, in bytes.

Implements:

```rust
impl Clone for TextTooLong
impl Debug for TextTooLong
impl Display for TextTooLong
impl Eq for TextTooLong
impl Error for TextTooLong
impl PartialEq for TextTooLong
```

## struct `ToolCall`

`src/message.rs`

```rust
pub struct ToolCall {
    pub id: crate::CallId,
    pub provider_id: String,
    pub name: String,
    pub arguments: String,
}
```

A proposed invocation; arguments are normalized only when dispatched.

- `id` — Fresh identity assigned by the host adapter when accepting a Completion.
- `provider_id` — Original service call ID, empty when the service assigned none.
- `name` — Tool name selected by the model from the disclosed definitions.
- `arguments` — Raw provider arguments, parsed only at dispatch.

Implements:

```rust
impl Clone for ToolCall
impl Debug for ToolCall
impl<'de> Deserialize<'de> for ToolCall
impl PartialEq for ToolCall
impl Serialize for ToolCall
```

## enum `ToolCode`

`src/tool_code.rs`

```rust
pub enum ToolCode {
    Plugin(CodeRef),
    Native(NativeCode),
}
```

The code behind a tool call: a plugin's, or the host's own.

- `Plugin` — A plugin's exported tool.
- `Native` — A tool linked into the host binary.

Implements:

```rust
impl Clone for ToolCode
impl Debug for ToolCode
impl<'de> Deserialize<'de> for ToolCode
impl Eq for ToolCode
impl PartialEq for ToolCode
impl Serialize for ToolCode
```

## struct `ToolResult`

`src/message.rs`

```rust
pub struct ToolResult {
    pub call: crate::CallId,
    pub provider_id: String,
    pub content: String,
    pub is_error: bool,
}
```

Model-facing settlement linked to the original provider call ID.

- `call` — Host identity of the proposed tool call.
- `provider_id` — Original service call ID, retained when returning tool results.
- `content` — Exact model-visible result text.
- `is_error` — Whether this is a failed or unknown tool outcome.

Implements:

```rust
impl Clone for ToolResult
impl Debug for ToolResult
impl<'de> Deserialize<'de> for ToolResult
impl PartialEq for ToolResult
impl Serialize for ToolResult
```

## struct `ToolSpec`

`src/tool.rs`

```rust
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: crate::InputSchema,
    pub effect: Effect,
}
```

A model-facing tool contract; its name is unique within a Round snapshot.

It is recorded only as a `DisclosedTool`.

- `name` — Name accepted in model tool proposals and matched by dispatch.
- `description` — Instructions explaining the capability to the model.
- `input_schema` — The argument object; dispatch checks every call against it before the tool runs.
- `effect` — Mutation semantics used when recovering an unsettled call.

### `ToolSpec::of`

```rust
pub fn of<A: JsonSchema>(name: impl Into<String>, description: impl Into<String>, effect: Effect) -> Result<Self, SchemaError>
```

Declare a tool whose arguments are `A`; the schema comes from `A` and its field
documentation.

Implements:

```rust
impl Clone for ToolSpec
impl Debug for ToolSpec
impl From<&ToolSpec> for DisclosedTool
impl PartialEq for ToolSpec
```

## enum `TreeChange`

`src/tree_commit.rs`

```rust
pub enum TreeChange {
    Appended {
        session: crate::SessionId,
        entries: Vec<crate::Entry>,
    },
    ChildArchived(Archive),
}
```

What one commit did to its tree.

- `Appended` — A Session's Log got entries.
  - `session` — The Session whose Log it is.
  - `entries` — The entries, at least one, in the order of the Log.
- `ChildArchived` — A child was archived, with every Session under it that was not.

### `TreeChange::facts`

```rust
pub fn facts(&self) -> impl Iterator<Item = &EntryBody>
```

The facts it appended to a Log; none for an archive.

Implements:

```rust
impl Clone for TreeChange
impl Debug for TreeChange
impl<'de> Deserialize<'de> for TreeChange
impl PartialEq for TreeChange
impl Serialize for TreeChange
```

## struct `TreeCommit`

`src/tree_commit.rs`

```rust
pub struct TreeCommit {
    pub pos: crate::CommitPos,
    pub change: TreeChange,
}
```

One commit to a tree: a root with every Session under it.

The commits of a tree up to one position, with the root's creation record, give every row and
Log of the tree as its holder had them then.

- `pos` — Where it stands in the tree.
- `change` — What it did.

Implements:

```rust
impl Clone for TreeCommit
impl Debug for TreeCommit
impl<'de> Deserialize<'de> for TreeCommit
impl PartialEq for TreeCommit
impl Serialize for TreeCommit
```

## struct `UnsettledRoam`

`src/roam.rs`

```rust
pub struct UnsettledRoam {
    pub to: crate::NodeRef,
    pub by: Option<crate::SessionRef>,
    pub command: Option<crate::CommandId>,
}
```

A roam that a root is to carry out, or is in the middle of.

- `to` — Where the tree is to go.
- `by` — The root, when it decided to go; absent when the owner asked it to.
- `command` — The command that asks for the change of holder, once it may have been handed over; none
  while it certainly was not.

Implements:

```rust
impl Clone for UnsettledRoam
impl Debug for UnsettledRoam
impl Eq for UnsettledRoam
impl PartialEq for UnsettledRoam
```

## struct `Unviewable`

`src/image.rs`

```rust
pub struct Unviewable {
    pub what: String,
    pub reason: UnviewableReason,
}
```

Part of a message's content kept only as a description, such as a location or an attachment
that could not be fetched.

- `what` — A plain description such as report.pdf, voice message or location, not a protocol type
  name.
- `reason` — Why it cannot be shown.

Implements:

```rust
impl Clone for Unviewable
impl Debug for Unviewable
impl<'de> Deserialize<'de> for Unviewable
impl Eq for Unviewable
impl PartialEq for Unviewable
impl Serialize for Unviewable
```

## enum `UnviewableReason`

`src/image.rs`

```rust
pub enum UnviewableReason {
    Unsupported,
    Unavailable(String),
}
```

Why part of a message is kept only as a description.

- `Unsupported` — It is not a file Enco can keep, such as a location or a poll.
- `Unavailable` — It could not be retrieved, for this reason.

Implements:

```rust
impl Clone for UnviewableReason
impl Debug for UnviewableReason
impl<'de> Deserialize<'de> for UnviewableReason
impl Eq for UnviewableReason
impl PartialEq for UnviewableReason
impl Serialize for UnviewableReason
```

## enum `Uptime`

`src/node.rs`

```rust
pub enum Uptime {
    AlwaysOn,
    OftenOffline,
}
```

Whether the machine of a full node is there all the time, as the owner says.

- `AlwaysOn` — It is, so losing contact with it means that something went wrong.
- `OftenOffline` — It is not, such as a laptop: losing contact with it is nothing out of the ordinary.

Implements:

```rust
impl Clone for Uptime
impl Copy for Uptime
impl Debug for Uptime
impl<'de> Deserialize<'de> for Uptime
impl Eq for Uptime
impl Hash for Uptime
impl PartialEq for Uptime
impl Serialize for Uptime
```

## struct `Usage`

`src/attempt.rs`

```rust
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: Option<u64>,
}
```

Token counts reported by the provider.

- `input_tokens` — Total input tokens reported by the provider.
- `output_tokens` — Total output tokens reported by the provider.
- `cached_input_tokens` — Cached input tokens, if the provider reports them.

Implements:

```rust
impl Clone for Usage
impl Debug for Usage
impl<'de> Deserialize<'de> for Usage
impl PartialEq for Usage
impl Serialize for Usage
```

## struct `Variable`

`src/variable.rs`

```rust
pub struct Variable {
    pub name: VariableName,
    pub value: VariableValue,
    pub origin: crate::Scope,
}
```

One registered variable as status and a Round's composer are told of it: never a secret's
value.

- `name` — The variable's name.
- `value` — What a process is given for it.
- `origin` — Whose `env` table sets it: the Space's `config.toml`, or the node's own `node/config.toml`.

Implements:

```rust
impl Clone for Variable
impl Debug for Variable
impl<'de> Deserialize<'de> for Variable
impl Eq for Variable
impl PartialEq for Variable
impl Serialize for Variable
```

## struct `VariableName`

`src/variable.rs`

```rust
pub struct VariableName(/* private field */);
```

The name of an environment variable, which every shell can refer to.

### `VariableName::RULE`

```rust
const RULE: &str = "letters, digits and underscores, not starting with a digit";
```

The naming rule, as messages state it.

### `VariableName::as_str`

```rust
pub fn as_str(&self) -> &str
```

The validated name.

Implements:

```rust
impl Clone for VariableName
impl Debug for VariableName
impl<'de> Deserialize<'de> for VariableName
impl Display for VariableName
impl Eq for VariableName
impl FromStr for VariableName
impl Hash for VariableName
impl Ord for VariableName
impl PartialEq for VariableName
impl PartialOrd for VariableName
impl Serialize for VariableName
```

## enum `VariableValue`

`src/variable.rs`

```rust
pub enum VariableValue {
    Text(String),
    Secret(crate::SecretName),
    Unset(crate::SecretName),
}
```

What a process is given for a registered variable, without a secret's value.

- `Text` — This text, as registered.
- `Secret` — The value of the secret with this name.
- `Unset` — Nothing: the variable names this secret, which the node cannot open, so the process runs
  without the variable.

Implements:

```rust
impl Clone for VariableValue
impl Debug for VariableValue
impl<'de> Deserialize<'de> for VariableValue
impl Eq for VariableValue
impl PartialEq for VariableValue
impl Serialize for VariableValue
```

## struct `WorkingDir`

`src/working_dir.rs`

```rust
pub struct WorkingDir {
    pub node: crate::NodeId,
    /* private fields */
}
```

A node's absolute UTF-8 directory path; availability is checked only when a tool needs it.

- `node` — Node whose file system holds the directory.

### `WorkingDir::new`

```rust
pub fn new(node: NodeId, path: PathBuf) -> Result<Self, InvalidWorkingDir>
```

Fix a node and absolute UTF-8 path without checking the file system.

### `WorkingDir::path`

```rust
pub fn path(&self) -> &Path
```

Absolute path on the named node, without any availability guarantee.

### `WorkingDir::path_str`

```rust
pub fn path_str(&self) -> &str
```

Absolute path as UTF-8, guaranteed by construction.

Implements:

```rust
impl Clone for WorkingDir
impl Debug for WorkingDir
impl<'de> Deserialize<'de> for WorkingDir
impl Eq for WorkingDir
impl Hash for WorkingDir
impl PartialEq for WorkingDir
impl Serialize for WorkingDir
```

## fn `is_name_segment`

`src/profile.rs`

```rust
pub fn is_name_segment(name: &str) -> bool
```

Whether a name is one nonempty segment, without slashes, whitespace or controls, and not `.` or `..`.

## fn `parse_arguments`

`src/tool.rs`

```rust
pub fn parse_arguments<A: DeserializeOwned>(arguments: serde_json::Map<String, serde_json::Value>) -> Result<A, Failure>
```

Parse a call's arguments into the tool's argument type.

Dispatch has already checked them against the declared schema, so this fails only on rules the
type enforces itself, such as the characters allowed in a plugin name.

## fn `transcribe_name_segment`

`src/session_name.rs`

```rust
pub fn transcribe_name_segment(text: &str) -> Option<String>
```

Turn external text into one name segment; return none when no valid segment remains.

## fn `unanswered_input`

`src/delivery/state.rs`

```rust
pub fn unanswered_input(entries: &[crate::Entry]) -> Option<&crate::Event>
```

Latest interactive input still waiting for a final reply or an unsuccessful Run result.

Mid-Run messages and skipped replies do not answer it; a consumed halt invalidates the wait.

## fn `unanswered_input_reach`

`src/delivery/state.rs`

```rust
pub fn unanswered_input_reach(entries: &[crate::Entry]) -> Option<crate::LogPos>
```

How far back `unanswered_input` reads: to the latest answer, halt or input that asks for a
reply; `None` when `entries` hold none of them.

## fn `unsettled_roam`

`src/roam.rs`

```rust
pub fn unsettled_roam(entries: &[crate::Entry], root: &crate::SessionRef, here: crate::NodeId) -> Option<UnsettledRoam>
```

The roam that `root`, on node `here`, is to carry out, by the end of its Log.

The latest request counts. One to go where the root is asks for nothing, and a halt or a
backtrack consumed after a request supersedes it as it does the inputs before it.

## fn `unsettled_roam_reach`

`src/roam.rs`

```rust
pub fn unsettled_roam_reach(entries: &[crate::Entry]) -> Option<crate::LogPos>
```

How far back `unsettled_roam` reads: to the latest request, step or end of a roam, or start of a
Round; `None` when `entries` hold none of them.

## type `InstructionsChanges`

`src/instructions.rs`

```rust
pub type InstructionsChanges = std::collections::BTreeMap<InstructionsFile, crate::FileChange<crate::RegisteredText>>;
```

What one registration does to each file of standing instructions it changes.

## const `CONFIGURATION_FILE`

`src/intent.rs`

```rust
pub const CONFIGURATION_FILE: &str = "config.toml";
```

The owner's configuration file, relative to the Enco home.

## const `DEFAULT_PROFILE`

`src/session.rs`

```rust
pub const DEFAULT_PROFILE: &str = "default";
```

Profile selected when a Session is created; every node configuration must define it.

## const `MAIN_SESSION`

`src/session.rs`

```rust
pub const MAIN_SESSION: &str = "main";
```

Name of the root Session that the owner's messages go to when they name no other.

## const `NODE_DIRECTORY`

`src/intent.rs`

```rust
pub const NODE_DIRECTORY: &str = "node";
```

The directory holding the intent of the node the home is on, relative to the Enco home.

## const `OWNER_INSTRUCTIONS_FILE`

`src/instructions.rs`

```rust
pub const OWNER_INSTRUCTIONS_FILE: &str = "AGENTS.md";
```

The owner instructions file, relative to the Enco home.

## const `PLUGINS_DIRECTORY`

`src/intent.rs`

```rust
pub const PLUGINS_DIRECTORY: &str = "plugins";
```

The directory holding one source directory per plugin, relative to the Enco home.

## const `PROFILES_DIRECTORY`

`src/instructions.rs`

```rust
pub const PROFILES_DIRECTORY: &str = "profiles";
```

The directory holding one instructions file per profile, relative to the Enco home.

## const `REASON_PLACEHOLDER`

`src/reason.rs`

```rust
pub const REASON_PLACEHOLDER: &str = "<why>";
```

Reserved marker in suggested calls; it is never an acceptable registration reason.

# module `enco_core::code`

`src/tool.rs`

Stable failure codes shared with WIT plugins.

- const `code::CANCELLED` — Execution stopped in response to its cancellation token.
- const `code::CHANNEL_CONVERSATION_GONE` — The target conversation no longer exists in the protocol; the connection forgets its route.
- const `code::CHANNEL_INVALID_STATE` — The channel mapper cannot resume this protocol state; the connection may restart from none.
- const `code::CHANNEL_NETWORK` — A channel request failed in transport, before a protocol response was read.
- const `code::COMPOSE_FAILED` — The composer could not prepare a request.
- const `code::CONFIG_INVALID` — A registered configuration table is invalid for the current host.
- const `code::CONTEXT_FAILED` — A context source could not read its authoritative content.
- const `code::CONTEXT_OVERFLOW` — No valid request fits: the smallest one exceeds the configured window, or the service keeps turning shrunk requests away as too large.
- const `code::CREDENTIAL_UNAVAILABLE` — A credential could not be filled from its secret, so nothing was sent with it.
- const `code::ENDPOINT_ELSEWHERE` — The endpoint's `nodes` leave out this node.
- const `code::INTERRUPTED` — The work was cut off before the operation was settled.
- const `code::NOT_DISPATCHED` — A proposed invocation never reached its tool.
- const `code::PLAN_INVALID` — The composer’s plan violates the execution contract.
- const `code::PLUGIN_CONTRACT` — The component returned data that violates its WIT interface contract.
- const `code::PLUGIN_LOAD` — A registered component could not be loaded by the runtime.
- const `code::PLUGIN_REJECTED` — An explicit deployment or rollback could not be accepted.
- const `code::PLUGIN_ROLLED_BACK` — The Round's bound generation has been marked failed.
- const `code::PLUGIN_TRAP` — The component trapped or could not be instantiated or invoked.
- const `code::PLUGIN_UNAVAILABLE` — No active generation exports the caller's required interface.
- const `code::PROFILE_UNKNOWN` — The Session refers to a profile absent from the current node configuration.
- const `code::PROVIDER_AUTH` — The service rejected the configured credentials.
- const `code::PROVIDER_BAD_REQUEST` — The adapter or service rejected the request.
- const `code::PROVIDER_BAD_RESPONSE` — The service's answer is unusable: it violates the protocol or fails the caller's check.
- const `code::PROVIDER_NETWORK` — The provider request failed in transport.
- const `code::PROVIDER_RATE_LIMITED` — The service asked the caller to slow down.
- const `code::PROVIDER_SERVER` — The service returned a server error.
- const `code::TIMEOUT` — The operation exceeded its deadline.
- const `code::TOOL_FAILED` — A dispatched tool returned a known failure.
- const `code::TOOL_INVALID_ARGUMENTS` — The tool cannot accept the supplied argument object.
- const `code::TOOL_REFUSED` — Dispatch refused the call before it reached its tool because a condition of the call does not hold now; the message names it.
- const `code::TOOL_UNAVAILABLE` — The proposed tool is absent from this Round’s disclosure or snapshot.

## const `code::CANCELLED`

`src/tool.rs`

```rust
pub const CANCELLED: &str = "cancelled";
```

Execution stopped in response to its cancellation token.

## const `code::CHANNEL_CONVERSATION_GONE`

`src/tool.rs`

```rust
pub const CHANNEL_CONVERSATION_GONE: &str = "channel.conversation_gone";
```

The target conversation no longer exists in the protocol; the connection forgets its route.

## const `code::CHANNEL_INVALID_STATE`

`src/tool.rs`

```rust
pub const CHANNEL_INVALID_STATE: &str = "channel.invalid_state";
```

The channel mapper cannot resume this protocol state; the connection may restart from none.

## const `code::CHANNEL_NETWORK`

`src/tool.rs`

```rust
pub const CHANNEL_NETWORK: &str = "channel.network";
```

A channel request failed in transport, before a protocol response was read.

## const `code::COMPOSE_FAILED`

`src/tool.rs`

```rust
pub const COMPOSE_FAILED: &str = "compose.failed";
```

The composer could not prepare a request.

## const `code::CONFIG_INVALID`

`src/tool.rs`

```rust
pub const CONFIG_INVALID: &str = "config.invalid";
```

A registered configuration table is invalid for the current host.

## const `code::CONTEXT_FAILED`

`src/tool.rs`

```rust
pub const CONTEXT_FAILED: &str = "context.failed";
```

A context source could not read its authoritative content.

## const `code::CONTEXT_OVERFLOW`

`src/tool.rs`

```rust
pub const CONTEXT_OVERFLOW: &str = "context.overflow";
```

No valid request fits: the smallest one exceeds the configured window, or the service
keeps turning shrunk requests away as too large.

## const `code::CREDENTIAL_UNAVAILABLE`

`src/tool.rs`

```rust
pub const CREDENTIAL_UNAVAILABLE: &str = "credential.unavailable";
```

A credential could not be filled from its secret, so nothing was sent with it.

Returned for a tool plugin's fixed credentials, for an endpoint's call, and when a channel
connection is opened, when a secret the credential is filled from is not open on this
node, or when its value cannot be written where the credential goes, such as a request
header.

## const `code::ENDPOINT_ELSEWHERE`

`src/tool.rs`

```rust
pub const ENDPOINT_ELSEWHERE: &str = "endpoint.elsewhere";
```

The endpoint's `nodes` leave out this node.

## const `code::INTERRUPTED`

`src/tool.rs`

```rust
pub const INTERRUPTED: &str = "interrupted";
```

The work was cut off before the operation was settled.

## const `code::NOT_DISPATCHED`

`src/tool.rs`

```rust
pub const NOT_DISPATCHED: &str = "not_dispatched";
```

A proposed invocation never reached its tool.

## const `code::PLAN_INVALID`

`src/tool.rs`

```rust
pub const PLAN_INVALID: &str = "plan.invalid";
```

The composer’s plan violates the execution contract.

## const `code::PLUGIN_CONTRACT`

`src/tool.rs`

```rust
pub const PLUGIN_CONTRACT: &str = "plugin.contract";
```

The component returned data that violates its WIT interface contract.

## const `code::PLUGIN_LOAD`

`src/tool.rs`

```rust
pub const PLUGIN_LOAD: &str = "plugin.load";
```

A registered component could not be loaded by the runtime.

## const `code::PLUGIN_REJECTED`

`src/tool.rs`

```rust
pub const PLUGIN_REJECTED: &str = "plugin.rejected";
```

An explicit deployment or rollback could not be accepted.

## const `code::PLUGIN_ROLLED_BACK`

`src/tool.rs`

```rust
pub const PLUGIN_ROLLED_BACK: &str = "plugin.rolled_back";
```

The Round's bound generation has been marked failed.

## const `code::PLUGIN_TRAP`

`src/tool.rs`

```rust
pub const PLUGIN_TRAP: &str = "plugin.trap";
```

The component trapped or could not be instantiated or invoked.

## const `code::PLUGIN_UNAVAILABLE`

`src/tool.rs`

```rust
pub const PLUGIN_UNAVAILABLE: &str = "plugin.unavailable";
```

No active generation exports the caller's required interface.

## const `code::PROFILE_UNKNOWN`

`src/tool.rs`

```rust
pub const PROFILE_UNKNOWN: &str = "profile.unknown";
```

The Session refers to a profile absent from the current node configuration.

## const `code::PROVIDER_AUTH`

`src/tool.rs`

```rust
pub const PROVIDER_AUTH: &str = "provider.auth";
```

The service rejected the configured credentials.

## const `code::PROVIDER_BAD_REQUEST`

`src/tool.rs`

```rust
pub const PROVIDER_BAD_REQUEST: &str = "provider.bad_request";
```

The adapter or service rejected the request.

## const `code::PROVIDER_BAD_RESPONSE`

`src/tool.rs`

```rust
pub const PROVIDER_BAD_RESPONSE: &str = "provider.bad_response";
```

The service's answer is unusable: it violates the protocol or fails the caller's check.

## const `code::PROVIDER_NETWORK`

`src/tool.rs`

```rust
pub const PROVIDER_NETWORK: &str = "provider.network";
```

The provider request failed in transport.

## const `code::PROVIDER_RATE_LIMITED`

`src/tool.rs`

```rust
pub const PROVIDER_RATE_LIMITED: &str = "provider.rate_limited";
```

The service asked the caller to slow down.

## const `code::PROVIDER_SERVER`

`src/tool.rs`

```rust
pub const PROVIDER_SERVER: &str = "provider.server";
```

The service returned a server error.

## const `code::TIMEOUT`

`src/tool.rs`

```rust
pub const TIMEOUT: &str = "timeout";
```

The operation exceeded its deadline.

## const `code::TOOL_FAILED`

`src/tool.rs`

```rust
pub const TOOL_FAILED: &str = "tool.failed";
```

A dispatched tool returned a known failure.

## const `code::TOOL_INVALID_ARGUMENTS`

`src/tool.rs`

```rust
pub const TOOL_INVALID_ARGUMENTS: &str = "tool.invalid_arguments";
```

The tool cannot accept the supplied argument object.

## const `code::TOOL_REFUSED`

`src/tool.rs`

```rust
pub const TOOL_REFUSED: &str = "tool.refused";
```

Dispatch refused the call before it reached its tool because a condition of the call does
not hold now; the message names it.

## const `code::TOOL_UNAVAILABLE`

`src/tool.rs`

```rust
pub const TOOL_UNAVAILABLE: &str = "tool.unavailable";
```

The proposed tool is absent from this Round’s disclosure or snapshot.
