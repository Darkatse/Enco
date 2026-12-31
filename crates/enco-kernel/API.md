<!-- Generated from rustdoc by `cargo xtask docs`. Do not edit. -->
# crate `enco_kernel`

`src/lib.rs`

Session execution through explicit ports.

- enum `AbsentKind` — What the Space expects of a node that is away.
- struct `AbsentNode` — A node that is away.
- enum `Accepted` — How an Event was accepted on this node, whichever node holds its Session.
- struct `Activation` — One reference on this node and where its code came from.
- struct `ActivationWrite` — What moves this node's references without a registration: recovery, aligning by itself and the owner's rollback.
- struct `Active` — The code that runs under one name in ordinary operation.
- struct `ActiveConfig` — The active configuration generation: registered content plus the declarations derived from it.
- struct `ActiveNode` — This node's own registered intent as its Rounds and the processes it starts read it.
- enum `ActorState` — What a Session's actor on this node is doing now: one of these, the first that holds.
- struct `Affinity` — The `nodes` a configuration entry writes, attributed to the entry's table, such as `endpoint.local` or `channel.telegram`.
- enum `Answer` — Finite probabilities in [0, 1], or a refusal for this question. Choice and score distributions follow label order and sum to one, allowing rounding.
- struct `Answered` — How a completion call ended, with the recorded call that decoded the service's response.
- struct `Arrival` — How a tree came to this node, for a Session whose Log was last written before it did.
- enum `ArtifactSource` — Newly built bytes or a content address already known to the store.
- enum `BeforeTakeover` — How a tree stands for being taken over by this node.
- struct `Behind` — Why this node stays where it is while a later registration is accepted.
- struct `BoundComposer` — A composer generation paired with options accepted by that generation's schema.
- struct `Budget` — Context limits supplied by configuration.
- struct `CallContext` — Invocation identity, what the call works with on the node it runs on, cooperative cancellation and the inline result budget.
- enum `Cancellation` — What came of cancelling the Run of a Session.
- enum `Cause` — A failure attributed to the part of the intent it concerns.
- struct `ChangedBy` — Which accepted Space registration last changed one unit in the home, and who offered it.
- enum `ChannelAction` — The meaning of an incoming message, independent of protocol command syntax.
- struct `ChannelActivity` — A Run's current progress, containing only public tool names and outcomes.
- struct `ChannelActivityEpilogue` — How a Run turned out, left in place of its view where the view was only for display.
- enum `ChannelActivityUpdate` — How a Run's view in a conversation should be updated.
- struct `ChannelAttachment` — An attachment still held by the protocol.
- struct `ChannelBackoff` — Doubling waits between attempts of one channel operation, from one second up to `CHANNEL_MAX_BACKOFF`.
- enum `ChannelCallError` — A mapper or protocol failure, distinct from failing to record its evidence.
- struct `ChannelCommand` — A command offered by the host in protocol menus.
- enum `ChannelCommandKind` — The commands understood by the connection owner.
- struct `ChannelContent` — Text and attachments before or after fetching.
- enum `ChannelConversationName` — A conversation's name carried by the protocol, or the locator to fetch it.
- struct `ChannelFault` — A protocol failure and the facts that determine retry and settlement.
- struct `ChannelIdentity` — Stable account identity declared by a mapper.
- struct `ChannelInput` — An incoming message, before host authorization or attachment fetching.
- struct `ChannelMessage` — One protocol message, its acceptance key and recorded origin.
- struct `ChannelPacingGap` — The time the host leaves before each protocol message sent through one connection.
- struct `ChannelQuote` — Messages carried by an input, or the protocol locator by which to read them.
- enum `ChannelQuoted` — The protocol's available representation of quoted content.
- struct `ChannelQuotedMessage` — One quoted message before the host reads attachments and records owner identity.
- enum `ChannelReading` — One arrival's messages and protocol checkpoint, delivered in receive order.
- struct `ChannelSent` — The confirmed result of sending one part.
- struct `ChannelSettings` — The service and secret names chosen for one connection; values remain in transport.
- struct `ChannelToolActivity` — One tool call visible in a Run's progress view.
- enum `ChannelToolState` — A tool's current state in a progress view.
- struct `Child` — A child of this Session, by the facts that change only at moments its parent sees.
- enum `CodeSource` — Where the code a plugin runs came from; new settings leave it as it was.
- struct `CodeState` — How the code a registration gave a plugin, by choosing it or by giving it new settings, stands now on one node.
- enum `CommandEffect` — What is known to have happened to a command whose decision this node does not have.
- struct `Commit` — An atomic append of Log facts, Inbox consumption and cross-Session inputs.
- enum `CommitOutcome` — Result of checking and committing a Session owner's transaction.
- enum `CommitRejection` — A normal tool precondition failure, distinct from a storage failure.
- struct `CompactionTarget` — The summarizing model the kernel selected.
- enum `CompleteError` — Why a completion did not happen.
- struct `Completion` — Provider output with host-assigned call identities.
- struct `CompletionEndpoint` — A profile's endpoint with the context limits required by completion.
- struct `ComposeInput` — Fixed Round inputs, with the selected budgets and recorded recovery facts for this composition.
- struct `ComposerSettings` — A profile's selected composer and its invocation options.
- enum `Composition` — A ready reply request or a request to summarize earlier complete Rounds first.
- struct `CompositionPlan` — Composer output before the kernel freezes the Round's tool definitions with it.
- enum `ConfigEntry` — A configuration entry that names a plugin, without copying its invocation parameters.
- struct `ConfigStatus` — Configuration is one intent document; a rollback changes only its active reference.
- enum `ConfigTable` — The structural unit owned by one configuration declaration.
- struct `ConnectionWrite` — What the connection of a channel account commits, with the input it brings, if any.
- struct `ConsumedMessage` — Where a channel message became a Session's input.
- struct `Contact` — How this node stands with its Space's control plane, and which others are away.
- enum `ContactHere` — Whether this node is in contact with the control plane.
- enum `ContentKind` — Which of the store's two kinds of content-addressed files an address is of.
- struct `ContextError` — A context source failed to supply its authoritative content.
- struct `ContextQuery` — Shared input to a Round's context sources.
- struct `ContextUsage` — How much context a Session's current conversation uses, as recorded.
- enum `ControlError` — Why this node has no decision of the control plane on a command, while its own store is whole.
- struct `ControlPlane` — The Space's control plane as this node has applied it.
- struct `ConversationRoot` — A channel conversation that needs a root of its own.
- struct `Credential` — A declared credential; transport validates placement and alone reads its value.
- struct `DeclinedAlignment` — Plugins that keep running another host's factory code because admission declined to align them, and why.
- struct `DelegableProfile` — A profile a newly delegated child can use on this node.
- enum `Difference` — One way in which what runs for a plugin differs from what is registered for it.
- struct `Elsewhere` — Where a Session is that another node holds, and how far this node's copy of it goes.
- struct `Endpoint` — A resolved model service, independent of its caller and code generation.
- struct `EndpointSpec` — A named model service; each user checks the facts it needs.
- struct `Endpoints` — An ordered, nonempty set of completion candidates accepted by configuration parsing.
- struct `Environment` — Registered variables, each with what it is set to and the scope whose `env` table set it.
- struct `Export` — An invocation's immutable association between code and registry identity.
- struct `Exports` — Derived routing view. Holding it does not prevent the registry from publishing a new view.
- struct `FactoryPlugin` — A plugin supplied with the host binary.
- struct `FactoryStatus` — The code this host ships for a name it reserves.
- enum `FetchError` — Why reading content by address, asking other members when this node lacks it, failed.
- enum `FetchWait` — Whether a content fetch waits for members this node does not reach.
- struct `Fetched` — What a channel mapper's fetch found at a locator.
- enum `FileChangeKind` — What a registration did to a unit that is one file: the case `FileChange` records, and what the content it gave is.
- struct `FirstStart` — The first start of the node that founds a Space, before the Space's first registration.
- struct `FollowWrite` — What one follow writes on this node: its references move to what the registrations through `through` leave registered, and the node records what they replaced.
- struct `ForkPart` — One Session's part of a fork, as the node that did it still has it.
- enum `Given` — What a process started on this node is given for one registered variable.
- struct `Halted` — A halted subtree, as far as its Sessions could take the halt.
- enum `Handled` — What a connection is done with once and for all, which its later commits do not change.
- struct `HeaderPlacement` — A request header carrying a credential.
- struct `HeldUp` — Inputs that wait on the node that accepted them, for the holder of their tree has not taken them.
- enum `HeldUpCause` — Why a node has not taken the inputs for a tree it holds.
- struct `Holder` — The other node that holds a tree.
- struct `HolderAbsence` — How the node that holds a tree is absent, and what keeps this one from going on with the tree.
- enum `HolderChangeOutcome` — What became of a tree that this node asked the control plane to give to another.
- struct `HolderOutOfReach` — A node whose trees cannot come by themselves, with those that this node can take over from it.
- struct `Inspection` — An Attempt reconstructed exclusively from its recorded plan and Log prefix.
- enum `IntentPart` — The part of the owner's intent that a cause points to.
- enum `IntroductionError` — Why a node did not introduce itself.
- enum `InvalidSecretValue` — Why text cannot be a secret's value.
- struct `Kernel` — Single-node execution owner. Sessions serialize their own Log writes.
- struct `KernelDeps` — Ports assembled once by the application; no service locator is involved.
- enum `KernelError` — Public command failure; Round failures are recorded in the Log instead.
- struct `KernelSettings` — Parsed kernel tables, sampled by each consumer at its own boundary.
- struct `KnownSession` — A Session a node knows: one it holds, or its copy of one that another node holds.
- struct `Label` — An option or score level. Names are unique within a question.
- struct `LastRequest` — The latest completed reply request in a conversation, as the service reported it.
- struct `ListedSecret` — One record that holds a value, as a node's owner sees it: never the value.
- enum `LoadError` — Why a component cannot be loaded, attributed to its code or to the settings it was given.
- struct `Loaded` — Exports returned by loading a component. Each invocation owns its own runtime state.
- struct `LoadedComposer` — A composer's option declaration and invocation, loaded from the same content.
- struct `LoadedTools` — Tool declarations are evaluated once with the code's accepted configuration.
- struct `LocalCode` — The code a selection runs on this node.
- enum `Location` — Where transport alone writes a credential value.
- struct `LogReader` — A reader of one Session's Log, which gives each entry once, in order, as it is committed.
- struct `LostContact` — Since when a node is out of contact, and what becomes of what it holds.
- struct `MisnamedNode` — A name in the `nodes` of an entry that is no full node's.
- struct `MisnamedNodes` — An entry of the configuration whose `nodes` name what is no full node of the Space: the entry is in effect on none of them.
- enum `Missing` — Why a node cannot count on another one to decide a command.
- struct `MissingNode` — A node that it takes to decide a command, and that this node cannot count on now.
- enum `Need` — A use's interface and behavior requirements, shared by wiring checks and real probes.
- struct `NewRoot` — A root Session to list in the root directory, the authority over root names.
- enum `NoReplyModel` — Why a Session has no reply model on this node; its next Round fails for the same reason.
- struct `NodeRegistered` — A committed registration of this node's own intent.
- struct `NodeRegistrationRequest` — One intentional change to this node's own intent; its parts are accepted or rejected together.
- struct `NodeSettings` — The tables of a node's own configuration, `node/config.toml`: those that concern the node alone.
- struct `NodeState` — This node's references and observations; another node keeps its own.
- enum `NotFullNode` — Why a name is no full node's, so that no work can go to a node by it.
- struct `NotSent` — A request that was not sent, for this node may not speak for the account any more.
- enum `NotTaken` — Why a member took nothing of a command it was handed to record.
- struct `OfferedMemories` — The memories offered for one Round, and what could not be offered.
- struct `OpenSecret` — One secret as a node opened it.
- struct `OpenSecrets` — What a secrets store publishes: the secrets a node can open, and every record that holds a value, as it stood on the node then.
- struct `OtherNode` — Another full node of the Space, which a Session here can go to or have its calls run on.
- struct `Overflowed` — A plan its target turned away as too large, and what the service said about it.
- struct `OwnerContext` — What only a Session with the owner's context is told.
- struct `PassedOver` — A candidate passed over for a later one: it cannot be used now, or failed in this Run.
- enum `Place` — Where a Session is, with the `T` that only the node that holds it can tell; it serializes as what it contains.
- struct `Placement` — One credential recipient and the location populated for that recipient.
- struct `PlanWrite` — An immutable request plan whose complete content address is computed once before committing.
- enum `PluginChangeKind` — What a registration did to one plugin: the case `PluginChange` records, and how the code it gave the plugin stands on this node.
- enum `PluginRequest` — What a registration is asked to do to one plugin.
- struct `PluginStatus` — What runs for one plugin, and how that differs from its registered intent.
- struct `Probe` — A successful real call made while applying configuration.
- struct `Profile` — Session policy sampled once at the start of a Round.
- struct `ProfileEndpoint` — A reply endpoint's declared model capabilities and budget.
- enum `Proposed` — What a candidate generation changes, which decides the part its failure concerns.
- struct `ProviderRequest` — A canonical model request. Session requests resolve a frozen, recorded plan; registry probes contain only fixed validation content.
- struct `Question` — Instructions and the allowed answer shape for one independent judgment.
- enum `QuestionKind` — A predicate, unordered alternatives, or score levels ordered from low to high.
- struct `Recording` — Where a Provider records the responses it decodes, under the code that decodes them.
- struct `ReferenceWrite` — The references this node moves, written alike by a follow, a recovery, aligning and the owner's rollback.
- enum `Refusal` — Why a node did not run a call that another sent it.
- struct `Registered` — The result of one accepted registration, with the evidence gathered before acceptance.
- struct `RegisteredIntent` — Only the facts needed to compare and prepare new intent.
- struct `RegisteredNodeIntent` — What this node's own registrations leave registered at one point of their history.
- struct `RegisteredPlugin` — A name the registered intent holds or this host reserves: what it is registered to run, and what that is on this node.
- struct `RegisteredUnit` — One unit of the intent as registered: its content, and the registration that left it so.
- struct `RegistrationBase` — An accepted history position always has a complete configuration.
- enum `RegistrationDecision` — How the control plane decided a registration offered to it.
- struct `RegistrationDetails` — A bounded description of one accepted registration, without unrelated history.
- struct `RegistrationRequest` — One intentional change. All supplied parts are accepted or rejected together.
- struct `Registry` — Routing is published only after the durable mutation commits, and again whenever this node's open secrets change.
- struct `RegistryDeps` — Durable registry dependencies assembled by the application.
- enum `RegistryError` — An explicit registry operation could not complete.
- enum `RegistryFault` — A fault of the registry or of the host that asked it, which no change of the intent repairs.
- struct `RegistryState` — Durable facts; compiled code and admission are projections of them.
- struct `RegistryStatus` — Plugin and configuration facts sampled under the registry's lock, so they agree.
- struct `RemoteCall` — A call that one node sends another to run, with everything the other needs for it.
- enum `RemoteCallError` — Why no outcome of a call came from the node that was to run it.
- struct `RemovedNode` — A node that was removed from the Space, which roots and registrations may still name.
- struct `Replaced` — The references one follow replaced on this node, so the owner can restore them here.
- struct `ReplyModel` — The first reply model of a profile that is in effect on this node, where a Session's next request goes unless that model fails.
- struct `ReplyTarget` — The reply model the kernel selected, and the candidates passed over for it.
- struct `RoamRequested` — A request that a root go to another node, as it was accepted.
- struct `Rollback` — A completed owner rollback, which may stop plugins when no recoverable code remains.
- enum `RootOnly` — What the owner asks of a root alone, for its whole tree.
- struct `RunOverview` — How a Session this node holds runs.
- enum `RunState` — Where a Session stands between and within Runs.
- enum `Running` — The running layer of one plugin.
- enum `SafeMode` — The reason for the Round's fixed recovery mode.
- enum `ScheduleError` — Schedule validation or persistence failure.
- struct `Scheduled` — An active schedule with its derived next occurrence, for tools and administration.
- enum `SecretState` — How a record that holds a value stands on this node.
- struct `SecretValue` — A secret's value: text every reader can be given, never serialized, and printed as a placeholder.
- struct `SecretVersion` — Which of a name's values a node resolves the name to; it differs whenever the value may.
- struct `Selection` — What a plugin is registered to run, with the registrations that left it so.
- struct `SessionArchived` — The answer to whoever acts on an archived Session: it takes no input and no command, and only its history is left.
- enum `SessionChange` — Which Session changed, as far as the listener can tell.
- struct `SessionChanges` — The Sessions the store changes in one way, each told once the transaction that changed it has committed.
- struct `SessionDelivery` — One input handed from a Session owner to another Session's Inbox.
- enum `SessionDeliveryKind` — Meaning of a cross-Session write within its owning Session's commit.
- enum `SessionLookupError` — Why a name or an ID given by the owner leads to no Session to act on: there is none, or what was asked cannot be done to the one there is.
- struct `SessionOverview` — One Session as its owner reads it, from its actor, its Log and the running configuration.
- enum `SessionSelector` — How the owner names a Session: by its ID, or by the name it has while it is unarchived.
- struct `SessionStatus` — A Session this node knows, with where it runs and what this node sees of it there, which serialize beside the record's own fields.
- struct `SettingsError` — A configuration error attributed to the table that owns it.
- enum `Startup` — How a registry starts, as `Registry::open` finds what the store holds.
- struct `Status` — What the kernel executes on this node now.
- enum `StoreError` — A failed local storage operation or commit precondition of this node's store.
- enum `SubmitError` — Why an operation that submits a command to the control plane failed.
- struct `TableDeclaration` — What one owner's tables say beyond their own settings: the invocations they configure, and the nodes their entries name.
- struct `TableOwner` — A host-owned group of tables and its pure declaration function.
- enum `Takeover` — What came of the owner's request that this node take a tree over.
- struct `TakeoverCandidate` — A root whose tree this node can take over from the node that holds it.
- struct `Transcript` — Model-facing projection of immutable Log facts.
- enum `TranscriptFact` — What a transcript item records.
- struct `TranscriptItem` — One canonical message and its immutable source.
- struct `TreeCopy` — This node's copy of a tree that another node holds: its root with every Session under it.
- enum `Unavailable` — Why the Space's control plane takes no command from this node.
- enum `UnitChange` — What a registration did to one unit of the intent.
- struct `Unobtained` — Content this node lacks and obtained from no other member: none that answered holds it.
- struct `UnservedUse` — One current configured use that cannot be served by the selected exports.
- struct `Use` — One configured caller and the invocation it requires.
- enum `UseTarget` — The configured invocation, preserving the facts its actual interface consumes.
- enum `Verdict` — One completed invocation's verdict, before caller-specific result handling.
- struct `View` — The one published snapshot of routing, registered configuration and standing instructions.
- trait `Channel` — Opens accounts through one loaded, pure protocol mapper.
- trait `ChannelAdapter` — The connection of one account in one hold, using the same mapper code until it is stopped.
- trait `ChannelHold` — This node's hold of a channel account, by which it speaks to the service for the account.
- trait `Clock` — Time boundary used for reminders and observation, never Log ordering.
- trait `Composer` — Pure policy boundary: identical inputs must produce identical plans.
- trait `ContextSource` — Supplies the memories offered for a Round; never called in safe mode or without the owner's context.
- trait `Decision` — Typed judgments consumed by host policies, independently of Session completion.
- trait `Embedding` — Embedding boundary consumed by host memory, independently of completion.
- trait `IdentifiedChannel` — An account the service answered for, over which nothing is sent yet.
- trait `Lifecycle` — Component lifecycle shared by all exported interfaces.
- trait `Provider` — Completion boundary. Implementations own timeouts and per-invocation state.
- trait `RemoteNodes` — The Space's other nodes, as the Sessions here work on them from afar.
- trait `Runtime` — Compile and describe component bytes without knowing registry identities or routing.
- trait `Secrets` — A node's secrets store, as the readers of secrets see it.
- trait `Store` — Persistence boundary; only the owning actor may commit its state.
- trait `Tool` — A capability the host implements; plugins' tools reach dispatch through their exports.
- trait `Tools` — A plugin's tools interface, independent of the registry-assigned code identity.
- fn `builtin_tool_specs` — The declarations of the kernel's own tools, for whoever declares every tool of a host.
- fn `described` — Names a plugin's code for the model and the owner, saying which host shipped factory code.
- fn `fork_notice` — What the root is told of a fork: of `parts`, its own first, and of the `unread` inputs; none when there is nothing to tell.
- fn `name_list` — `names` as one phrase: "`a`", "`a` and `b`", or "`a`, `b` and `c`".
- fn `one_line` — The words of `texts`, joined by single spaces, on one line of at most `max` characters, which ends in `…` when it is cut.
- fn `parse_table` — Parse one owner's table without interpreting other tables.
- fn `plugin_settings` — Parse plugin settings using the same ownership boundary as registration.
- fn `required_arguments` — What a call of `tool` was given for each argument the tool requires, in the order in which `plan` lists them; what else it was given is left out.
- fn `why_missing` — Why this node cannot count on `missing`, as clauses that go on after a colon.
- type `CancelAnswer` — What a node answers that is asked to cancel the Run of a Session it holds: whether there was one, or the failure that stopped the Session.
- type `ComposerOptions` — A profile's composer options: a JSON object whose shape the composer's schema declares.
- const `CHANNEL_MAX_BACKOFF` — The longest wait between attempts of a channel operation, and how long a socket must stay open before its reconnect skips the wait.
- const `CHANNEL_UNANSWERED_MAX` — How long reading from a channel's service may go on failing, attempt after attempt, before this node counts as one that cannot serve the account.
- const `ENDPOINT_TABLE` — Named endpoint entries: `[endpoint.<name>]`.
- const `ENV_TABLE` — One entry per variable: `[env]`. `NAME = "text"` sets the text, and `NAME = { secret = "<name>" }` the value of a secret.
- const `IMAGE_MAX_BYTES` — Maximum original bytes accepted for one image.
- const `PLUGIN_SETTINGS_TABLE` — The registry owns the named settings sections of plugins.
- const `PROFILE_TABLE` — Named profile entries: `[profile.<name>]`.
- const `RECENT_REGISTRATIONS` — The bounded registration history shown with current state.
- const `TRIAL_CALLS` — Successful trial calls required before a generation becomes a rollback target.

## enum `AbsentKind`

`src/ports/store/contact.rs`

```rust
pub enum AbsentKind {
    OftenOffline,
    AlwaysOn,
    Witness,
    Removed,
}
```

What the Space expects of a node that is away.

- `OftenOffline` — It is a full node that is away often, such as a laptop: nothing is wrong.
- `AlwaysOn` — It is a full node that is meant to be there all the time.
- `Witness` — It only votes, and is meant to be there all the time.
- `Removed` — It was removed from the Space, and never comes back.

### `AbsentKind::is_missed`

```rust
pub fn is_missed(self) -> bool
```

Whether the Space misses the node: it is meant to be there all the time, so the owner may
want to know that it is away.

Implements:

```rust
impl Clone for AbsentKind
impl Copy for AbsentKind
impl Debug for AbsentKind
impl Eq for AbsentKind
impl PartialEq for AbsentKind
impl Serialize for AbsentKind
```

## struct `AbsentNode`

`src/ports/store/contact.rs`

```rust
pub struct AbsentNode {
    pub node: NodeRef,
    pub absence: AbsenceId,
    pub since: DateTime<Utc>,
    pub until: DateTime<Utc>,
    pub gone: bool,
    pub kind: AbsentKind,
}
```

A node that is away.

- `node` — The node, under the name it has or had.
- `absence` — Which of its absences this one is.
- `since` — Since when nothing was heard from it.
- `until` — Until when what it holds stays with it, unless it is back by then, by this node's clock.
- `gone` — Whether that time has come: it goes on with nothing it held, and its trees may be taken
  over.
- `kind` — What the Space expects of it.

Implements:

```rust
impl Clone for AbsentNode
impl Debug for AbsentNode
impl Eq for AbsentNode
impl PartialEq for AbsentNode
impl Serialize for AbsentNode
```

## enum `Accepted`

`src/ports/store/inbox.rs`

```rust
pub enum Accepted {
    New,
    Duplicate,
    Archived,
    Inactive,
    NothingToGoBackTo,
    NotArchived,
}
```

How an Event was accepted on this node, whichever node holds its Session.

- `New` — Accepted for the first time.
- `Duplicate` — The target Session was given the Event before, by its ID.
- `Archived` — The target Session is archived and accepts no input.
- `Inactive` — It names something that the target Session is through with, by the Session's effective view.

  That is a schedule, in a reminder or an owner's cancel, that is cancelled, that was to remind
  once and has, or that the Session never created. Or it is a command in the background, whose
  end this is, when the Session was halted since the call that started it.

  The commands and reminders still in the Inbox count.
- `NothingToGoBackTo` — It goes back to where the target Session's Log on this node has no message and nothing of a
  Round.

  The position was never one, or a takeover left out what stood there.
- `NotArchived` — It is the halt an archive brings, and the target Session is not archived: what archived it
  was left out when another node took the tree over.

### `Accepted::refused`

```rust
pub fn refused(self) -> bool
```

Whether the Session takes the Event neither now nor later.

Only an archived Session refuses an Event that names no schedule, no command of its and no
entry to go back to, and is no archive's halt.

Implements:

```rust
impl Clone for Accepted
impl Copy for Accepted
impl Debug for Accepted
impl Eq for Accepted
impl PartialEq for Accepted
```

## struct `Activation`

`src/registry/intent.rs`

```rust
pub struct Activation {
    pub reference: PluginActivation,
    pub artifact: ContentHash,
    pub settings: PluginSettings,
    pub health: Option<Health>,
    pub source: CodeSource,
}
```

One reference on this node and where its code came from.

- `reference` — The selected code, a generation or factory code with empty settings, and the
  registration that selected it; factory code no registration chose has none.
- `artifact` — The component bytes it runs: those of its source directory, or the factory code.
- `settings` — The settings it runs with; factory code run as itself runs with empty settings.
- `health` — Its health on this node, absent for factory code, which is never on trial.
- `source` — Where the code came from.

Implements:

```rust
impl Clone for Activation
impl Serialize for Activation
```

## struct `ActivationWrite`

`src/ports/store/registry.rs`

```rust
pub struct ActivationWrite {
    pub references: ReferenceWrite,
    pub failed: Vec<(GenerationCode, Failure)>,
    pub event: Option<Event>,
}
```

What moves this node's references without a registration: recovery, aligning by itself and
the owner's rollback.

- `references` — The references it moves.

  Its trials are also those aligning found unable to run for a plugin about to recover,
  which are in `failed` too.
- `failed` — Attributable failures observed while recovering or aligning.
- `event` — Optional Session input committed with automatic recovery.

Implements:

```rust
impl Clone for ActivationWrite
impl Default for ActivationWrite
```

## struct `Active`

`src/registry/exports.rs`

```rust
pub struct Active<'a> {
    pub name: &'a PluginName,
    pub code: &'a CodeRef,
    pub source: CodeSource,
    pub loaded: Result<&'a crate::Loaded, &'a [Cause]>,
}
```

The code that runs under one name in ordinary operation.

- `name` — Routing name.
- `code` — The running code.
- `source` — How its code entered the registry.
- `loaded` — What it declared when it loaded, or why this host cannot serve it.

## struct `ActiveConfig`

`src/registry.rs`

```rust
pub struct ActiveConfig {
    pub registration: RegistrationId,
    pub document: serde_json::Value,
    pub kernel: crate::KernelSettings,
    /* private fields */
}
```

The active configuration generation: registered content plus the declarations derived from it.

The declarations are those the current host derives. They are private to the registry, so only
the registry builds one, from a single evaluation, and the parts cannot drift apart.

- `registration` — Registration that brought the active configuration, which is its identity.
- `document` — Registered document; never read from the intent file during use.
- `kernel` — Parsed kernel-owned tables.

Implements:

```rust
impl Clone for ActiveConfig
```

## struct `ActiveNode`

`src/registry/node.rs`

```rust
pub struct ActiveNode {
    pub configuration: Option<NodeRegistrationId>,
    pub settings: crate::NodeSettings,
    pub readme: Option<RegisteredText>,
}
```

This node's own registered intent as its Rounds and the processes it starts read it.

- `configuration` — The registration that left the node's configuration as it is; none while the node
  registers no configuration.
- `settings` — The tables of that configuration; empty while the node registers none.
- `readme` — The node's README, when the node registers one.

Implements:

```rust
impl Clone for ActiveNode
impl Default for ActiveNode
```

## enum `ActorState`

`src/kernel.rs`

```rust
pub enum ActorState {
    Stopped {
        reason: String,
    },
    Running,
    Leaving {
        to: NodeName,
    },
    Waiting {
        position: usize,
    },
    Idle,
}
```

What a Session's actor on this node is doing now: one of these, the first that holds.

- `Stopped` — Nothing: a failure stopped it, and it takes nothing until the host restarts.
  - `reason` — The failure.
- `Running` — It executes a Run.
- `Leaving` — Its root is leaving for another node, and it goes there too.
  - `to` — The node, by its name in the Space.
- `Waiting` — It waits for a slot to start a child's Run.
  - `position` — Its place among those that wait, starting at one.
- `Idle` — It waits for something to do.

Implements:

```rust
impl Clone for ActorState
impl Debug for ActorState
impl Eq for ActorState
impl PartialEq for ActorState
impl Serialize for ActorState
```

## struct `Affinity`

`src/registry.rs`

```rust
pub struct Affinity {
    pub table: String,
    pub nodes: Nodes,
}
```

The `nodes` a configuration entry writes, attributed to the entry's table, such as
`endpoint.local` or `channel.telegram`.

- `table` — The entry's table, named by the table's owner.
- `nodes` — The nodes the entry names.

Implements:

```rust
impl Clone for Affinity
```

## enum `Answer`

`src/ports/decision.rs`

```rust
pub enum Answer {
    Predicate(f64),
    Choice(Vec<f64>),
    Score(Vec<f64>),
    Refused,
}
```

Finite probabilities in [0, 1], or a refusal for this question.
Choice and score distributions follow label order and sum to one, allowing rounding.

- `Predicate` — Probability that the predicate is true.
- `Choice` — Probability of each alternative, in label order.
- `Score` — Probability of each level, in label order.
- `Refused` — The service declined to answer this question.

Implements:

```rust
impl Debug for Answer
```

## struct `Answered`

`src/ports/provider.rs`

```rust
pub struct Answered {
    pub result: Result<Completion, CompleteError>,
    pub origin: Option<MappingOrigin>,
}
```

How a completion call ended, with the recorded call that decoded the service's response.

- `result` — The completion, or why there is none.
- `origin` — The decoding call's record; absent when no response arrived, the request could not be
  built, or the call had no `record`.

Implements:

```rust
impl Debug for Answered
```

## struct `Arrival`

`src/ports/store/holder.rs`

```rust
pub struct Arrival {
    pub from: NodeRef,
    pub cause: ArrivalCause,
}
```

How a tree came to this node, for a Session whose Log was last written before it did.

- `from` — The node on which the Session's Log was last written, or the Session was created.
- `cause` — Why the tree is here now.

Implements:

```rust
impl Clone for Arrival
impl Debug for Arrival
impl Eq for Arrival
impl PartialEq for Arrival
```

## enum `ArtifactSource`

`src/registry/request.rs`

```rust
pub enum ArtifactSource {
    Bytes(Vec<u8>),
    Stored(ContentHash),
}
```

Newly built bytes or a content address already known to the store.

- `Bytes` — Fresh component bytes, written to the store when the registration is offered.
- `Stored` — The address of a component the store retains.

### `ArtifactSource::hash`

```rust
pub fn hash(&self) -> ContentHash
```

Address the offered code without loading it or changing retention.

Implements:

```rust
impl Clone for ArtifactSource
```

## enum `BeforeTakeover`

`src/ports/store/holder.rs`

```rust
pub enum BeforeTakeover {
    Here,
    Connected(NodeName),
    Ready {
        held: Epoch,
        node: NodeId,
        holder: super::Holder,
        until: Option<DateTime<Utc>>,
    },
}
```

How a tree stands for being taken over by this node.

- `Here` — This node holds it already.
- `Connected` — The node that holds it is connected with this one and in contact with the control plane, so
  the tree can come by itself.
- `Ready` — It can be taken over, to go on from where this node's copy ends.
  - `held` — The hold that a takeover would end: the one the tree was in as this was asked, before
    the copy took what others have.
  - `node` — The node that holds it now, which is not connected or out of contact with the control
    plane, or was removed from the Space.
  - `holder` — That node as the owner knows it.
  - `until` — The time of the last commit the copy has; none when it has none of the tree.

Implements:

```rust
impl Clone for BeforeTakeover
impl Debug for BeforeTakeover
impl Eq for BeforeTakeover
impl PartialEq for BeforeTakeover
```

## struct `Behind`

`src/registry/catch_up.rs`

```rust
pub struct Behind {
    pub latest: RegistrationId,
    pub reason: RegistryError,
}
```

Why this node stays where it is while a later registration is accepted.

- `latest` — The latest registration accepted when the node last tried to follow through it.
- `reason` — Why the node did not move to the target through `latest`: its code was not obtained, it
  was not admitted here, or it could not be written.

Implements:

```rust
impl Clone for Behind
impl Debug for Behind
```

## struct `BoundComposer`

`src/registry/exports.rs`

```rust
pub struct BoundComposer {
    pub export: Export<dyn Composer>,
    pub options: crate::ComposerOptions,
}
```

A composer generation paired with options accepted by that generation's schema.

- `export` — Exact code selected for this composition.
- `options` — Normalized invocation options.

## struct `Budget`

`src/ports/composer.rs`

```rust
pub struct Budget {
    pub context_tokens: std::num::NonZeroU32,
    pub max_output_tokens: std::num::NonZeroU32,
}
```

Context limits supplied by configuration.

- `context_tokens` — Total model window including reserved output.
- `max_output_tokens` — Requested maximum generated tokens.

Implements:

```rust
impl Clone for Budget
impl Copy for Budget
impl Debug for Budget
```

## struct `CallContext`

`src/ports/tool.rs`

```rust
pub struct CallContext {
    pub session: SessionRef,
    pub node: Option<NodeName>,
    pub working_dir: WorkingDir,
    pub environment: std::sync::Arc<crate::Environment>,
    pub call: CallId,
    pub cancel: tokio_util::sync::CancellationToken,
    pub result_budget: usize,
}
```

Invocation identity, what the call works with on the node it runs on, cooperative cancellation
and the inline result budget.

- `session` — Session which proposed the call, with the name it has as the call starts.
- `node` — This node, when it is another than the one the Session is on: a call that the result suggests
  names it, or it would run where the Session is.
- `working_dir` — Where a relative path starts: the working directory pinned for the Round, or this node's
  default one for a call that another node sent.
- `environment` — The variables for a process the call starts, as registered when the Round started, or when
  a call that another node sent arrived.
- `call` — Host-assigned identity used for durable settlement.
- `cancel` — Cancelled once no one waits for the result.
- `result_budget` — Maximum inline result size in bytes, including any continuation instructions.

## enum `Cancellation`

`src/kernel/lifecycle.rs`

```rust
pub enum Cancellation {
    Requested,
    NoRun,
    Unanswered {
        holder: Holder,
    },
}
```

What came of cancelling the Run of a Session.

- `Requested` — The Run going now is told to end.
- `NoRun` — No Run is going.
- `Unanswered` — The other node that holds the Session gave no answer, so its Run may go on.
  - `holder` — That node.

Implements:

```rust
impl Clone for Cancellation
impl Debug for Cancellation
impl Eq for Cancellation
impl PartialEq for Cancellation
```

## enum `Cause`

`src/registry/cause.rs`

```rust
pub enum Cause {
    Load {
        plugin: PluginName,
        candidate: Proposed,
        error: crate::LoadError,
    },
    Probe {
        plugin: PluginName,
        candidate: Proposed,
        failure: Failure,
    },
    NotLoaded {
        plugin: PluginName,
    },
    Secret {
        plugin: PluginName,
        secret: SecretName,
    },
    ToolReserved {
        plugin: PluginName,
        tool: String,
    },
    ToolConflict {
        tool: String,
        plugins: Vec<PluginName>,
    },
    PluginNotRunning {
        user: String,
        target: ConfigEntry,
        plugin: PluginName,
    },
    PluginUnavailable {
        user: String,
        target: ConfigEntry,
        plugin: PluginName,
    },
    UseSecret {
        user: String,
        target: ConfigEntry,
        secret: SecretName,
    },
    Use {
        user: String,
        target: ConfigEntry,
        failure: Failure,
    },
    Table {
        scope: Scope,
        error: crate::SettingsError,
    },
    ProfileInUse {
        profile: ProfileName,
        sessions: Vec<SessionName>,
    },
    UnknownPlugin {
        entry: ConfigEntry,
        plugin: PluginName,
    },
    InstructionsWithoutProfile {
        profile: ProfileName,
    },
    SettingsWithoutPlugin {
        plugin: PluginName,
    },
    NameReserved {
        name: PluginName,
    },
    NameTaken {
        name: PluginName,
    },
}
```

A failure attributed to the part of the intent it concerns.

Its message is the one text of the failure, wherever it is read: a clause that stands beside
those of other causes. A plugin goes by its registered name, under which its directory and its
settings are.

- `Load` — The candidate could not be loaded with its settings.
  - `plugin` — Plugin whose candidate failed.
  - `candidate` — What the candidate changes.
  - `error` — Failure reported while loading.
- `Probe` — The loaded candidate failed its local self-check.
  - `plugin` — Plugin whose candidate failed.
  - `candidate` — What the candidate changes.
  - `failure` — Failure returned by the probe.
- `NotLoaded` — The selected code is not loaded on this host.
  - `plugin` — Plugin without loaded code.
- `Secret` — A secret the code reads is not open on this node, so the code cannot run here.
  - `plugin` — Plugin whose fixed credentials read the secret.
  - `secret` — The secret that is not open.
- `ToolReserved` — A plugin exports a tool that the host itself provides.
  - `plugin` — Plugin exporting the tool.
  - `tool` — The host's tool.
- `ToolConflict` — Several plugins export the same tool, and none of them comes before the others.
  - `tool` — The tool they export.
  - `plugins` — Every plugin that exports it, in name order.
- `PluginNotRunning` — A configured invocation names a plugin that does not run on this node.
  - `user` — Configured consumer.
  - `target` — Configuration entry named by that consumer.
  - `plugin` — Plugin named by the invocation.
- `PluginUnavailable` — A configured invocation names a plugin that runs but cannot serve calls.
  - `user` — Configured consumer.
  - `target` — Configuration entry named by that consumer.
  - `plugin` — Plugin named by the invocation.
- `UseSecret` — A new configured invocation cannot be probed: a secret its call reads, the plugin's own
  or the endpoint's, is not open on this node, so no call was made.
  - `user` — Configured consumer.
  - `target` — Configuration entry named by that consumer.
  - `secret` — The first secret the call reads that is not open.
- `Use` — A configured invocation cannot be served.
  - `user` — Configured consumer.
  - `target` — Configuration entry named by that consumer.
  - `failure` — Interface check or real call failure.
- `Table` — A configuration table cannot be interpreted.
  - `scope` — Whose configuration it is in.
  - `error` — The table, and what cannot be interpreted of it.
- `ProfileInUse` — Removing a profile would strand the Sessions that use it, now or from a coming Round.
  - `profile` — Profile missing from the configuration.
  - `sessions` — Names of the Sessions that use it, or whose commands not yet consumed select it.
- `UnknownPlugin` — A configuration entry names a plugin that the intent does not have.
  - `entry` — The entry, whether or not anything uses it.
  - `plugin` — The plugin it names.
- `InstructionsWithoutProfile` — Instructions are registered for a profile that the configuration does not have.
  - `profile` — The profile the instructions file names.
- `SettingsWithoutPlugin` — Settings are for a plugin that the intent does not have.
  - `plugin` — Name in the settings table.
- `NameReserved` — The host reserves this name for its factory code.
  - `name` — Reserved name.
- `NameTaken` — Another plugin has this name: it is registered under it, or runs under it on this node.
  - `name` — Taken name.

### `Cause::joined`

```rust
pub fn joined(causes: &[Self]) -> String
```

The messages of `causes`, one after another in one clause.

### `Cause::part`

```rust
pub fn part(&self) -> IntentPart
```

The part of the intent that must change, or that the owner must provide.

Implements:

```rust
impl Clone for Cause
impl Debug for Cause
impl Display for Cause
impl Error for Cause
impl Serialize for Cause
```

## struct `ChangedBy`

`src/registry/intent/changed.rs`

```rust
pub struct ChangedBy<N = NodeName> {
    pub registration: RegistrationId,
    pub node: N,
    pub initiator: Initiator,
}
```

Which accepted Space registration last changed one unit in the home, and who offered it.

- `registration` — The registration that made the change.
- `node` — The member that offered the registration.
- `initiator` — Who initiated the registration and why.

Implements:

```rust
impl<N: Clone> Clone for ChangedBy<N>
impl<N: Debug> Debug for ChangedBy<N>
impl<N: Eq> Eq for ChangedBy<N>
impl<N: PartialEq> PartialEq for ChangedBy<N>
impl<N> Serialize for ChangedBy<N> where N: Serialize
```

## enum `ChannelAction`

`src/ports/channel/message.rs`

```rust
pub enum ChannelAction<T = ChannelAttachment, Q = ChannelQuote> {
    Message(ChannelContent<T, Q>),
    Sessions,
    SelectSession(String),
    Cancel,
    Backtrack,
    Status,
    Compact,
    Clear,
    Everyone(Option<bool>),
    Halt(Option<String>),
    Archive(Option<String>),
    Takeover(Option<String>),
}
```

The meaning of an incoming message, independent of protocol command syntax.

- `Message` — Text and attachments for the conversation's Session.
- `Sessions` — List available Sessions.
- `SelectSession` — Select or create the named Session.
- `Cancel` — Stop the conversation's current work.
- `Backtrack` — Return to the message named by the input's reply target.
- `Status` — Show the conversation's Session and its context.
- `Compact` — Compact the conversation's history when its Session's next Run starts.
- `Clear` — Start the conversation over; its earlier messages stay recorded.
- `Everyone` — Open or close a group to members; absent queries its current setting.
- `Halt` — Halt a named subtree, or the conversation Session when absent.
- `Archive` — Archive a named subtree, or list archivable Sessions when absent.
- `Takeover` — Take a named root's tree over, or list those there are to take over when absent.

## struct `ChannelActivity`

`src/ports/channel.rs`

```rust
pub struct ChannelActivity {
    pub elapsed_seconds: u32,
    pub tools: Vec<ChannelToolActivity>,
}
```

A Run's current progress, containing only public tool names and outcomes.

- `elapsed_seconds` — Whole seconds elapsed since the Run started.
- `tools` — The latest tools in their start order, oldest first.

Implements:

```rust
impl Clone for ChannelActivity
```

## struct `ChannelActivityEpilogue`

`src/ports/channel.rs`

```rust
pub struct ChannelActivityEpilogue {
    pub elapsed_seconds: u32,
    pub rounds: u32,
    pub end: enco_core::RunEnd,
    pub unsent: bool,
    pub excerpt: String,
}
```

How a Run turned out, left in place of its view where the view was only for display.

- `elapsed_seconds` — Whole seconds the Run took.
- `rounds` — Number of Rounds the Run used.
- `end` — How the Run ended.
- `unsent` — Whether it finished without sending its last reply.
- `excerpt` — Shortened first line of its last reply, sent or not; empty when it has none.

Implements:

```rust
impl Clone for ChannelActivityEpilogue
```

## enum `ChannelActivityUpdate`

`src/ports/channel.rs`

```rust
pub enum ChannelActivityUpdate {
    View(ChannelActivity),
    Epilogue(ChannelActivityEpilogue),
    Remove,
}
```

How a Run's view in a conversation should be updated.

- `View` — Show or refresh the live progress view.
- `Epilogue` — End the view with the Run's epilogue: rewrite the view, or create one when none is shown.
- `Remove` — Remove the view.

Implements:

```rust
impl Clone for ChannelActivityUpdate
```

## struct `ChannelAttachment`

`src/ports/channel/message.rs`

```rust
pub struct ChannelAttachment {
    pub name: String,
    pub locator: String,
}
```

An attachment still held by the protocol.

- `name` — What the attachment is called: its filename, or what it is when it came without one.
- `locator` — The mapper's opaque locator for fetching it.

Implements:

```rust
impl Debug for ChannelAttachment
```

## struct `ChannelBackoff`

`src/ports/channel.rs`

```rust
pub struct ChannelBackoff(/* private field */);
```

Doubling waits between attempts of one channel operation, from one second up to
`CHANNEL_MAX_BACKOFF`.

### `ChannelBackoff::next`

```rust
pub fn next(&mut self, asked: Option<Duration>) -> Duration
```

The wait before the next attempt: the one the protocol asked for, or else the current
backoff. Either way the backoff then doubles.

Implements:

```rust
impl Default for ChannelBackoff
```

## enum `ChannelCallError`

`src/ports/channel.rs`

```rust
pub enum ChannelCallError {
    Protocol(Box<ChannelFault>),
    Store(crate::StoreError),
    NotSent(NotSent),
}
```

A mapper or protocol failure, distinct from failing to record its evidence.

- `Protocol` — The mapper or remote protocol rejected the operation.
- `Store` — Persistence failed; the operation must stop rather than treating this as a protocol refusal.
- `NotSent` — Nothing of the operation reached the service, or no more of it did: the hold ended.

Implements:

```rust
impl Debug for ChannelCallError
impl Display for ChannelCallError
impl Error for ChannelCallError
impl From<ChannelFault> for ChannelCallError
impl From<NotSent> for ChannelCallError
impl From<StoreError> for ChannelCallError
```

## struct `ChannelCommand`

`src/ports/channel.rs`

```rust
pub struct ChannelCommand {
    pub kind: ChannelCommandKind,
    pub description: String,
    pub direct: bool,
    pub group: bool,
}
```

A command offered by the host in protocol menus.

- `kind` — Which host command this is.
- `description` — Menu explanation supplied by the host.
- `direct` — Applies in private conversations: one-to-one ones, and those in a realm the owner declared
  private.
- `group` — Applies in group conversations that are not private.

## enum `ChannelCommandKind`

`src/ports/channel.rs`

```rust
pub enum ChannelCommandKind {
    Session,
    Cancel,
    Backtrack,
    Status,
    Compact,
    Clear,
    Everyone,
    Halt,
    Archive,
    Takeover,
}
```

The commands understood by the connection owner.

- `Session` — List or select Sessions.
- `Cancel` — Stop current work.
- `Backtrack` — Return to a previous message.
- `Status` — Show the conversation's Session and its context.
- `Compact` — Compact the conversation's history when its Session's next Run starts.
- `Clear` — Start the conversation over; its earlier messages stay recorded.
- `Everyone` — Change who can address the Agent in a group.
- `Halt` — Halt a Session subtree.
- `Archive` — Archive a named Session subtree.
- `Takeover` — Take a named root's tree over from a node that is out of reach.

## struct `ChannelContent`

`src/ports/channel/message.rs`

```rust
pub struct ChannelContent<T, Q = ChannelQuote> {
    pub text: String,
    pub attachments: Vec<T>,
    pub unviewable: Vec<enco_core::Unviewable>,
    pub quote: Option<Q>,
}
```

Text and attachments before or after fetching.

- `text` — The message's text.
- `attachments` — Attachments in protocol order, before or after attachment fetching.
- `unviewable` — Content kept only as a description, and why.
- `quote` — The messages this input replies to or forwards.

Implements:

```rust
impl<T, Q> From<&str> for ChannelContent<T, Q>
impl<T, Q> From<String> for ChannelContent<T, Q>
```

## enum `ChannelConversationName`

`src/ports/channel/message.rs`

```rust
pub enum ChannelConversationName {
    Name(String),
    Fetch(String),
}
```

A conversation's name carried by the protocol, or the locator to fetch it.

- `Name` — Carried with the incoming message.
- `Fetch` — An opaque locator passed to the mapper's fetch function.

Implements:

```rust
impl Clone for ChannelConversationName
impl Debug for ChannelConversationName
impl Eq for ChannelConversationName
impl PartialEq for ChannelConversationName
```

## struct `ChannelFault`

`src/ports/channel.rs`

```rust
pub struct ChannelFault {
    pub failure: enco_core::Failure,
    pub unknown: bool,
    pub fatal: bool,
    pub retry_after: Option<std::time::Duration>,
    pub origin: Option<enco_core::MappingOrigin>,
}
```

A protocol failure and the facts that determine retry and settlement.

- `failure` — The reported failure.
- `unknown` — Effects may have occurred, forbidding automatic resend.
- `fatal` — The connection is unusable, rather than only this destination.
- `retry_after` — Protocol-requested delay before another attempt.
- `origin` — Recorded response call when this failure arose while mapping a response.

Implements:

```rust
impl Debug for ChannelFault
impl Display for ChannelFault
impl Error for ChannelFault
impl From<ChannelFault> for ChannelCallError
```

## struct `ChannelIdentity`

`src/ports/channel.rs`

```rust
pub struct ChannelIdentity {
    pub protocol: String,
    pub account: String,
    pub facts: serde_json::Value,
}
```

Stable account identity declared by a mapper.

- `protocol` — A nonempty protocol name without colons, such as `telegram`.
- `account` — A nonempty, opaque account ID within that protocol; colons are allowed.
- `facts` — Protocol facts needed by subsequent mapper calls.

### `ChannelIdentity::channel_account`

```rust
pub fn channel_account(&self) -> ChannelAccount
```

The account, as its state and its hold go by it.

Implements:

```rust
impl Clone for ChannelIdentity
```

## struct `ChannelInput`

`src/ports/channel/message.rs`

```rust
pub struct ChannelInput {
    pub conversation: String,
    pub realm: Option<String>,
    pub conversation_name: Option<ChannelConversationName>,
    pub message: String,
    pub sender: Option<String>,
    pub sender_name: Option<String>,
    pub direct: bool,
    pub addressed: bool,
    pub reply_to: Option<String>,
    pub respond: Option<String>,
    pub action: ChannelAction,
}
```

An incoming message, before host authorization or attachment fetching.

- `conversation` — The conversation where replies go.
- `realm` — The realm this conversation is in, such as a Discord server or a Telegram chat with topics;
  `None` for a conversation on its own.

  The owner can declare a realm private.
- `conversation_name` — The conversation's name, such as a topic's title, when the protocol gives one; it only
  names a Session made for the conversation.
- `message` — This message's ID within its conversation.
- `sender` — The sender's protocol ID, when reported.
- `sender_name` — The sender's display name, when reported.
- `direct` — Whether the conversation is one to one.
- `addressed` — Whether this message addresses the bot.
- `reply_to` — The protocol ID of the message it replies to, when present.
- `respond` — The opaque handle to answer after acceptance and receipt acknowledgment.
- `action` — The host action requested by this message.

## struct `ChannelMessage`

`src/ports/channel/message.rs`

```rust
pub struct ChannelMessage {
    pub key: String,
    pub input: ChannelInput,
    pub origin: enco_core::MappingOrigin,
}
```

One protocol message, its acceptance key and recorded origin.

- `key` — Protocol key accepted at most once, including for commands.
- `input` — What this message asks the host to consider.
- `origin` — The recorded mapper call and this message's position in its result.

## struct `ChannelPacingGap`

`src/ports/channel.rs`

```rust
pub struct ChannelPacingGap {
    pub minimum_ms: u32,
    pub jitter_ms: u32,
}
```

The time the host leaves before each protocol message sent through one connection.

- `minimum_ms` — Minimum milliseconds between the previous send finishing and the next send starting.
- `jitter_ms` — Maximum extra milliseconds, chosen randomly before every send, including the first.

Implements:

```rust
impl Clone for ChannelPacingGap
impl Copy for ChannelPacingGap
```

## struct `ChannelQuote`

`src/ports/channel/message.rs`

```rust
pub struct ChannelQuote {
    pub kind: enco_core::QuoteKind,
    pub messages: ChannelQuoted,
}
```

Messages carried by an input, or the protocol locator by which to read them.

- `kind` — Whether the input replies to the messages or forwards them.
- `messages` — Content supplied by the protocol or waiting for preparation.

Implements:

```rust
impl Debug for ChannelQuote
```

## enum `ChannelQuoted`

`src/ports/channel/message.rs`

```rust
pub enum ChannelQuoted {
    Messages(Vec<ChannelQuotedMessage>),
    Fetch(String),
    Unavailable(String),
}
```

The protocol's available representation of quoted content.

- `Messages` — Already carried by this input.
- `Fetch` — An opaque locator passed to the same mapper's fetch function.
- `Unavailable` — Why the protocol cannot supply the messages.

Implements:

```rust
impl Debug for ChannelQuoted
```

## struct `ChannelQuotedMessage`

`src/ports/channel/message.rs`

```rust
pub struct ChannelQuotedMessage {
    pub depth: u8,
    pub sender: Option<String>,
    pub sender_name: Option<String>,
    pub conversation_name: Option<String>,
    pub sent_at: Option<enco_core::DateTime<enco_core::Utc>>,
    pub text: String,
    pub attachments: Vec<ChannelAttachment>,
    pub unviewable: Vec<enco_core::Unviewable>,
}
```

One quoted message before the host reads attachments and records owner identity.

- `depth` — Nesting depth; nested forwards follow their parent one level deeper.
- `sender` — The sender's protocol ID, when reported.
- `sender_name` — The sender's display name, when reported.
- `conversation_name` — The named original conversation, when it was elsewhere.
- `sent_at` — When the message was first sent, when reported.
- `text` — The protocol's readable message text.
- `attachments` — Attachments still held by the protocol, in message order.
- `unviewable` — Content that could not be shown, and why.

Implements:

```rust
impl Debug for ChannelQuotedMessage
```

## enum `ChannelReading`

`src/ports/channel.rs`

```rust
pub enum ChannelReading {
    Batch {
        messages: Vec<ChannelMessage>,
        protocol: Option<serde_json::Value>,
        accepted: Option<oneshot::Sender<()>>,
        acknowledged: oneshot::Receiver<()>,
    },
    Reset {
        failure: enco_core::Failure,
        accepted: oneshot::Sender<()>,
    },
}
```

One arrival's messages and protocol checkpoint, delivered in receive order.

- `Batch` — Accept the messages in order before committing the optional protocol checkpoint.
  - `messages` — Messages emitted by this arrival, each accepted at most once by its key.
  - `protocol` — The next committed protocol state; absent leaves it unchanged.
  - `accepted` — Complete after acceptance when request-based reading must wait before reading again.
  - `acknowledged` — Completes after all receipt acknowledgments finish; answers must wait for it.
- `Reset` — Clear a protocol checkpoint rejected by the mapper before reading from its initial state.
  - `failure` — Why the checkpoint was rejected.
  - `accepted` — Complete after the cleared checkpoint is committed.

## struct `ChannelSent`

`src/ports/channel.rs`

```rust
pub struct ChannelSent {
    pub message: Option<String>,
    pub origin: enco_core::MappingOrigin,
}
```

The confirmed result of sending one part.

- `message` — Protocol ID, absent when the protocol does not expose one.
- `origin` — The recorded call interpreting the send response.

## struct `ChannelSettings`

`src/ports/channel.rs`

```rust
pub struct ChannelSettings {
    pub base_url: enco_core::BaseUrl,
    pub secrets: std::collections::BTreeMap<String, enco_core::SecretName>,
}
```

The service and secret names chosen for one connection; values remain in transport.

- `base_url` — HTTP origin and optional base path used by this connection.
- `secrets` — The mapper's declared credential names mapped to the secrets that fill them; these are
  the secrets the connection reads.

Implements:

```rust
impl Clone for ChannelSettings
```

## struct `ChannelToolActivity`

`src/ports/channel.rs`

```rust
pub struct ChannelToolActivity {
    pub name: String,
    pub node: Option<enco_core::NodeName>,
    pub state: ChannelToolState,
    pub argument: String,
}
```

One tool call visible in a Run's progress view.

- `name` — The tool's model-visible name, without its arguments.
- `node` — The other node that runs the call; none when it runs where the Session is.
- `state` — The call's current outcome.
- `argument` — The value of the first argument that the call's schema requires, which says what the call
  is about; empty when it requires none.

  It is on one line, and one that the host shortened ends in `…`.

Implements:

```rust
impl Clone for ChannelToolActivity
```

## enum `ChannelToolState`

`src/ports/channel.rs`

```rust
pub enum ChannelToolState {
    Running,
    Ok,
    Failed,
    Unknown,
}
```

A tool's current state in a progress view.

- `Running` — The call is still running.
- `Ok` — The call succeeded.
- `Failed` — The call failed.
- `Unknown` — The call may have taken effect but its outcome is unknown.

Implements:

```rust
impl Clone for ChannelToolState
impl Copy for ChannelToolState
```

## struct `Child`

`src/ports/composer.rs`

```rust
pub struct Child {
    pub name: String,
    pub profile: ProfileName,
    pub state: ChildState,
}
```

A child of this Session, by the facts that change only at moments its parent sees.

- `name` — Its name relative to this Session.
- `profile` — Its current profile.
- `state` — Whether this Session waits for its answer, how it was halted and where its replies go.

Implements:

```rust
impl Clone for Child
impl Debug for Child
```

## enum `CodeSource`

`src/registry/intent.rs`

```rust
pub enum CodeSource {
    Factory,
    Directory {
        registration: RegistrationId,
        directory: SourceDirectory,
    },
}
```

Where the code a plugin runs came from; new settings leave it as it was.

- `Factory` — Code shipped with a host, registered or not. It names no bytes: each node runs its own
  host's.
- `Directory` — A registered source directory.
  - `registration` — The registration that chose the directory.
  - `directory` — The directory it chose.

### `CodeSource::directory`

```rust
pub fn directory(&self) -> Option<&SourceDirectory>
```

The source directory, absent for factory code.

Implements:

```rust
impl Clone for CodeSource
impl Copy for CodeSource
impl Debug for CodeSource
impl Eq for CodeSource
impl PartialEq for CodeSource
impl Serialize for CodeSource
```

## struct `CodeState`

`src/registry/changes.rs`

```rust
pub struct CodeState {
    pub health: Option<Health>,
    pub active: bool,
}
```

How the code a registration gave a plugin, by choosing it or by giving it new settings, stands
now on one node.

It is judged by the reference the registration wrote while the plugin runs it, which may be on
another host's factory code, else by the one following it writes on this host.

- `health` — Its health; absent when it was never tried here, and for factory code run as itself, which
  is never on trial.
- `active` — Whether the plugin still runs it; a trial generation it does not run was never promoted.

Implements:

```rust
impl Clone for CodeState
impl Debug for CodeState
impl Serialize for CodeState
```

## enum `CommandEffect`

`src/ports/store/error.rs`

```rust
pub enum CommandEffect {
    Nothing,
    Unknown,
}
```

What is known to have happened to a command whose decision this node does not have.

- `Nothing` — Nothing was written to the control plane.
- `Unknown` — The command was taken, or may have been: it may have taken effect, or may yet.

Implements:

```rust
impl Clone for CommandEffect
impl Copy for CommandEffect
impl Debug for CommandEffect
impl Eq for CommandEffect
impl PartialEq for CommandEffect
```

## struct `Commit`

`src/ports/store/commit.rs`

```rust
pub struct Commit {
    pub entries: Vec<Entry>,
    pub plan: Option<std::sync::Arc<super::PlanWrite>>,
    pub deliveries: Vec<SessionDelivery>,
}
```

An atomic append of Log facts, Inbox consumption and cross-Session inputs.

- `entries` — Ordered facts to append.
- `plan` — A request plan accepted with the Attempt that refers to it.
- `deliveries` — Inputs committed with these facts, in order.

Implements:

```rust
impl Clone for Commit
```

## enum `CommitOutcome`

`src/ports/store/commit.rs`

```rust
pub enum CommitOutcome {
    Committed,
    Rejected(CommitRejection),
}
```

Result of checking and committing a Session owner's transaction.

- `Committed` — The facts committed, with the inputs handed to other Sessions.
- `Rejected` — No changes were written; the owning actor must record the tool's failure instead.

## enum `CommitRejection`

`src/ports/store/commit.rs`

```rust
pub enum CommitRejection {
    Halted,
    Archived(SessionName),
    ExistsWithProfile(ProfileName),
    ExistsWithWorkingDir(WorkingDir),
    ProfileUnknown(ProfileName),
}
```

A normal tool precondition failure, distinct from a storage failure.

- `Halted` — The sending Session has an unconsumed halt.
- `Archived` — The recipient no longer accepts inputs.
- `ExistsWithProfile` — The child already exists, with this profile rather than the supplied one.
- `ExistsWithWorkingDir` — The child already exists, with this working directory rather than the supplied one.
- `ProfileUnknown` — The running configuration has no profile by this name for a new child.

Implements:

```rust
impl Debug for CommitRejection
impl Display for CommitRejection
impl Error for CommitRejection
```

## struct `CompactionTarget`

`src/ports/composer.rs`

```rust
pub struct CompactionTarget {
    pub budget: Budget,
    pub overflowed: Option<Overflowed>,
}
```

The summarizing model the kernel selected.

- `budget` — Limits of the selected model.
- `overflowed` — As on `ReplyTarget::overflowed`, for the combination behind this target.

Implements:

```rust
impl Clone for CompactionTarget
```

## enum `CompleteError`

`src/ports/provider.rs`

```rust
pub enum CompleteError {
    Failed(Failure),
    Overflow(Overflow),
}
```

Why a completion did not happen.

- `Failed` — The request failed.
- `Overflow` — The service turned the request away as too large; a smaller request may succeed.

### `CompleteError::into_failure`

```rust
pub fn into_failure(self) -> Failure
```

The failure a caller that cannot shrink its request reports.

Implements:

```rust
impl Clone for CompleteError
impl Debug for CompleteError
impl From<Failure> for CompleteError
impl PartialEq for CompleteError
```

## struct `Completion`

`src/ports/provider.rs`

```rust
pub struct Completion {
    pub message: Message,
    pub usage: Usage,
    pub stop: StopReason,
}
```

Provider output with host-assigned call identities.

- `message` — Assistant message, including opaque provider extensions.
- `usage` — Token usage reported by the provider.
- `stop` — Stop condition reported by the provider.

Implements:

```rust
impl Clone for Completion
impl Debug for Completion
```

## struct `CompletionEndpoint`

`src/profile.rs`

```rust
pub struct CompletionEndpoint {
    pub endpoint: crate::Endpoint,
    pub budget: crate::Budget,
    pub accepts: std::collections::BTreeSet<enco_core::Modality>,
}
```

A profile's endpoint with the context limits required by completion.

- `endpoint` — Resolved service shared with all endpoint users.
- `budget` — Context window and reserved output of this model.
- `accepts` — Non-text inputs accepted by this model.

Implements:

```rust
impl Clone for CompletionEndpoint
```

## struct `ComposeInput`

`src/ports/composer.rs`

```rust
pub struct ComposeInput {
    pub round: RoundId,
    pub home: Home,
    pub now: DateTime<Utc>,
    pub timezone: Tz,
    pub session: SessionRecord,
    pub children: Vec<Child>,
    pub profiles: Vec<DelegableProfile>,
    pub transcript: Transcript,
    pub blob_paths: std::collections::HashMap<ContentHash, String>,
    pub factory: std::collections::BTreeMap<PluginId, ContentHash>,
    pub previous_plan: Option<ContextPlan>,
    pub compaction_requested: bool,
    pub owner_context: Option<OwnerContext>,
    pub lost_contact: Option<super::LostContact>,
    pub profile_instructions: Option<RegisteredText>,
    pub omitted: Vec<Omission>,
    pub unavailable: Vec<(String, Failure)>,
    pub tools: Vec<ToolSpec>,
    pub lifeline: Vec<String>,
    pub safe_mode: Option<SafeMode>,
    pub reply: ReplyTarget,
    pub compaction: Option<CompactionTarget>,
}
```

Fixed Round inputs, with the selected budgets and recorded recovery facts for this composition.

- `round` — Identity used to seed this Round's deterministic runtime.
- `home` — The home of the node running this Round.
- `now` — UTC instant sampled once for this Round.
- `timezone` — Owner's time zone, shared with recurring schedules.
- `session` — Session metadata sampled for this Round.
- `children` — Unarchived direct children in creation order.
- `profiles` — Profiles available to new children on this node; empty when delegation is unavailable.
- `transcript` — Canonical history after the latest compaction.
- `blob_paths` — The path of each blob the transcript refers to, as `Home::portable` writes it.

  They are its images, and the attachments and files of its inputs, by content hash.
- `factory` — This host's factory code, by plugin: what tells factory code the transcript names as this
  host's or another's.
- `previous_plan` — Plan of the latest completed reply request; the composer decides whether to reuse it.
- `compaction_requested` — Whether the owner asked to compact the conversation before this Round's reply.
- `owner_context` — The owner's context; absent unless this Session's profile and every ancestor's give it.
- `lost_contact` — That the node running this Round was out of contact with its Space as the Round began.
- `profile_instructions` — The registered instructions of the Session's profile; absent when none are registered
  or in safe mode.
- `omitted` — Content the host could not supply, recorded with the plan whatever the composer returns.
- `unavailable` — Published plugins whose tools are left out of the Round, and why now.
- `tools` — The tools that may be disclosed this Round, each name once.
- `lifeline` — The tools that every reply plan of this Session must disclose, by name.
- `safe_mode` — Why this Round uses factory instructions and lifeline tools, if applicable.
- `reply` — The reply model this composition is for.
- `compaction` — The summarizing model; absent when no compaction candidate is usable.

Implements:

```rust
impl Clone for ComposeInput
```

## struct `ComposerSettings`

`src/profile.rs`

```rust
pub struct ComposerSettings {
    pub plugin: enco_core::PluginName,
    pub options: ComposerOptions,
}
```

A profile's selected composer and its invocation options.

- `plugin` — Registered name of the plugin exporting composition.
- `options` — Options checked against the code selected for each composition.

Implements:

```rust
impl Clone for ComposerSettings
impl Debug for ComposerSettings
impl<'de> Deserialize<'de> for ComposerSettings
impl PartialEq for ComposerSettings
```

## enum `Composition`

`src/ports/composer.rs`

```rust
pub enum Composition {
    Plan(CompositionPlan),
    Compact {
        upto: LogPos,
        plan: CompositionPlan,
    },
}
```

A ready reply request or a request to summarize earlier complete Rounds first.

- `Plan` — Ready for a reply attempt.
- `Compact` — Summarize an inclusive prefix ending at a complete Round.
  - `upto` — Inclusive compaction boundary: a Round end before the latest transcript item, so the
    reply after the summary has history to answer.
  - `plan` — Tool-free request to generate the summary.

## struct `CompositionPlan`

`src/ports/composer.rs`

```rust
pub struct CompositionPlan {
    pub items: Vec<PlanItem>,
    pub tools: Vec<String>,
    pub max_output_tokens: u32,
    pub omitted: Vec<Omission>,
}
```

Composer output before the kernel freezes the Round's tool definitions with it.

- `items` — What the request holds, in order; every item sends the model something.
- `tools` — The tools to disclose, by name.
- `max_output_tokens` — The most tokens the reply may use; the kernel checks it against the target's budget.
- `omitted` — Content this policy left out, with its reasons.

Implements:

```rust
impl Clone for CompositionPlan
impl Debug for CompositionPlan
```

## enum `ConfigEntry`

`src/registry.rs`

```rust
pub enum ConfigEntry {
    Channel {
        name: String,
    },
    Endpoint {
        endpoint: String,
    },
    Composer {
        profile: ProfileName,
    },
}
```

A configuration entry that names a plugin, without copying its invocation parameters.

- `Channel` — A named channel connection.
  - `name` — Name in the channel table.
- `Endpoint` — A named model service.
  - `endpoint` — Name in the endpoint table.
- `Composer` — A profile's composer selection and options.
  - `profile` — Name in the profile table.

Implements:

```rust
impl Clone for ConfigEntry
impl Debug for ConfigEntry
impl Display for ConfigEntry
impl Eq for ConfigEntry
impl PartialEq for ConfigEntry
impl Serialize for ConfigEntry
```

## struct `ConfigStatus`

`src/registry/status.rs`

```rust
pub struct ConfigStatus {
    pub running: RegistrationId,
    pub registered: RegistrationId,
    pub invalid: Vec<crate::SettingsError>,
    pub unserved_uses: Vec<UnservedUse>,
    pub misnamed_nodes: Vec<MisnamedNodes>,
}
```

Configuration is one intent document; a rollback changes only its active reference.

- `running` — Registration of the running configuration.
- `registered` — Registration of the configuration the latest registrations selected.
- `invalid` — Host tables which the current host cannot interpret.
- `unserved_uses` — Uses which cannot currently be served.
- `misnamed_nodes` — Entries of the registered configuration that name nodes which are not members of the
  Space; those in tables this host cannot interpret are left out.

Implements:

```rust
impl Serialize for ConfigStatus
```

## enum `ConfigTable`

`src/registry.rs`

```rust
pub enum ConfigTable {
    Single(&'static str),
    Named(&'static str),
}
```

The structural unit owned by one configuration declaration.

- `Single` — The table is one configuration section.
- `Named` — Each named entry is a configuration section.

### `ConfigTable::name`

```rust
pub fn name(self) -> &'static str
```

Top-level key owned by the declaration.

Implements:

```rust
impl Clone for ConfigTable
impl Copy for ConfigTable
```

## struct `ConnectionWrite`

`src/ports/store/inbox.rs`

```rust
pub struct ConnectionWrite {
    pub account: ChannelAccount,
    pub held: Epoch,
    pub state: serde_json::Value,
    pub handled: Option<Handled>,
}
```

What the connection of a channel account commits, with the input it brings, if any.

- `account` — The account the connection is for.
- `held` — The hold of the account in which this node has the connection.
- `state` — The complete state it has from then on.
- `handled` — What it is done with from then on; none when only its state changes.

Implements:

```rust
impl Clone for ConnectionWrite
```

## struct `ConsumedMessage`

`src/ports/store/inbox.rs`

```rust
pub struct ConsumedMessage {
    pub session: SessionId,
    pub pos: LogPos,
    pub owner: bool,
}
```

Where a channel message became a Session's input.

- `session` — The Session that consumed it.
- `pos` — Its position in that Session's Log.
- `owner` — Whether its sender was the owner when it was accepted.

## struct `Contact`

`src/ports/store/contact.rs`

```rust
pub struct Contact {
    pub here: ContactHere,
    pub absent: Vec<AbsentNode>,
    pub back: Vec<NodeRef>,
}
```

How this node stands with its Space's control plane, and which others are away.

While this node is out of contact it says nothing of the others: what it has read of them may be
long out of date.

- `here` — Whether this node is in contact.
- `absent` — The other nodes that are away, in the order of their identities.
- `back` — The other nodes that were away before, and have been in contact for a while since.

### `Contact::absence_of`

```rust
pub fn absence_of(&self, node: NodeId) -> Option<&AbsentNode>
```

How `node` is away; none while it is in contact, as far as this node can tell.

### `Contact::is_gone`

```rust
pub fn is_gone(&self, node: NodeId) -> bool
```

Whether `node` is away for so long that its trees may be taken over.

### `Contact::lost`

```rust
pub fn lost(&self) -> Option<LostContact>
```

How this node is out of contact; none while it is in contact.

### `Contact::trees_wait`

```rust
pub fn trees_wait(&self) -> Option<LostContact>
```

As `Self::lost`, once the trees this node holds wait for contact.

Implements:

```rust
impl Clone for Contact
impl Debug for Contact
impl Default for Contact
impl Eq for Contact
impl PartialEq for Contact
impl Serialize for Contact
```

## enum `ContactHere`

`src/ports/store/contact.rs`

```rust
pub enum ContactHere {
    Steady,
    Lost(LostContact),
    Regained,
}
```

Whether this node is in contact with the control plane.

- `Steady` — It is, or was not confirmed only just now.
- `Lost` — It lost contact a while ago, or has had none since Enco started.
- `Regained` — It is again, and not yet for so long that it would count as steady.

Implements:

```rust
impl Clone for ContactHere
impl Copy for ContactHere
impl Debug for ContactHere
impl Default for ContactHere
impl Eq for ContactHere
impl PartialEq for ContactHere
impl Serialize for ContactHere
```

## enum `ContentKind`

`src/ports/store/content.rs`

```rust
pub enum ContentKind {
    Artifact,
    Blob,
}
```

Which of the store's two kinds of content-addressed files an address is of.

- `Artifact` — Component bytes, removed once nothing retains them.
- `Blob` — Bytes that are kept, such as a source file or a configuration original.

Implements:

```rust
impl Clone for ContentKind
impl Copy for ContentKind
impl Debug for ContentKind
impl<'de> Deserialize<'de> for ContentKind
impl Display for ContentKind
impl Eq for ContentKind
impl Ord for ContentKind
impl PartialEq for ContentKind
impl PartialOrd for ContentKind
impl Serialize for ContentKind
```

## struct `ContextError`

`src/ports/context.rs`

```rust
pub struct ContextError(pub String);
```

A context source failed to supply its authoritative content.

Implements:

```rust
impl Debug for ContextError
impl Display for ContextError
impl Error for ContextError
```

## struct `ContextQuery`

`src/ports/context.rs`

```rust
pub struct ContextQuery {
    pub session: SessionRecord,
    pub latest_event: Option<Event>,
    pub new_input: bool,
    pub cancel: tokio_util::sync::CancellationToken,
}
```

Shared input to a Round's context sources.

- `session` — Session for which content is being assembled.
- `latest_event` — Latest consumed input; does not imply source data is unchanged.
- `new_input` — Whether this Round consumed any new Inbox input.
- `cancel` — Child of the current Run cancellation token.

## struct `ContextUsage`

`src/kernel/overview.rs`

```rust
pub struct ContextUsage {
    pub last_request: Option<LastRequest>,
    pub compaction_requested: bool,
}
```

How much context a Session's current conversation uses, as recorded.

- `last_request` — The latest completed reply request in the conversation, if any.
- `compaction_requested` — Whether a compaction request waits for the next Run.

Implements:

```rust
impl Clone for ContextUsage
impl Debug for ContextUsage
```

## enum `ControlError`

`src/ports/store/error.rs`

```rust
pub enum ControlError {
    Unavailable(super::Unavailable),
    TookNothing {
        node: NodeName,
        cause: NotTaken,
    },
    Unclaimed {
        seconds: u64,
    },
    DecisionUnknown {
        command: CommandId,
        reason: String,
    },
}
```

Why this node has no decision of the control plane on a command, while its own store is whole.

- `Unavailable` — The control plane takes no command from this node now: nothing happened.
- `TookNothing` — The member that was to record the command took nothing, so nothing happened. The failure is
  that member's: this node's store is whole.
  - `node` — The member, where the failure is to be looked into.
  - `cause` — Why it took nothing.
- `Unclaimed` — No member took the command in time, though this node reaches as many as it takes: nothing
  happened.
  - `seconds` — How long this node tried.
- `DecisionUnknown` — The control plane took the command, or may have, and no decision reached this node.

  Whether it was decided is not known here: it may have taken effect, or may yet.
  - `command` — The command it took, or may have.
  - `reason` — Why no decision reached this node.

### `ControlError::effect`

```rust
pub fn effect(&self) -> CommandEffect
```

What is known to have happened to the command.

Implements:

```rust
impl Clone for ControlError
impl Debug for ControlError
impl Display for ControlError
impl Eq for ControlError
impl Error for ControlError
impl From<ControlError> for KernelError
impl From<ControlError> for RegistryError
impl From<ControlError> for SubmitError
impl From<Unavailable> for ControlError
impl PartialEq for ControlError
```

## struct `ControlPlane`

`src/ports/store/control.rs`

```rust
pub struct ControlPlane {
    pub space: u32,
    pub registration: Option<RegistrationId>,
    pub members: Vec<Member>,
    pub removed: Vec<RemovedNode>,
}
```

The Space's control plane as this node has applied it.

Members that have applied as much hold the same one.

- `space` — The Space's version; a host opens only a Space of the version it speaks.
- `registration` — The latest registration accepted; none before the first.
- `members` — The Space's members, in node-identity order.
- `removed` — The nodes that were removed from the Space, in node-identity order.

### `ControlPlane::full_nodes`

`src/nodes.rs`

```rust
pub fn full_nodes(&self) -> impl Iterator<Item = FullMember<'_>>
```

The members that are full nodes, in node-identity order.

Implements:

```rust
impl Clone for ControlPlane
impl Debug for ControlPlane
impl Eq for ControlPlane
impl PartialEq for ControlPlane
impl Serialize for ControlPlane
```

## struct `ConversationRoot`

`src/kernel/lifecycle.rs`

```rust
pub struct ConversationRoot {
    pub account: ChannelAccount,
    pub conversation: String,
    pub replaces: Option<SessionId>,
    pub name: SessionName,
    pub profile: ProfileName,
}
```

A channel conversation that needs a root of its own.

- `account` — The channel account the conversation is with.
- `conversation` — The conversation's ID in the protocol.
- `replaces` — The Session the conversation went to before, if it had one.
- `name` — The name the root gets, or a number after it when another root holds it.
- `profile` — The profile the root starts with.

Implements:

```rust
impl Clone for ConversationRoot
impl Debug for ConversationRoot
```

## struct `Credential`

`src/ports/runtime.rs`

```rust
pub struct Credential {
    pub name: String,
    pub required: bool,
    pub placements: Vec<Placement>,
}
```

A declared credential; transport validates placement and alone reads its value.

- `name` — Name used in the owner's secret mapping.
- `required` — Whether the mapping must be present.
- `placements` — Every origin and location populated by transport; never empty.

### `Credential::caller_selected`

```rust
pub fn caller_selected(&self) -> bool
```

Whether one placement follows the caller's service, which also supplies this credential's secret.

Implements:

```rust
impl Clone for Credential
impl Serialize for Credential
```

## struct `DeclinedAlignment`

`src/registry/align.rs`

```rust
pub struct DeclinedAlignment {
    pub plugins: Vec<PluginName>,
    pub causes: Vec<Cause>,
}
```

Plugins that keep running another host's factory code because admission declined to align
them, and why.

- `plugins` — The plugins aligning would move, by the names they run under.
- `causes` — Why admission declined them, together.

Implements:

```rust
impl Clone for DeclinedAlignment
impl Debug for DeclinedAlignment
impl Serialize for DeclinedAlignment
```

## struct `DelegableProfile`

`src/ports/composer.rs`

```rust
pub struct DelegableProfile {
    pub name: ProfileName,
    pub description: String,
    pub reply: Vec<ProfileEndpoint>,
}
```

A profile a newly delegated child can use on this node.

- `name` — Validated profile name.
- `description` — Owner-written purpose.
- `reply` — Reply endpoints in effect on this node, in configured order; at least one.

Implements:

```rust
impl Clone for DelegableProfile
```

## enum `Difference`

`src/registry/status.rs`

```rust
pub enum Difference {
    Removed {
        by: RegistrationId,
    },
    Name {
        running: PluginName,
    },
    Code,
    Settings,
}
```

One way in which what runs for a plugin differs from what is registered for it.

- `Removed` — A registration removed the plugin, and mechanical recovery still runs it; nothing else is
  left to compare.
  - `by` — Registration that removed it.
- `Name` — The plugin runs under a name from an earlier registration.
  - `running` — Routing name.
- `Code` — The running code differs from the registered code.
- `Settings` — The running settings differ from the registered settings.

Implements:

```rust
impl Clone for Difference
impl Debug for Difference
impl Eq for Difference
impl PartialEq for Difference
impl Serialize for Difference
```

## struct `Elsewhere`

`src/ports/store/lookup.rs`

```rust
pub struct Elsewhere {
    pub holder: Holder,
    pub copy: TreeCopy,
    pub held_up: Option<HeldUp>,
}
```

Where a Session is that another node holds, and how far this node's copy of it goes.

- `holder` — The node that holds it.
- `copy` — This node's copy of its tree.
- `held_up` — The inputs for its tree that this node accepted and the holder has not taken; none when it
  took every one.

  Of a holder that was removed from the Space it is none too: nothing is handed to it.

Implements:

```rust
impl Clone for Elsewhere
impl Debug for Elsewhere
impl Eq for Elsewhere
impl PartialEq for Elsewhere
impl Serialize for Elsewhere
```

## struct `Endpoint`

`src/settings.rs`

```rust
pub struct Endpoint {
    pub name: String,
    pub plugin: enco_core::PluginName,
    pub settings: enco_core::ProviderSettings,
    pub nodes: Option<enco_core::Nodes>,
}
```

A resolved model service, independent of its caller and code generation.

- `name` — Name of the configured model service.
- `plugin` — Registered plugin name whose exports serve this endpoint.
- `settings` — Durable parameters copied into AttemptStarted.
- `nodes` — The nodes the owner limits this service to; absent, it is in effect on every node.

Implements:

```rust
impl Clone for Endpoint
```

## struct `EndpointSpec`

`src/settings.rs`

```rust
pub struct EndpointSpec {
    pub endpoint: Endpoint,
    pub window_tokens: Option<std::num::NonZeroU32>,
    pub max_output_tokens: Option<std::num::NonZeroU32>,
    pub dimensions: Option<std::num::NonZeroUsize>,
    pub accepts: std::collections::BTreeSet<enco_core::Modality>,
}
```

A named model service; each user checks the facts it needs.

- `endpoint` — Resolved name, plugin and invocation parameters.
- `window_tokens` — Model's context window, if known.
- `max_output_tokens` — Model's output limit, if known.
- `dimensions` — Embedding width, if applicable.
- `accepts` — Non-text input capabilities declared by the owner.

Implements:

```rust
impl Clone for EndpointSpec
```

## struct `Endpoints`

`src/profile.rs`

```rust
pub struct Endpoints {
    /* private fields */
}
```

An ordered, nonempty set of completion candidates accepted by configuration parsing.

### `Endpoints::iter`

```rust
pub fn iter(&self) -> impl Iterator<Item = &CompletionEndpoint>
```

Every configured candidate in the owner's order, whichever nodes each is in effect on.

Which of them a node uses is the registry view's to say.

Implements:

```rust
impl Clone for Endpoints
```

## struct `Environment`

`src/environment.rs`

```rust
pub struct Environment {
    /* private fields */
}
```

Registered variables, each with what it is set to and the scope whose `env` table set it.

It is parsed from one table, or is one laid over another, so every text it holds can be set
on a process.

### `Environment::from_document`

```rust
pub fn from_document(document: &Value, origin: Scope) -> Result<Self, SettingsError>
```

Parse the `env` table of `document`, a configuration of `origin`; a document without one
registers no variable.

### `Environment::given`

```rust
pub fn given<'a>(&'a self, open: &'a OpenSecrets) -> impl Iterator<Item = (&'a VariableName, Given<'a>)>
```

Each variable with what a process started now is given for it, in name order.

A variable that names a secret is set only while `open` holds that secret.

### `Environment::describe`

```rust
pub fn describe(&self, open: &OpenSecrets) -> Vec<Variable>
```

Each variable as it is described given the secrets `open` holds, in name order.

### `Environment::secrets`

```rust
pub fn secrets(&self) -> impl Iterator<Item = (&VariableName, &SecretName)>
```

Each variable that names a secret, with the secret, in name order.

Implements:

```rust
impl Clone for Environment
impl Debug for Environment
impl Default for Environment
impl Eq for Environment
impl PartialEq for Environment
```

## struct `Export`

`src/registry/exports.rs`

```rust
pub struct Export<T: ?Sized> {
    pub code: CodeRef,
    pub adapter: std::sync::Arc<T>,
}
```

An invocation's immutable association between code and registry identity.

- `code` — Exact code used for this invocation, a generation or factory code, and its plugin.
- `adapter` — Compiled adapter retained until this invocation ends.

## struct `Exports`

`src/registry/exports.rs`

```rust
pub struct Exports {
    /* private fields */
}
```

Derived routing view. Holding it does not prevent the registry from publishing a new view.

### `Exports::factory`

```rust
pub fn factory(&self) -> &BTreeMap<PluginId, ContentHash>
```

This host's factory code, by the plugin it is reserved for, whether or not it loaded.

### `Exports::channel`

```rust
pub fn channel(&self, plugin: &PluginName) -> Result<Export<dyn Channel>, Failure>
```

Resolve the active mapper; connection settings were checked during registration.

### `Exports::completion`

```rust
pub fn completion(&self, endpoint: &Endpoint, safe_mode: bool) -> Result<Export<dyn Provider>, Failure>
```

Resolve a completion use, using the Round's fixed mode.

### `Exports::embedding`

```rust
pub fn embedding(&self, endpoint: &Endpoint) -> Result<Export<dyn Embedding>, Failure>
```

Resolve embedding at the start of one synchronization call.

### `Exports::decision`

```rust
pub fn decision(&self, endpoint: &Endpoint) -> Result<Export<dyn Decision>, Failure>
```

Resolve decision at the start of one policy evaluation.

### `Exports::composer`

```rust
pub fn composer(&self, settings: &ComposerSettings, safe_mode: bool) -> Result<BoundComposer, Failure>
```

Select the current composer and normalize its profile options in one binding step.

Safe mode always uses the host's factory composer code with empty options.

### `Exports::node_name`

```rust
pub fn node_name(&self) -> &NodeName
```

The name of the node this view was built on.

### `Exports::secrets`

```rust
pub fn secrets(&self) -> &[ListedSecret]
```

Every secret that held a value when this view was built, as it stood on this node; a name
was open here when one of its rows is open.

Status reads it, so that what it reports missing is what the routes were built without;
routing never asks it.

### `Exports::plugin_secrets`

```rust
pub fn plugin_secrets(&self) -> impl Iterator<Item = (&PluginName, &SecretName)>
```

Each secret that a plugin that runs or would run here reads, with the plugin, in plugin
and then secret name order.

### `Exports::active`

```rust
pub fn active(&self) -> impl Iterator<Item = Active<'_>>
```

The code that runs under each name in ordinary operation, in name order.

## struct `FactoryPlugin`

`src/registry.rs`

```rust
pub struct FactoryPlugin {
    pub name: PluginName,
    pub id: PluginId,
    pub artifact: &'static [u8],
}
```

A plugin supplied with the host binary.

- `name` — Host-reserved routing name.
- `id` — Stable host-assigned identity, independent of component self-description.
- `artifact` — Component bytes embedded in the host binary, readable for the whole process.

Implements:

```rust
impl Clone for FactoryPlugin
```

## struct `FactoryStatus`

`src/registry/intent.rs`

```rust
pub struct FactoryStatus {
    pub name: PluginName,
    pub artifact: ContentHash,
}
```

The code this host ships for a name it reserves.

- `name` — Name reserved by the host.
- `artifact` — Content address of this host's factory code.

Implements:

```rust
impl Clone for FactoryStatus
impl Serialize for FactoryStatus
```

## enum `FetchError`

`src/ports/store/error.rs`

```rust
pub enum FetchError {
    Unobtained(Unobtained),
    Store(StoreError),
}
```

Why reading content by address, asking other members when this node lacks it, failed.

- `Unobtained` — No member gave the bytes.
- `Store` — This node's own store failed reading or storing the bytes.

Implements:

```rust
impl Clone for FetchError
impl Debug for FetchError
impl Display for FetchError
impl Error for FetchError
impl From<FetchError> for RegistryError
impl From<StoreError> for FetchError
impl From<Unobtained> for FetchError
```

## enum `FetchWait`

`src/ports/store/content.rs`

```rust
pub enum FetchWait {
    Never,
    ForUnreached,
}
```

Whether a content fetch waits for members this node does not reach.

- `Never` — The other members are asked once, and the fetch fails when none of them gave the bytes.
- `ForUnreached` — While some member is not reached, the members are asked again after each pause, for a
  while from the start of the fetch.

Implements:

```rust
impl Clone for FetchWait
impl Copy for FetchWait
impl Debug for FetchWait
impl Eq for FetchWait
impl PartialEq for FetchWait
```

## struct `Fetched`

`src/ports/channel/message.rs`

```rust
pub struct Fetched<T> {
    pub content: Result<T, String>,
    pub origin: Option<enco_core::MappingOrigin>,
}
```

What a channel mapper's fetch found at a locator.

- `content` — The content, or why the protocol cannot provide it.
- `origin` — The last recorded fetch call, which holds every response the mapper read; absent only
  when a failure carried none.

Implements:

```rust
impl<T: Debug> Debug for Fetched<T>
```

## enum `FileChangeKind`

`src/registry/changes.rs`

```rust
pub enum FileChangeKind {
    Configuration {
        sections: Vec<String>,
    },
    Text,
    Removed,
}
```

What a registration did to a unit that is one file: the case `FileChange` records, and what
the content it gave is.

- `Configuration` — It gave a configuration file a document.
  - `sections` — The sections that differ from the document before, as the owners of the tables divide
    them.
- `Text` — It gave a file that is registered as text a text, the first or in place of another.
- `Removed` — It removed the file.

Implements:

```rust
impl Clone for FileChangeKind
impl Debug for FileChangeKind
impl Eq for FileChangeKind
impl PartialEq for FileChangeKind
impl Serialize for FileChangeKind
```

## struct `FirstStart`

`src/registry/startup.rs`

```rust
pub struct FirstStart {
    /* private fields */
}
```

The first start of the node that founds a Space, before the Space's first registration.

The host prepares that registration on it, and may first have a change to the node's own
intent planned. Nothing is in effect before the Space's first registration, so the node's own
cannot stand by itself here: it is committed only once the Space's is admitted too, and right
before it.

### `FirstStart::baseline`

```rust
pub fn baseline(&self) -> Result<RegisteredIntent, RegistryError>
```

The Space's intent to prepare the first registration on: the names this host reserves,
and nothing registered.

### `FirstStart::node_intent`

```rust
pub fn node_intent(&self) -> RegisteredNodeIntent
```

What the node registers of its own intent so far.

That is nothing, unless an earlier first start committed it and the control plane then
did not take the Space's first registration.

### `FirstStart::plan_node_intent`

```rust
pub fn plan_node_intent(&mut self, request: NodeRegistrationRequest) -> Result<(), RegistryError>
```

Plan the change to the node's own intent, to be committed with the Space's first
registration; nothing is written.

### `FirstStart::environment_with`

```rust
pub fn environment_with(&self, configuration: Option<&Configuration>) -> Result<Arc<Environment>, RegistryError>
```

The variables the processes this node starts get once a first registration that brings
`configuration` stands.

They are those `Registry::environment_with` gives later on, with the change planned to
the node's own intent. Nothing is in effect before, so without one there are none.

### `FirstStart::register`

```rust
pub async fn register(self, request: RegistrationRequest) -> Result<Arc<Registry>, RegistryError>
```

Register the Space's first registration, after the node's own, and start on it.

Both are checked before either is committed. The uses it configures are not probed: a
first start makes no real call, so that a Space can be founded offline.

## struct `FollowWrite`

`src/ports/store/registry.rs`

```rust
pub struct FollowWrite {
    pub through: RegistrationId,
    pub references: ReferenceWrite,
    pub replaced: Replaced,
}
```

What one follow writes on this node: its references move to what the registrations through
`through` leave registered, and the node records what they replaced.

The references that run another host's factory code, and that admission lets move to this
host's under what is registered, move in the same write.

A follow may pass several registrations at once. Those between are not run here, so nothing
is written of them: neither a trial nor what they would have replaced.

- `through` — The registration followed through: an accepted one after the last this node followed
  through.
- `references` — The references it moves.
- `replaced` — What these writes replaced here.

Implements:

```rust
impl Clone for FollowWrite
impl Debug for FollowWrite
impl Eq for FollowWrite
impl PartialEq for FollowWrite
```

## struct `ForkPart`

`src/fork.rs`

```rust
pub struct ForkPart {
    pub session: SessionName,
    pub created: bool,
    pub archived: bool,
    pub round: Vec<Entry>,
    pub entries: Vec<Entry>,
}
```

One Session's part of a fork, as the node that did it still has it.

- `session` — The Session whose part it is, by its name there.
- `created` — Whether it was created in that part, and so does not exist where the tree went on.
- `archived` — Whether the owner archived it in that part.
- `round` — The entries of the Round in which the part starts, up to there.

  They are no part of the fork, but a call that started among them may have come to its result
  in it.
- `entries` — Its entries in the fork, in order.

Implements:

```rust
impl Clone for ForkPart
impl Debug for ForkPart
```

## enum `Given`

`src/environment.rs`

```rust
pub enum Given<'a> {
    Text(&'a str),
    Secret {
        name: &'a enco_core::SecretName,
        value: &'a crate::SecretValue,
    },
    Unset {
        secret: &'a enco_core::SecretName,
    },
}
```

What a process started on this node is given for one registered variable.

- `Text` — The registered text.
- `Secret` — The value of a secret this node has open.
  - `name` — The secret the variable names.
  - `value` — Its value, which the process is given and no record or output may hold.
- `Unset` — Nothing: the variable names a secret this node cannot open, so the process runs without
  the variable.
  - `secret` — The secret the variable names.

Implements:

```rust
impl<'a> Clone for Given<'a>
impl<'a> Copy for Given<'a>
impl<'a> Debug for Given<'a>
```

## struct `Halted`

`src/kernel/lifecycle.rs`

```rust
pub struct Halted {
    pub sessions: Vec<SessionRef>,
    pub halt_pending: Vec<SessionRef>,
    pub lost_contact: Option<LostContact>,
}
```

A halted subtree, as far as its Sessions could take the halt.

- `sessions` — The Sessions halted, the top of the subtree first.
- `halt_pending` — Those of `sessions` that have not taken the halt, which stays in their Inboxes.
- `lost_contact` — How this node is out of contact, for which those wait: they take the halt once contact is
  back.

  None when their actors ended, after a failure or as the host shut down: they take it when
  the host next starts.

Implements:

```rust
impl Clone for Halted
impl Debug for Halted
impl Serialize for Halted
```

## enum `Handled`

`src/ports/store/inbox.rs`

```rust
pub enum Handled {
    Update(String),
    Delivery(DeliverySettlement),
    Session {
        id: SessionId,
        end: LogPos,
    },
}
```

What a connection is done with once and for all, which its later commits do not change.

What it is still busy with is in its state.

- `Update` — The update of the service with this key, which it accepted.
- `Delivery` — A delivery, with its final outcome.
- `Session` — A Session through the end of its Log: nothing of it is left to deliver or to show.

  A takeover may leave that end out. The Session goes on then, and its Log ends elsewhere, if
  it ends again.
  - `id` — The Session.
  - `end` — Where the entry stands that ended its Log.

Implements:

```rust
impl Clone for Handled
impl Debug for Handled
impl<'de> Deserialize<'de> for Handled
impl PartialEq for Handled
impl Serialize for Handled
```

## struct `HeaderPlacement`

`src/ports/runtime.rs`

```rust
pub struct HeaderPlacement {
    pub name: String,
    pub prefix: String,
}
```

A request header carrying a credential.

- `name` — Header name overwritten by the transport.
- `prefix` — Literal text before the secret value.

Implements:

```rust
impl Clone for HeaderPlacement
impl Serialize for HeaderPlacement
```

## struct `HeldUp`

`src/ports/store/lookup.rs`

```rust
pub struct HeldUp {
    pub inputs: usize,
    pub cause: HeldUpCause,
}
```

Inputs that wait on the node that accepted them, for the holder of their tree has not taken
them.

The node goes on trying.

- `inputs` — How many inputs wait.
- `cause` — Why the holder has not taken them.

Implements:

```rust
impl Clone for HeldUp
impl Debug for HeldUp
impl Eq for HeldUp
impl PartialEq for HeldUp
impl Serialize for HeldUp
```

## enum `HeldUpCause`

`src/ports/store/lookup.rs`

```rust
pub enum HeldUpCause {
    NotConnected,
    Unheard,
    Failed {
        reason: String,
    },
}
```

Why a node has not taken the inputs for a tree it holds.

- `NotConnected` — This node is not connected with it.
- `Unheard` — This node's copy of the tree has something the holder does not, which a takeover left out,
  and nothing the holder did has arrived here yet.

  Once it does, this node knows where the tree goes on and lets go of what it has beyond that.
  The holder then takes the inputs, together with what it is told of that.
- `Failed` — The first of the inputs did not get there though the two are connected.
  - `reason` — What failed, on either node.

Implements:

```rust
impl Clone for HeldUpCause
impl Debug for HeldUpCause
impl Eq for HeldUpCause
impl PartialEq for HeldUpCause
impl Serialize for HeldUpCause
```

## struct `Holder`

`src/ports/store/lookup.rs`

```rust
pub struct Holder {
    pub name: NodeName,
    pub removed: bool,
}
```

The other node that holds a tree.

- `name` — The node's name in the Space, or the one it had.
- `removed` — Whether the node was removed from the Space: then no member runs the tree.

Implements:

```rust
impl Clone for Holder
impl Debug for Holder
impl Display for Holder
impl Eq for Holder
impl PartialEq for Holder
impl Serialize for Holder
```

## struct `HolderAbsence`

`src/kernel/succession.rs`

```rust
pub struct HolderAbsence {
    pub holder: crate::AbsentNode,
    pub obstacle: Option<HoldObstacle>,
}
```

How the node that holds a tree is absent, and what keeps this one from going on with the tree.

Once the holder is gone, a node that sees something to do in the tree goes on with it.

- `holder` — The node that holds the tree.
- `obstacle` — What keeps this node from going on with the tree though there is something to do in it; none
  when nothing does, or there is nothing to do.

Implements:

```rust
impl Clone for HolderAbsence
impl Debug for HolderAbsence
impl Eq for HolderAbsence
impl PartialEq for HolderAbsence
impl Serialize for HolderAbsence
```

## enum `HolderChangeOutcome`

`src/ports/store/holder.rs`

```rust
pub enum HolderChangeOutcome {
    HoldEnded,
    RootArchived,
    Unchanged(RoamFailure),
}
```

What became of a tree that this node asked the control plane to give to another.

- `HoldEnded` — This node holds the tree no more: the other does, or one that took it over before.
- `RootArchived` — This node holds the tree as before, because its root was archived first.
- `Unchanged` — This node holds the tree as before, for this reason.

Implements:

```rust
impl Clone for HolderChangeOutcome
impl Debug for HolderChangeOutcome
impl Eq for HolderChangeOutcome
impl PartialEq for HolderChangeOutcome
```

## struct `HolderOutOfReach`

`src/kernel/takeover.rs`

```rust
pub struct HolderOutOfReach {
    pub holder: Holder,
    pub absence: Option<crate::AbsentNode>,
    pub roots: Vec<TakeoverCandidate>,
}
```

A node whose trees cannot come by themselves, with those that this node can take over from it.

- `holder` — The node.
- `absence` — How it is absent; none when it and this node are only not connected with each other.

  Once it is gone, a tree of it is taken over without the owner as soon as there is something
  to do in the tree.
- `roots` — The roots of the trees, by name, at least one.

Implements:

```rust
impl Clone for HolderOutOfReach
impl Debug for HolderOutOfReach
impl Eq for HolderOutOfReach
impl PartialEq for HolderOutOfReach
```

## struct `Inspection`

`src/inspect.rs`

```rust
pub struct Inspection {
    pub attempt: AttemptId,
    pub purpose: AttemptPurpose,
    pub composer: CodeRef,
    pub provider: CodeRef,
    pub settings: ProviderSettings,
    pub request: crate::ProviderRequest<Image>,
    pub plan: ContextPlan,
    pub result: Option<AttemptResult>,
}
```

An Attempt reconstructed exclusively from its recorded plan and Log prefix.

- `attempt` — Recorded Attempt identity.
- `purpose` — Reply or compaction.
- `composer` — Composer code which produced the frozen plan.
- `provider` — Provider code to which the recorded request was bound.
- `settings` — Recorded invocation parameters, excluding the credential itself.
- `request` — Exact canonical request at this Attempt's Log position.
- `plan` — Frozen plan, including each inline message's sources and all recorded omissions.
- `result` — Recorded settlement, absent while the Attempt is unsettled.

Implements:

```rust
impl Debug for Inspection
impl<'de> Deserialize<'de> for Inspection
impl Serialize for Inspection
```

## enum `IntentPart`

`src/registry/cause.rs`

```rust
pub enum IntentPart {
    Code {
        plugin: PluginName,
    },
    Settings {
        plugin: PluginName,
    },
    CodeOrSettings {
        plugin: PluginName,
    },
    Tool {
        name: String,
        plugins: Vec<PluginName>,
    },
    Name {
        name: PluginName,
    },
    Entry {
        entry: ConfigEntry,
    },
    Table {
        scope: Scope,
        table: String,
    },
    Factory {
        plugin: PluginName,
    },
    Secret {
        name: SecretName,
    },
    Plugin {
        plugin: PluginName,
    },
    ProfileInstructions {
        profile: ProfileName,
    },
}
```

The part of the owner's intent that a cause points to.

- `Code` — The source of a plugin.
  - `plugin` — Plugin whose code is at fault.
- `Settings` — The `[plugin.<name>]` table of a plugin.
  - `plugin` — Plugin whose settings are at fault.
- `CodeOrSettings` — The source of a plugin or its settings: the two decide its tools together.
  - `plugin` — Plugin whose code or settings are at fault.
- `Tool` — The source or the settings of plugins that export the same tool, which only one may.
  - `name` — The tool's name.
  - `plugins` — Every plugin that exports it, in name order.
- `Name` — A requested plugin name.
  - `name` — The name that cannot be used.
- `Entry` — A configuration entry that names a plugin, or what it asks of the plugin.
  - `entry` — The channel, endpoint or composer entry.
- `Table` — A top-level configuration table, including a name for named entries.
  - `scope` — Whose configuration it is in.
  - `table` — Table such as `memory` or `endpoint.chat`.
- `Factory` — Code shipped with this host; registration cannot change it.
  - `plugin` — Plugin whose factory code is at fault.
- `Secret` — A secret, whose value only the owner sets; the intent holds its name alone.
  - `name` — The secret's name.
- `Plugin` — A plugin that cannot run; its own status says why.
  - `plugin` — The plugin that cannot run, by its current name.
- `ProfileInstructions` — The instructions file of a profile, `profiles/<profile>.md`.
  - `profile` — The profile the file is for.

Implements:

```rust
impl Clone for IntentPart
impl Debug for IntentPart
impl Eq for IntentPart
impl PartialEq for IntentPart
impl Serialize for IntentPart
```

## enum `IntroductionError`

`src/ports/remote.rs`

```rust
pub enum IntroductionError {
    NotConnected,
    NoAnswer,
}
```

Why a node did not introduce itself.

- `NotConnected` — This node is not connected with it, so it was not asked.
- `NoAnswer` — It was asked, and no answer came that this node reads.

Implements:

```rust
impl Clone for IntroductionError
impl Copy for IntroductionError
impl Debug for IntroductionError
impl Eq for IntroductionError
impl PartialEq for IntroductionError
```

## enum `InvalidSecretValue`

`src/ports/secrets.rs`

```rust
pub enum InvalidSecretValue {
    Empty,
    Nul,
}
```

Why text cannot be a secret's value.

- `Empty` — It is empty, so output could not be searched for it to redact it.
- `Nul` — It holds NUL, which no process can be given in a variable.

Implements:

```rust
impl Debug for InvalidSecretValue
impl Display for InvalidSecretValue
impl Error for InvalidSecretValue
```

## struct `Kernel`

`src/kernel.rs`

```rust
pub struct Kernel {
    /* private fields */
}
```

Single-node execution owner. Sessions serialize their own Log writes.

### `Kernel::store_attachment`

`src/image.rs`

```rust
pub async fn store_attachment(&self, name: String, bytes: &[u8]) -> Result<Attachment, StoreError>
```

Store an attachment as an image when its bytes are an image a model may be shown, or as a
file with `name` otherwise.

### `Kernel::inspect`

`src/inspect.rs`

```rust
pub async fn inspect(&self, session: SessionId, attempt: Option<AttemptId>) -> Result<Inspection, KernelError>
```

Inspect a specified Attempt, or the latest one, without composing or invoking a model.

### `Kernel::submit`

`src/kernel/input.rs`

```rust
pub async fn submit(&self, session: SessionId, event_id: EventId, text: String, attachments: Vec<Attachment>) -> Result<Accepted, KernelError>
```

Accept the owner's message for a Session; a repeated event ID is accepted once.

### `Kernel::backtrack`

`src/kernel/input.rs`

```rust
pub async fn backtrack(&self, session: SessionId, event_id: EventId, to: Option<LogPos>) -> Result<Accepted, KernelError>
```

Take the conversation back to a recorded position, or its start when `to` is absent.

Like `submit`, a repeated event ID is accepted once. Fails with `Backtrack` when the Log on
this node has no message and nothing of a Round there.

### `Kernel::set_working_dir`

`src/kernel/input.rs`

```rust
pub async fn set_working_dir(&self, session: SessionId, path: std::path::PathBuf) -> Result<WorkingDir, KernelError>
```

Point the Session at `path`, on the node that holds it, from its next Round, without
checking it.

It is a command into its Inbox, consumed at the next Round boundary, at once while the
Session is idle, and once it runs again if it has stopped.

### `Kernel::set_profile`

`src/kernel/input.rs`

```rust
pub async fn set_profile(&self, session: SessionId, profile: &ProfileName) -> Result<(), KernelError>
```

Select a profile from the Session's next Round: a command into its Inbox, accepted only
while the configuration defines the profile.

### `Kernel::roam`

`src/kernel/input.rs`

```rust
pub async fn roam(&self, session: &SessionRecord, node: &NodeName, event_id: EventId) -> Result<RoamRequested, KernelError>
```

Ask the root `session` to go to `node` with its whole tree, as the input `event_id`.

It is a command into its Inbox, whichever node holds the root: consumed at the next Round
boundary, and carried out once every Session of the tree has finished the Round it is in.
What came of it is in the root's Log. A repeated event ID is accepted once.

Fails with `NotARoot` for a child, with `NotFullNode` unless a full node has the name, and
with `SessionStopped` when the root is here and a failure stopped it.

### `Kernel::schedules`

`src/kernel/input.rs`

```rust
pub async fn schedules(&self, session: Option<SessionId>) -> Result<Vec<Scheduled>, KernelError>
```

The active schedules of every unarchived Session, or of one, in due order.

They are the effective view: an accepted cancel or reminder counts before its Session
consumes it.

### `Kernel::cancel_schedule`

`src/kernel/input.rs`

```rust
pub async fn cancel_schedule(&self, schedule: ScheduleId) -> Result<Option<SessionId>, KernelError>
```

Stop an active schedule: a command into the Inbox of the Session it belongs to.

The node that holds the Session writes no reminder once it has the command; the Session
records the cancel at its next Round boundary, at once while idle, and once it runs again if
it has stopped. Returns the Session, or none when no unarchived one has the schedule active
when the command would be written.

### `Kernel::status`

`src/kernel/input.rs`

```rust
pub async fn status(&self) -> Result<Status, KernelError>
```

Inspect live state without involving the model.

### `Kernel::accept`

`src/kernel/input.rs`

```rust
pub async fn accept(&self, events: &[Event], connection: Option<&ConnectionWrite>) -> Result<Vec<Accepted>, KernelError>
```

Accept inputs together with the connection progress that brought them.

An input for a Session another node holds is accepted as any other, and goes to that node
once this one is connected with it. An input that its Session refuses is not written, and
its result says why; the connection progress commits all the same. A Session here whose
actor stopped takes only the commands that hold once accepted, those acting on itself and a
halt, and fails anything else with `SessionStopped`. A Run going now is cancelled soon after
a backtrack or a halt reaches its actor, and stops at its next boundary; `Kernel::halted`
waits until a halt stopped every Session it reached.

### `Kernel::can_request_compaction`

`src/kernel/input.rs`

```rust
pub async fn can_request_compaction(&self, session: SessionId) -> Result<bool, KernelError>
```

Whether `session` can accept a compaction request now: a Run is under way, or its current
conversation has a complete Round to compact.

### `Kernel::session`

`src/kernel/lifecycle.rs`

```rust
pub async fn session(&self, id: SessionId) -> Result<SessionRecord, KernelError>
```

Read a recorded Session by its permanent identity, whether active or archived.

### `Kernel::find_session`

`src/kernel/lifecycle.rs`

```rust
pub async fn find_session(&self, selector: &str) -> Result<SessionRecord, KernelError>
```

Find the Session that has the ID `selector`, archived ones included, or that is unarchived
and has the name `selector`, whichever node holds it.

### `Kernel::open_session`

`src/kernel/lifecycle.rs`

```rust
pub async fn open_session(&self, selector: &str) -> Result<SessionRecord, KernelError>
```

Find the unarchived Session that `selector` names, whichever node holds it, and create it on
this node when it is a root's name that no root holds.

One that exists is only read: the control plane is needed to create a root, not to open it.

### `Kernel::find_conversation_root`

`src/kernel/lifecycle.rs`

```rust
pub async fn find_conversation_root(&self, account: &ChannelAccount, conversation: &str, replaces: Option<SessionId>) -> Result<Option<SessionRecord>, KernelError>
```

The unarchived root that a channel conversation has already, which
`Self::conversation_root` would give it; none when that would create one.

`replaces` is the Session the conversation went to before, if it had one.

### `Kernel::conversation_root`

`src/kernel/lifecycle.rs`

```rust
pub async fn conversation_root(&self, conversation: ConversationRoot) -> Result<SessionRecord, KernelError>
```

The root of a channel conversation, created when the conversation has none.

The request is identified by the conversation and the Session it takes over from. Sent
again, it is given the same root, so a connection that stopped after the root was created
and before it recorded it finds the root again. The roots given from one starting point
thus form a chain, which a later request walks to its unarchived end, or past its archived
end to a new root.

A conversation the protocol forgot starts again from no Session and finds the end of that
chain; a root it got after the owner moved it to another Session is not on it.

Fails with `UnknownProfile` when the registered configuration has no such profile now. A
registration that removes the profile while the root is being created fails the root's next
Round instead.

### `Kernel::cancel`

`src/kernel/lifecycle.rs`

```rust
pub async fn cancel(&self, session: SessionId) -> Result<Cancellation, KernelError>
```

Cancel the Run that an unarchived Session is executing now, wherever it is held; the Run
ends once its work has settled.

Only the node that holds the Session knows of the Run, so this node asks it when that is
another. Fails with `Archived` when the Session is archived, and with `SessionStopped` when a
failure stopped it.

### `Kernel::halt`

`src/kernel/lifecycle.rs`

```rust
pub async fn halt(&self, session: SessionId) -> Result<Place<Halted>, KernelError>
```

Halt an unarchived subtree for the owner, wherever it is held, and wait as
`Kernel::halted` does.

Fails with `Archived` when `session` is archived.

### `Kernel::halted`

`src/kernel/lifecycle.rs`

```rust
pub async fn halted(&self, halt: &Event) -> Result<Place<Halted>, KernelError>
```

What came of `halt`, which the Session at the top of a subtree was given on this node.

Of a tree this node holds, this waits until each Session of the subtree has taken the halt
or its actor has ended, but no longer than this node may write to the tree. Of one another
node holds, it returns at once: the halt goes to that node as any input does, and stops the
subtree there.

### `Kernel::archive`

`src/kernel/lifecycle.rs`

```rust
pub async fn archive(&self, selector: &str) -> Result<Place<Halted>, KernelError>
```

Archive the Session `selector` names with its subtree: a root wherever it is held, and a
child this node holds.

Of a tree this node holds, this waits until the actors of the subtree have ended. Of a root
another node holds, it returns once the archive is recorded: that node halts the tree as it
applies the archive. A child whose root is leaving for another node is archived once it is
known where the tree is.

Fails with `Archived` when the Session is archived already, and with `ChildHeldElsewhere`
when it is a child that another node holds.

### `Kernel::session_overview`

`src/kernel/overview.rs`

```rust
pub async fn session_overview(&self, id: SessionId) -> Result<SessionOverview, KernelError>
```

The owner's view of one Session.

### `Kernel::introduction`

`src/kernel/serving.rs`

```rust
pub fn introduction(&self) -> Introduction
```

What a Session on another node is told of this one before its calls run here: the node as it
is now and as it is registered, which a draft in the home is not.

### `Kernel::serve_cancel`

`src/kernel/serving.rs`

```rust
pub async fn serve_cancel(&self, session: SessionId) -> Result<Option<CancelAnswer>, KernelError>
```

Cancel the Run that `session` is executing here now, for the owner at another node.

None when this node does not hold the Session any more; it asks no other.

### `Kernel::serve_call`

`src/kernel/serving.rs`

```rust
pub async fn serve_call(&self, call: RemoteCall, cancel: CancellationToken) -> Result<Result<StoredOutcome, Refusal>, KernelError>
```

Run `call`, which a Session on another node proposed, as if that Session were here.

It works in this node's default working directory, with its home and the variables it has
registered now. Once `cancel` is cancelled no tool begins, and one that has begun
ends soon. Returns once the tool has ended; what its outcome names is in this node's store
then.

### `Kernel::hold_obstacle`

`src/kernel/succession.rs`

```rust
pub async fn hold_obstacle(&self, root: SessionId, profiles: Option<BTreeMap<ProfileName, SessionName>>) -> Result<Option<HoldObstacle>, KernelError>
```

What keeps this node from going on with the tree of `root` now; none when nothing does.

`profiles` are those the tree uses, each with a Session that does, as a node that has more
of it says; none reads them from what is here. A node is asked this before a tree goes to
it, and asks itself before it takes one over without the owner.

### `Kernel::holder_absence`

`src/kernel/succession.rs`

```rust
pub async fn holder_absence(&self, session: &SessionRecord) -> Result<Option<HolderAbsence>, KernelError>
```

How the node that holds `session` is absent; none while it is there, as far as this node can
tell, or is this node, and none for an archived Session.

### `Kernel::takeover_candidates`

`src/kernel/takeover.rs`

```rust
pub async fn takeover_candidates(&self) -> Result<Vec<HolderOutOfReach>, KernelError>
```

The unarchived roots whose trees this node can take over, under the nodes that hold them,
which are in the order of their names.

Its copies first take whatever more of those trees the connected nodes have, as they do
before a takeover, so each tells where its tree would go on from. Whether the control plane
decides a command of this node now, which every takeover takes, is not asked.

### `Kernel::take_over`

`src/kernel/takeover.rs`

```rust
pub async fn take_over(&self, command: CommandId, selector: &str) -> Result<(SessionRef, Takeover), KernelError>
```

Take over the tree of the root `selector` names, as the owner asks; returns the root with
what came of that.

This node's copy first takes whatever more of the tree the connected nodes have. The tree
goes on from where the copy ends. Whatever the node that held it did after that is left out,
and that node tells the root of it once it is back.

Whether the tree can go on here is not asked: a Session whose profile has no reply model
here says so in its next Round.

`command` identifies the request, for the owner agrees to end one hold of the tree and no
other. Sent again, by this node or another, it ends none, and the answer is where the tree
is by then.

Fails with `NotARoot` for a child, with `Archived` when the root is, with `HolderConnected`
when the tree can come by itself, and with `TakenElsewhere` when another change of its
holder came first.

### `Kernel::start`

```rust
pub async fn start(deps: KernelDeps) -> Result<Self, KernelError>
```

Bind capabilities, and start the actor of every Session that needs one here: this node holds
it, and its Log has not ended.

### `Kernel::reply_destination`

```rust
pub async fn reply_destination(&self, session: SessionId, through: LogPos) -> Result<Option<ReplyDestination>, KernelError>
```

Where the replies of `session` go after the entry at `through`, by its Log as it is now;
none when no input before that asked for a reply.

Whoever remembers a destination reads it anew where the Session was taken over: an input
that chose it may have been left out.

### `Kernel::consumed_message`

```rust
pub async fn consumed_message(&self, account: &ChannelAccount, conversation: &str, message: &str) -> Result<Vec<ConsumedMessage>, KernelError>
```

Find where the message with this protocol ID, from this conversation of `account`, became a
Session's input.

It is one place, unless nodes that were apart each gave the message to a Session. Commands
recorded as inputs, such as backtracks, never match.

### `Kernel::subscribe`

```rust
pub async fn subscribe(&self, session: SessionId) -> Result<LogReader, KernelError>
```

Read what a Session commits from now on, until its Log ends.

The Log of an archived Session that has taken its halt has ended, so there is nothing more
to read of it. One that a failure stopped is read like any other.

### `Kernel::log_changes`

```rust
pub fn log_changes(&self) -> SessionChanges
```

The Sessions whose Log gets entries from now on, for whoever reads the Logs of several.

### `Kernel::set_safe_mode`

```rust
pub async fn set_safe_mode(&self, enabled: bool) -> Result<(), KernelError>
```

Change the policy observed at the next Round boundary.

### `Kernel::sessions`

```rust
pub async fn sessions(&self) -> Result<Vec<SessionStatus>, KernelError>
```

Every Session this node knows, archived ones included, in name order: those it holds, and
its copies of those that other nodes hold.

### `Kernel::log`

```rust
pub async fn log(&self, session: SessionId, after: Option<LogPos>) -> Result<Vec<Entry>, KernelError>
```

Read immutable facts in structural order.

### `Kernel::plan`

```rust
pub async fn plan(&self, hash: &ContentHash) -> Result<ContextPlan, KernelError>
```

The frozen plan an Attempt recorded at `hash`, including the tools it disclosed.

### `Kernel::registry`

```rust
pub fn registry(&self) -> &Arc<Registry>
```

Plugin commands share the registry used by completion and embedding callers.

### `Kernel::shutdown`

```rust
pub async fn shutdown(&self) -> Result<(), KernelError>
```

Signal cancellation and wait for every owner to stop.

### `Kernel::outgoing_file`

`src/outgoing.rs`

```rust
pub async fn outgoing_file(&self, file: &File) -> Result<FileData, KernelError>
```

Resolve the recorded attachment before a channel starts its delivery.

Implements:

```rust
impl Drop for Kernel
```

## struct `KernelDeps`

`src/kernel.rs`

```rust
pub struct KernelDeps {
    pub store: std::sync::Arc<dyn Store>,
    pub registry: std::sync::Arc<Registry>,
    pub home: Home,
    pub machine: Machine,
    pub memories: std::sync::Arc<dyn ContextSource>,
    pub tools: Vec<std::sync::Arc<dyn Tool>>,
    pub remote_nodes: std::sync::Arc<dyn RemoteNodes>,
    pub clock: std::sync::Arc<dyn Clock>,
}
```

Ports assembled once by the application; no service locator is involved.

- `store` — Durable authority.
- `registry` — Sole owner of plugin generations and published exports.
- `home` — This node's Enco home.
- `machine` — The machine this node runs on.
- `memories` — The memories offered once per Round.
- `tools` — Host capabilities exposed through the ordinary Tool port.
- `remote_nodes` — The Space's other nodes, as calls from here reach them.
- `clock` — Clock supplied by the host or tests.

## enum `KernelError`

`src/kernel.rs`

```rust
pub enum KernelError {
    Store(StoreError),
    Control(ControlError),
    Schedule(ScheduleError),
    Config(String),
    ShuttingDown,
    TaskFailed(String),
    SessionStopped(SessionId, String),
    UnknownAttempt(SessionId, String),
    InvalidPlan {
        attempt: AttemptId,
        reason: String,
    },
    UnknownSession(SessionId),
    SessionGone(SessionId),
    Lookup(SessionLookupError),
    UnknownProfile(ProfileName),
    InvalidWorkingDir(InvalidWorkingDir),
    NotFullNode {
        node: NodeName,
        why: NotFullNode,
        full_nodes: Vec<NodeName>,
    },
    Backtrack {
        session: SessionId,
        to: LogPos,
    },
}
```

Public command failure; Round failures are recorded in the Log instead.

- `Store` — A durable operation failed.
- `Control` — This node has no decision of the control plane on a command.
- `Schedule` — Schedules could not be read back into occurrences.
- `Config` — Invalid composition-root input.
- `ShuttingDown` — New owners cannot be registered after shutdown starts.
- `TaskFailed` — An owner task exited without completing its normal shutdown path.
- `SessionStopped` — The actor stopped after an owner could not commit its state.
- `UnknownAttempt` — The requested Session has no matching recorded Attempt.
- `InvalidPlan` — A persisted plan cannot be decoded or resolved against its recorded history.
  - `attempt` — Attempt which references the invalid plan.
  - `reason` — Decoding or resolution failure.
- `UnknownSession` — No such Session is registered.
- `SessionGone` — This node had the Session and has it no more.
- `Lookup` — A name or ID did not resolve to a Session to act on.
- `UnknownProfile` — The requested profile is absent from the node configuration.
- `InvalidWorkingDir` — The requested working directory is not an absolute UTF-8 path.
- `NotFullNode` — A root was to go to a node where no Session works.
  - `node` — The name given.
  - `why` — Why no Session works there.
  - `full_nodes` — The nodes where Sessions work, by name.
- `Backtrack` — There is nothing to go back to where a backtrack points.
  - `session` — The Session the owner addressed.
  - `to` — The position the owner pointed at.

Implements:

```rust
impl Debug for KernelError
impl Display for KernelError
impl Error for KernelError
impl From<ControlError> for KernelError
impl From<InvalidWorkingDir> for KernelError
impl From<ScheduleError> for KernelError
impl From<SessionArchived> for KernelError
impl From<SessionLookupError> for KernelError
impl From<StoreError> for KernelError
impl From<SubmitError> for KernelError
```

## struct `KernelSettings`

`src/settings.rs`

```rust
pub struct KernelSettings {
    pub timezone: enco_core::Tz,
    pub max_rounds_per_run: std::num::NonZeroU32,
    pub max_depth: u32,
    pub max_concurrent_children: std::num::NonZeroUsize,
    pub profiles: std::collections::BTreeMap<enco_core::ProfileName, crate::Profile>,
    pub environment: crate::Environment,
    /* private fields */
}
```

Parsed kernel tables, sampled by each consumer at its own boundary.

- `timezone` — Owner's civil timezone.
- `max_rounds_per_run` — Maximum number of Rounds in one Run, read at each Round boundary, so a change also applies to
  the Runs going on.
- `max_depth` — Maximum delegation depth; roots are depth zero.
- `max_concurrent_children` — Node-wide limit for concurrently running child Sessions.
- `profiles` — Named Session policies, including `default`.
- `environment` — The Space's `[env]`: the variables every node's processes get, unless the node's own
  configuration sets them otherwise.

### `KernelSettings::TABLES`

```rust
const TABLES: [crate::ConfigTable; 5] = _;
```

Table ownership used by the registry's declaration evaluation.

### `KernelSettings::from_document`

```rust
pub fn from_document(document: &Value, factory_composer: &PluginName) -> Result<Self, SettingsError>
```

Parse and validate only the kernel-owned tables.

A profile that names no composer uses `factory_composer` with empty options.

### `KernelSettings::endpoint`

```rust
pub fn endpoint(&self, name: &str, table: &str) -> Result<&EndpointSpec, SettingsError>
```

Resolve a model service and attribute lookup failures to its user's table.

### `KernelSettings::affinities`

```rust
pub fn affinities(&self) -> Vec<Affinity>
```

The `nodes` of each endpoint that writes them, attributed to the endpoint's table.

### `KernelSettings::uses`

```rust
pub fn uses(&self) -> Vec<Use>
```

Project each profile's requirements from its parsed endpoints.

Implements:

```rust
impl Clone for KernelSettings
```

## struct `KnownSession`

`src/ports/store/lookup.rs`

```rust
pub struct KnownSession {
    pub session: SessionRecord,
    pub elsewhere: Option<Elsewhere>,
}
```

A Session a node knows: one it holds, or its copy of one that another node holds.

- `session` — The Session in its effective view.
- `elsewhere` — Where it is when another node holds it; none when this node does.

Implements:

```rust
impl Clone for KnownSession
impl Debug for KnownSession
impl PartialEq for KnownSession
```

## struct `Label`

`src/ports/decision.rs`

```rust
pub struct Label {
    pub name: String,
    pub description: Option<String>,
}
```

An option or score level. Names are unique within a question.

- `name` — Option name or score-level name.
- `description` — Optional rubric explaining when the label applies.

Implements:

```rust
impl Clone for Label
impl Debug for Label
```

## struct `LastRequest`

`src/kernel/overview.rs`

```rust
pub struct LastRequest {
    pub model: String,
    pub usage: Usage,
    pub compacted_since: bool,
}
```

The latest completed reply request in a conversation, as the service reported it.

- `model` — The model that served it.
- `usage` — The token usage the service reported.
- `compacted_since` — Whether a compaction was recorded after it, so its size no longer describes the
  conversation.

Implements:

```rust
impl Clone for LastRequest
impl Debug for LastRequest
```

## struct `ListedSecret`

`src/ports/secrets.rs`

```rust
pub struct ListedSecret {
    pub name: enco_core::SecretName,
    pub scope: enco_core::Scope,
    pub version: u64,
    pub members: std::collections::BTreeSet<enco_core::NodeName>,
    pub state: SecretState,
}
```

One record that holds a value, as a node's owner sees it: never the value.

- `name` — The secret's name.
- `scope` — Where it is kept.
- `version` — How often the name was set or removed there.
- `members` — The members that can open it, in name order.
- `state` — How it stands on this node.

Implements:

```rust
impl Clone for ListedSecret
impl Debug for ListedSecret
impl Eq for ListedSecret
impl PartialEq for ListedSecret
impl Serialize for ListedSecret
```

## enum `LoadError`

`src/ports/runtime.rs`

```rust
pub enum LoadError {
    Component(String),
    Settings(String),
    Plugin(enco_core::Failure),
}
```

Why a component cannot be loaded, attributed to its code or to the settings it was given.

- `Component` — This host cannot compile, link or instantiate the component, or its declarations are invalid.
- `Settings` — The settings cannot be used with this component.
- `Plugin` — The component reported a failure while describing itself or its tools.

Implements:

```rust
impl Clone for LoadError
impl Debug for LoadError
impl Display for LoadError
impl Error for LoadError
impl Serialize for LoadError
```

## struct `Loaded`

`src/ports/runtime.rs`

```rust
pub struct Loaded {
    pub summary: String,
    pub config_schema: serde_json::Value,
    pub credentials: Vec<Credential>,
    pub channel_origins: Vec<String>,
    pub secrets: std::collections::BTreeSet<enco_core::SecretName>,
    pub lifecycle: std::sync::Arc<dyn Lifecycle>,
    pub composer: Option<LoadedComposer>,
    pub channel: Option<std::sync::Arc<dyn Channel>>,
    pub completion: Option<std::sync::Arc<dyn Provider>>,
    pub embedding: Option<std::sync::Arc<dyn Embedding>>,
    pub decision: Option<std::sync::Arc<dyn Decision>>,
    pub tools: Option<LoadedTools>,
}
```

Exports returned by loading a component. Each invocation owns its own runtime state.

- `summary` — Adapter-provided description, not a plugin identity.
- `config_schema` — Plugin-owned configuration documentation, retained with the loaded code.
- `credentials` — Credential declarations used by transport, wiring and generated documentation.
- `channel_origins` — Additional network origins declared by the channel mapper, fixed with its code.
- `secrets` — The secrets every call of this code reads: those its settings map its fixed credentials
  to.

  The code runs on a node only while each of them is open there.
- `lifecycle` — Self-check required before a deployment is admitted.
- `composer` — Context policy and its profile options, fixed with the loaded code.
- `channel` — Messaging protocol mapper when supplied by the component.
- `completion` — Completion interface when supplied by the component.
- `embedding` — Embedding interface when supplied by the component.
- `decision` — Decision interface when supplied by the component.
- `tools` — Declared tool definitions and their common invocation interface.

Implements:

```rust
impl Clone for Loaded
```

## struct `LoadedComposer`

`src/ports/runtime.rs`

```rust
pub struct LoadedComposer {
    pub schema: enco_core::InputSchema,
    pub adapter: std::sync::Arc<dyn Composer>,
}
```

A composer's option declaration and invocation, loaded from the same content.

- `schema` — Profile options accepted by this code.
- `adapter` — Writes requests from the host's fixed facts.

Implements:

```rust
impl Clone for LoadedComposer
```

## struct `LoadedTools`

`src/ports/runtime.rs`

```rust
pub struct LoadedTools {
    pub specs: Vec<enco_core::ToolSpec>,
    pub adapter: std::sync::Arc<dyn Tools>,
}
```

Tool declarations are evaluated once with the code's accepted configuration.

- `specs` — Model-facing definitions fixed with this code.
- `adapter` — Executes a tool with the definition supplied by its caller.

Implements:

```rust
impl Clone for LoadedTools
```

## struct `LocalCode`

`src/registry/intent.rs`

```rust
pub struct LocalCode {
    pub reference: PluginActivation,
    pub health: Option<Health>,
}
```

The code a selection runs on this node.

- `reference` — The reference following the selection writes here, on this host's factory code when the
  selection follows the host.
- `health` — Its health; absent when it was never tried here, and for factory code run as itself, which
  is never on trial.

Implements:

```rust
impl Clone for LocalCode
impl Serialize for LocalCode
```

## enum `Location`

`src/ports/runtime.rs`

```rust
pub enum Location {
    Header(HeaderPlacement),
    Path(Vec<String>),
    Frame(String),
}
```

Where transport alone writes a credential value.

- `Header` — One header populated with a prefix and the secret.
- `Path` — Insert immediately after the matching request-path prefix.
- `Frame` — Replace null at this JSON pointer in an outbound socket frame.

Implements:

```rust
impl Clone for Location
impl Serialize for Location
```

## struct `LogReader`

`src/log_reader.rs`

```rust
pub struct LogReader {
    /* private fields */
}
```

A reader of one Session's Log, which gives each entry once, in order, as it is committed.

It reads from the store at its own position, so it misses nothing however far it falls behind.
Only what a takeover left out and a second one brings back may stand before that position, and
the reader does not go back for it.

### `LogReader::next`

```rust
pub async fn next(&mut self) -> Result<Option<Entry>, KernelError>
```

The next entry, once it is committed; none once the Log has ended.

Fails with `KernelError::SessionGone` once this node has the Session no more.

Dropping the future before it resolves loses no entry: the next call gives it.

## struct `LostContact`

`src/ports/store/contact.rs`

```rust
pub struct LostContact {
    pub since: DateTime<Utc>,
    pub until: DateTime<Utc>,
    pub trees_wait: bool,
}
```

Since when a node is out of contact, and what becomes of what it holds.

- `since` — Since when, by its own clock.
- `until` — Until when it goes on with the trees it holds, unless contact is back by then.
- `trees_wait` — Whether that time has come: nothing is written to those trees any more, which wait until
  contact is back or another node takes them over.

Implements:

```rust
impl Clone for LostContact
impl Copy for LostContact
impl Debug for LostContact
impl<'de> Deserialize<'de> for LostContact
impl Eq for LostContact
impl Hash for LostContact
impl PartialEq for LostContact
impl Serialize for LostContact
```

## struct `MisnamedNode`

`src/registry/status.rs`

```rust
pub struct MisnamedNode {
    pub name: NodeName,
    pub why: crate::NotFullNode,
}
```

A name in the `nodes` of an entry that is no full node's.

- `name` — What the entry calls a node by.
- `why` — Why the entry is in effect on no node by it.

Implements:

```rust
impl Clone for MisnamedNode
impl Debug for MisnamedNode
impl Eq for MisnamedNode
impl PartialEq for MisnamedNode
impl Serialize for MisnamedNode
```

## struct `MisnamedNodes`

`src/registry/status.rs`

```rust
pub struct MisnamedNodes {
    pub table: String,
    pub nodes: Vec<MisnamedNode>,
}
```

An entry of the configuration whose `nodes` name what is no full node of the Space: the entry is
in effect on none of them.

Once the configuration is registered, each was a full node then and was removed since.

- `table` — The entry's table, such as `endpoint.local` or `channel.telegram`.
- `nodes` — The names that are no full node's, in the entry's order.

Implements:

```rust
impl Clone for MisnamedNodes
impl Debug for MisnamedNodes
impl Eq for MisnamedNodes
impl PartialEq for MisnamedNodes
impl Serialize for MisnamedNodes
```

## enum `Missing`

`src/ports/store/control.rs`

```rust
pub enum Missing {
    NotConnected,
    SpaceVersion {
        ours: u32,
        theirs: u32,
    },
    Stopped {
        reason: String,
    },
}
```

Why a node cannot count on another one to decide a command.

- `NotConnected` — The two are not connected.
- `SpaceVersion` — The two speak different Space versions, and such nodes do not connect.
  - `ours` — The version this node speaks.
  - `theirs` — The version the other one speaks.
- `Stopped` — The other one answered that its replica of the control plane has stopped, until its host
  restarts.
  - `reason` — Why it stopped.

Implements:

```rust
impl Clone for Missing
impl Debug for Missing
impl Eq for Missing
impl PartialEq for Missing
impl Serialize for Missing
```

## struct `MissingNode`

`src/ports/store/control.rs`

```rust
pub struct MissingNode {
    pub node: NodeName,
    pub why: Missing,
}
```

A node that it takes to decide a command, and that this node cannot count on now.

- `node` — The node's name.
- `why` — Why this node cannot count on it; in JSON its fields sit beside the name.

Implements:

```rust
impl Clone for MissingNode
impl Debug for MissingNode
impl Eq for MissingNode
impl PartialEq for MissingNode
impl Serialize for MissingNode
```

## enum `Need`

`src/registry.rs`

```rust
pub enum Need {
    Completion {
        tools: bool,
        max_output_tokens: std::num::NonZeroU32,
        accepts: std::collections::BTreeSet<Modality>,
    },
    Embedding {
        dimensions: std::num::NonZeroUsize,
    },
    Decision,
}
```

A use's interface and behavior requirements, shared by wiring checks and real probes.

- `Completion` — A completion endpoint, optionally with tool definitions.
  - `tools` — Whether normal requests include tools.
  - `max_output_tokens` — Output budget that normal requests declare.
  - `accepts` — Non-text inputs used by these completion calls.
- `Embedding` — Embeddings of the configured width.
  - `dimensions` — Expected vector width.
- `Decision` — Typed judgments for host policies.

Implements:

```rust
impl Clone for Need
impl Eq for Need
impl PartialEq for Need
```

## struct `NewRoot`

`src/ports/store.rs`

```rust
pub struct NewRoot {
    pub id: SessionId,
    pub name: SessionName,
    pub profile: ProfileName,
    pub created_at: DateTime<Utc>,
}
```

A root Session to list in the root directory, the authority over root names.

- `id` — The identity the root has if this request lists it.
- `name` — Requested root name, one segment.
- `profile` — Registered profile the Session starts with.
- `created_at` — Creation time for display.

Implements:

```rust
impl Clone for NewRoot
```

## enum `NoReplyModel`

`src/kernel/overview.rs`

```rust
pub enum NoReplyModel {
    UnknownProfile,
    Elsewhere,
}
```

Why a Session has no reply model on this node; its next Round fails for the same reason.

- `UnknownProfile` — Its profile is not in the running configuration.
- `Elsewhere` — The owner limits every reply model of its profile to other nodes.

Implements:

```rust
impl Clone for NoReplyModel
impl Copy for NoReplyModel
impl Debug for NoReplyModel
impl Eq for NoReplyModel
impl PartialEq for NoReplyModel
```

## struct `NodeRegistered`

`src/registry/node.rs`

```rust
pub struct NodeRegistered {
    pub registration: NodeRegistrationRef,
    pub initiator: Initiator,
    pub changes: Vec<UnitChange>,
    pub unpublished: Option<String>,
}
```

A committed registration of this node's own intent.

- `registration` — The registration, as it is named.
- `initiator` — Caller responsible for the change.
- `changes` — The same typed description registration history returns.
- `unpublished` — Why this node does not run with the registration yet, when what it then runs could not
  be published.

  The registration stands: every view published later holds it, and so does the one a
  restart builds.

Implements:

```rust
impl Debug for NodeRegistered
impl Serialize for NodeRegistered
```

## struct `NodeRegistrationRequest`

`src/registry/node.rs`

```rust
pub struct NodeRegistrationRequest {
    pub initiator: Initiator,
    pub base: Option<NodeRegistrationRef>,
    pub configuration: Option<FileChange<Configuration>>,
    pub readme: Option<FileChange<RegisteredText>>,
}
```

One intentional change to this node's own intent; its parts are accepted or rejected
together.

- `initiator` — Caller responsible for this change.
- `base` — The node's latest own registration when the request was prepared; none before its first.
- `configuration` — What to do to `node/config.toml`; none leaves it as registered.
- `readme` — What to do to `node/README.md`; none leaves it as registered.

## struct `NodeSettings`

`src/settings.rs`

```rust
pub struct NodeSettings {
    pub environment: crate::Environment,
}
```

The tables of a node's own configuration, `node/config.toml`: those that concern the node
alone.

- `environment` — The node's own `[env]`, laid over the Space's.

### `NodeSettings::TABLES`

```rust
const TABLES: [crate::ConfigTable; 1] = _;
```

The tables a node's own configuration may hold.

### `NodeSettings::from_document`

```rust
pub fn from_document(document: &Value) -> Result<Self, SettingsError>
```

Parse a node's own configuration.

Any other table is refused, and the error says where a table every node runs with
belongs.

### `NodeSettings::environment`

```rust
pub fn environment(&self, shared: &Environment) -> Environment
```

The variables in effect on the node while the Space's configuration registers `shared`:
a variable both register is set as the node's own sets it.

Implements:

```rust
impl Clone for NodeSettings
impl Debug for NodeSettings
impl Default for NodeSettings
impl Eq for NodeSettings
impl PartialEq for NodeSettings
```

## struct `NodeState`

`src/ports/store/registry.rs`

```rust
pub struct NodeState {
    pub plugins: std::collections::BTreeMap<PluginId, PluginRecord>,
    pub health: std::collections::BTreeMap<GenerationCode, Health>,
    pub configuration: Option<RegistrationId>,
    pub replaced: std::collections::BTreeMap<RegistrationId, Replaced>,
}
```

This node's references and observations; another node keeps its own.

- `plugins` — Each plugin's name, current code and rollback target on this node.
- `health` — Each generation's trial, health or failure on this node, with the code it ran.
- `configuration` — Registration of the configuration that runs, absent only before initial registration.
- `replaced` — What each follow replaced on this node, by the registration it followed through, read
  by the owner's rollback.

  Every follow has an entry, so the last key is the registration this node has followed
  through, and the one before a key is where that follow started.

Implements:

```rust
impl Clone for NodeState
impl Default for NodeState
```

## enum `NotFullNode`

`src/nodes.rs`

```rust
pub enum NotFullNode {
    Unknown,
    Witness,
}
```

Why a name is no full node's, so that no work can go to a node by it.

- `Unknown` — The Space has no node called so.
- `Witness` — The node is a witness, which only votes.

Implements:

```rust
impl Clone for NotFullNode
impl Copy for NotFullNode
impl Debug for NotFullNode
impl Eq for NotFullNode
impl PartialEq for NotFullNode
impl Serialize for NotFullNode
```

## struct `NotSent`

`src/ports/channel.rs`

```rust
pub struct NotSent;
```

A request that was not sent, for this node may not speak for the account any more.

Implements:

```rust
impl Clone for NotSent
impl Copy for NotSent
impl Debug for NotSent
impl Display for NotSent
impl Eq for NotSent
impl Error for NotSent
impl From<NotSent> for ChannelCallError
impl PartialEq for NotSent
```

## enum `NotTaken`

`src/ports/store/error.rs`

```rust
pub enum NotTaken {
    Failed {
        reason: String,
    },
    Lacking,
}
```

Why a member took nothing of a command it was handed to record.

Its text speaks of that member, so whoever shows it names the member first.

- `Failed` — A fault of its store kept it from taking the command.
  - `reason` — The fault, as that member gives it.
- `Lacking` — It went on lacking content the command names until the handoff ended.

Implements:

```rust
impl Clone for NotTaken
impl Debug for NotTaken
impl Display for NotTaken
impl Eq for NotTaken
impl Error for NotTaken
impl PartialEq for NotTaken
```

## struct `OfferedMemories`

`src/ports/context.rs`

```rust
pub struct OfferedMemories {
    pub memories: Vec<Memory>,
    pub omitted: Vec<Omission>,
}
```

The memories offered for one Round, and what could not be offered.

- `memories` — Pinned memories first, then those recalled for the latest input, most relevant first.
- `omitted` — Degraded or skipped recall, with reasons the plan records.

Implements:

```rust
impl Clone for OfferedMemories
impl Debug for OfferedMemories
impl Default for OfferedMemories
```

## struct `OpenSecret`

`src/ports/secrets.rs`

```rust
pub struct OpenSecret {
    pub value: SecretValue,
    pub version: SecretVersion,
}
```

One secret as a node opened it.

- `value` — What transport and child processes are given.
- `version` — Which of the name's values this is.

Implements:

```rust
impl Debug for OpenSecret
```

## struct `OpenSecrets`

`src/ports/secrets.rs`

```rust
pub struct OpenSecrets {
    /* private fields */
}
```

What a secrets store publishes: the secrets a node can open, and every record that holds a
value, as it stood on the node then.

Both parts are built by `OpenSecrets::keep` alone, so a name is open exactly when one of its
rows is `SecretState::Open`.

### `OpenSecrets::get`

```rust
pub fn get(&self, name: &SecretName) -> Option<&OpenSecret>
```

The secret `name` resolves to on this node; none when no record of the name opened here.

### `OpenSecrets::listed`

```rust
pub fn listed(&self) -> &[ListedSecret]
```

Every record that holds a value, in the order kept; never a value.

### `OpenSecrets::keep`

```rust
pub fn keep(&mut self, name: SecretName, version: SecretVersion, members: BTreeSet<NodeName>, opened: Option<Result<SecretValue, String>>)
```

Add a record that holds a value.

`opened` is none when this node does not use the record: it is not sealed to this node, or
this node's own secret has the name. Otherwise it is what opening it with this node's key
gave: the value, or why it did not open.

Implements:

```rust
impl Debug for OpenSecrets
impl Default for OpenSecrets
impl FromIterator<(SecretName, OpenSecret)> for OpenSecrets
```

## struct `OtherNode`

`src/ports/composer.rs`

```rust
pub struct OtherNode {
    pub node: NodeRef,
    pub uptime: Uptime,
}
```

Another full node of the Space, which a Session here can go to or have its calls run on.

- `node` — Which node it is.
- `uptime` — Whether its machine is there all the time.

Implements:

```rust
impl Clone for OtherNode
impl Debug for OtherNode
impl Eq for OtherNode
impl PartialEq for OtherNode
```

## struct `Overflowed`

`src/ports/composer.rs`

```rust
pub struct Overflowed {
    pub plan: ContextPlan,
    pub overflow: Overflow,
}
```

A plan its target turned away as too large, and what the service said about it.

- `plan` — The plan as recorded with the turned-away Attempt.
- `overflow` — The service's refusal.

Implements:

```rust
impl Clone for Overflowed
```

## struct `OwnerContext`

`src/ports/composer.rs`

```rust
pub struct OwnerContext {
    pub node: NodeDescription,
    pub other_nodes: Vec<OtherNode>,
    pub instructions: Option<RegisteredText>,
    pub memories: Vec<Memory>,
}
```

What only a Session with the owner's context is told.

In safe mode it holds the node alone, without its README.

- `node` — The node running this Round, as it was when the Round began.
- `other_nodes` — The Space's other nodes, which this Session can go to or have its calls run on; empty
  unless it has a tool for either.
- `instructions` — The registered owner instructions; absent when none are registered.
- `memories` — Pinned memories first, then those recalled for the latest input, most relevant first.

Implements:

```rust
impl Clone for OwnerContext
```

## struct `PassedOver`

`src/ports/composer.rs`

```rust
pub struct PassedOver {
    pub endpoint: String,
    pub failure: Failure,
}
```

A candidate passed over for a later one: it cannot be used now, or failed in this Run.

- `endpoint` — Configured name, for diagnostics rather than combination identity.
- `failure` — Current unavailability or the last recorded failure of this combination.

Implements:

```rust
impl Clone for PassedOver
```

## enum `Place`

`src/ports/store/lookup.rs`

```rust
pub enum Place<T> {
    Here(T),
    Elsewhere(Elsewhere),
}
```

Where a Session is, with the `T` that only the node that holds it can tell; it serializes as
what it contains.

- `Here` — This node holds the Session.
- `Elsewhere` — Another node holds it, and this node keeps a copy.

Implements:

```rust
impl<T: Clone> Clone for Place<T>
impl<T: Debug> Debug for Place<T>
impl<T: Eq> Eq for Place<T>
impl<T: PartialEq> PartialEq for Place<T>
impl<T> Serialize for Place<T> where T: Serialize
```

## struct `Placement`

`src/ports/runtime.rs`

```rust
pub struct Placement {
    pub origin: Option<String>,
    pub location: Location,
}
```

One credential recipient and the location populated for that recipient.

- `origin` — Fixed origin, with optional subdomain wildcard, or the service selected by the caller.
- `location` — Request or frame position written by the transport.

Implements:

```rust
impl Clone for Placement
impl Serialize for Placement
```

## struct `PlanWrite`

`src/ports/store.rs`

```rust
pub struct PlanWrite {
    /* private fields */
}
```

An immutable request plan whose complete content address is computed once before committing.

### `PlanWrite::new`

```rust
pub fn new(plan: ContextPlan) -> Result<Self, StoreError>
```

Prepare a plan for atomic acceptance with its Attempt, without changing storage.

### `PlanWrite::hash`

```rust
pub fn hash(&self) -> ContentHash
```

The address of the complete plan, independent of its storage representation.

### `PlanWrite::plan`

```rust
pub fn plan(&self) -> &ContextPlan
```

The exact content accepted with the Attempt and shared with the request sender.

## enum `PluginChangeKind`

`src/registry/changes.rs`

```rust
pub enum PluginChangeKind {
    Created {
        code: CodeChoice,
        here: Box<CodeState>,
    },
    Code {
        code: CodeChoice,
        here: Box<CodeState>,
    },
    Settings {
        here: Box<CodeState>,
    },
    Renamed {
        from: PluginName,
    },
    Removed,
}
```

What a registration did to one plugin: the case `PluginChange` records, and how the code it
gave the plugin stands on this node.

- `Created` — It named a new plugin, and chose its code.
  - `code` — The code it chose.
  - `here` — How the code stands now on this node.
- `Code` — It chose code for a named plugin.
  - `code` — The code it chose.
  - `here` — How the code stands now on this node.
- `Settings` — It gave new settings to the code registered before it.
  - `here` — How the code with them stands now on this node.
- `Renamed` — It gave the plugin another name.
  - `from` — The name before it.
- `Removed` — It removed the plugin.

### `PluginChangeKind::here`

```rust
pub fn here(&self) -> Option<&CodeState>
```

How the code it gave the plugin stands now on this node; none when it gave it none.

Implements:

```rust
impl Clone for PluginChangeKind
impl Debug for PluginChangeKind
impl Serialize for PluginChangeKind
```

## enum `PluginRequest`

`src/registry/request.rs`

```rust
pub enum PluginRequest {
    Factory,
    Code {
        tree: ContentHash,
        sdk: ContentHash,
        artifact: ArtifactSource,
    },
    Remove,
    Rename(PluginName),
}
```

What a registration is asked to do to one plugin.

- `Factory` — Follow the host's factory code, for a plugin without a source directory.
- `Code` — Run the component a source directory was built into.
  - `tree` — Content address of the directory's files, which the host has stored.
  - `sdk` — Content address of the SDK the directory was built with.
  - `artifact` — The component it was built into, offered for validation.
- `Remove` — Remove the identity associated with the registered source name.
- `Rename` — Change a registered name without changing code or settings.

  A configuration that comes with it holds the plugin's settings, the same ones, under the
  new name.

Implements:

```rust
impl Clone for PluginRequest
```

## struct `PluginStatus`

`src/registry/status.rs`

```rust
pub struct PluginStatus {
    pub id: PluginId,
    pub name: PluginName,
    pub running: Running,
    pub rollback_target: Option<PluginActivation>,
    pub summary: Option<String>,
    pub users: Vec<String>,
    pub differences: Vec<Difference>,
}
```

What runs for one plugin, and how that differs from its registered intent.

- `id` — Immutable plugin identity.
- `name` — Its registered name, or the name it runs under after a registration removed it.
- `running` — What runs now.
- `rollback_target` — Retained code to roll back to, before this host's factory code.
- `summary` — Summary of the selected component.
- `users` — Configured users of the running name.
- `differences` — How what runs differs from what is registered; empty when it agrees, and when nothing
  runs.

Implements:

```rust
impl Serialize for PluginStatus
```

## struct `Probe`

`src/registry.rs`

```rust
pub struct Probe {
    pub user: String,
    pub endpoint: String,
}
```

A successful real call made while applying configuration.

- `user` — User whose requirement triggered this call.
- `endpoint` — Endpoint that was checked.

Implements:

```rust
impl Serialize for Probe
```

## struct `Profile`

`src/profile.rs`

```rust
pub struct Profile {
    pub description: String,
    pub composer: ComposerSettings,
    pub reply: Endpoints,
    pub compaction: Endpoints,
    pub requires_lifeline: bool,
    pub tools: Option<std::collections::BTreeSet<String>>,
    pub owner_context: bool,
}
```

Session policy sampled once at the start of a Round.

- `description` — Owner-written purpose shown to Sessions that may delegate.
- `composer` — Plugin and typed invocation options used to compose this Session's requests.
- `reply` — Ordered candidates for ordinary replies.
- `compaction` — Ordered candidates for summarizing history.
- `requires_lifeline` — Whether every reply plan must disclose all lifeline tools.
- `tools` — Allowed tool names; absent exposes all available tools, including future additions.
- `owner_context` — Whether a Session with this profile is given the `OwnerContext`,
  which each of its ancestors must be given too.

Implements:

```rust
impl Clone for Profile
```

## struct `ProfileEndpoint`

`src/ports/composer.rs`

```rust
pub struct ProfileEndpoint {
    pub endpoint: String,
    pub model: String,
    pub accepts: std::collections::BTreeSet<Modality>,
    pub budget: Budget,
}
```

A reply endpoint's declared model capabilities and budget.

- `endpoint` — Configured endpoint name.
- `model` — Configured model name.
- `accepts` — Non-text inputs this model accepts.
- `budget` — Context and output limits.

Implements:

```rust
impl Clone for ProfileEndpoint
```

## enum `Proposed`

`src/registry/cause.rs`

```rust
pub enum Proposed {
    Code,
    Settings,
    Factory,
}
```

What a candidate generation changes, which decides the part its failure concerns.

- `Code` — Source or a supplied component.
- `Settings` — New settings for the plugin's registered code.
- `Factory` — Code shipped with this host.

Implements:

```rust
impl Clone for Proposed
impl Copy for Proposed
impl Debug for Proposed
impl Eq for Proposed
impl PartialEq for Proposed
impl Serialize for Proposed
```

## struct `ProviderRequest`

`src/ports/provider.rs`

```rust
pub struct ProviderRequest<I = ImageData> {
    pub messages: Vec<Message<I>>,
    pub tools: Vec<DisclosedTool>,
    pub max_output_tokens: std::num::NonZeroU32,
}
```

A canonical model request. Session requests resolve a frozen, recorded plan;
registry probes contain only fixed validation content.

- `messages` — Canonical messages in request order.
- `tools` — Frozen definitions disclosed to the model.
- `max_output_tokens` — The most tokens the reply may use.

Implements:

```rust
impl<I: Clone> Clone for ProviderRequest<I>
impl<I: Debug> Debug for ProviderRequest<I>
impl<'de, I> Deserialize<'de> for ProviderRequest<I> where I: Deserialize<'de>
impl<I: PartialEq> PartialEq for ProviderRequest<I>
impl<I> Serialize for ProviderRequest<I> where I: Serialize
```

## struct `Question`

`src/ports/decision.rs`

```rust
pub struct Question {
    pub instructions: String,
    pub kind: QuestionKind,
}
```

Instructions and the allowed answer shape for one independent judgment.

- `instructions` — The judgment to make against the shared state.
- `kind` — Allowed outcomes and their interpretation.

Implements:

```rust
impl Clone for Question
impl Debug for Question
```

## enum `QuestionKind`

`src/ports/decision.rs`

```rust
pub enum QuestionKind {
    Predicate,
    Choice(Vec<Label>),
    Score(Vec<Label>),
}
```

A predicate, unordered alternatives, or score levels ordered from low to high.

- `Predicate` — A yes/no judgment.
- `Choice` — Mutually exclusive alternatives.
- `Score` — Ordered levels, from low to high.

Implements:

```rust
impl Clone for QuestionKind
impl Debug for QuestionKind
```

## struct `Recording`

`src/ports/provider.rs`

```rust
pub struct Recording {
    pub code: CodeRef,
    pub store: std::sync::Arc<dyn Store>,
}
```

Where a Provider records the responses it decodes, under the code that decodes them.

- `code` — The Provider code that decodes the response.
- `store` — The store that keeps the response body and the mapping record.

Implements:

```rust
impl Clone for Recording
```

## struct `ReferenceWrite`

`src/ports/store/registry.rs`

```rust
pub struct ReferenceWrite {
    pub plugins: Vec<PluginRecord>,
    pub configuration: Option<RegistrationId>,
    pub trials: Vec<GenerationCode>,
}
```

The references this node moves, written alike by a follow, a recovery, aligning and the owner's
rollback.

- `plugins` — Final references for each plugin whose reference moves.
- `configuration` — The registration whose configuration runs from now on, when it changes.
- `trials` — The generations tried here for the first time, each of which starts on trial.

Implements:

```rust
impl Clone for ReferenceWrite
impl Debug for ReferenceWrite
impl Default for ReferenceWrite
impl Eq for ReferenceWrite
impl PartialEq for ReferenceWrite
```

## enum `Refusal`

`src/ports/remote.rs`

```rust
pub enum Refusal {
    NotServing,
    HoldEnded,
    UnknownTool,
    InvalidArguments {
        reason: String,
    },
}
```

Why a node did not run a call that another sent it.

- `NotServing` — Enco there is starting or shutting down.

  It says this as well of a call that was given up before it began, which no one waits for.
- `HoldEnded` — A later hold of the tree has begun: another node carries on what the Session was doing.
- `UnknownTool` — It has no such tool that uses its machine.
- `InvalidArguments` — The arguments do not fit the tool as that node has it.
  - `reason` — Which argument, and why.

Implements:

```rust
impl Clone for Refusal
impl Debug for Refusal
impl<'de> Deserialize<'de> for Refusal
impl Eq for Refusal
impl PartialEq for Refusal
impl Serialize for Refusal
```

## struct `Registered`

`src/registry/request.rs`

```rust
pub struct Registered {
    pub registration: Registration,
    pub changes: Vec<UnitChange>,
    pub probes: Vec<Probe>,
    pub unfollowed: Option<RegistryError>,
    pub warnings: Vec<String>,
}
```

The result of one accepted registration, with the evidence gathered before acceptance.

- `registration` — The accepted registration.
- `changes` — What it changed, with the code it selected as it stands on this node once the node tried
  to follow through it; registration history describes it the same way.
- `probes` — Calls which verified new endpoint uses.
- `unfollowed` — Why this node does not run the registration yet, when it could not follow through it;
  in JSON, its message.

  The registration stands. `Registry::catch_up` says when the node tries again.
- `warnings` — Post-commit cleanup errors; the registration has already been accepted.

Implements:

```rust
impl Serialize for Registered
```

## struct `RegisteredIntent`

`src/registry/intent.rs`

```rust
pub struct RegisteredIntent<N = NodeName> {
    pub base: Option<RegistrationBase>,
    pub plugins: std::collections::BTreeMap<PluginName, RegisteredPlugin>,
    pub instructions: std::collections::BTreeMap<InstructionsFile, RegisteredUnit<RegisteredText>>,
    pub changed: std::collections::BTreeMap<IntentPath, ChangedBy<N>>,
}
```

Only the facts needed to compare and prepare new intent.

- `base` — Absent only while preparing the first registration.
- `plugins` — Accepted and host-reserved names with their immutable identities.
- `instructions` — Each registered file of standing instructions.
- `changed` — Which registration last changed each Space unit path in the home.

### `RegisteredIntent::registration`

```rust
pub fn registration(&self) -> Option<RegistrationId>
```

The accepted position, absent only during bootstrap preparation.

### `RegisteredIntent::configuration`

```rust
pub fn configuration(&self) -> Option<&RegisteredUnit<Configuration>>
```

The accepted configuration, absent only during bootstrap preparation.

### `RegisteredIntent::accepted`

```rust
pub fn accepted(&self) -> Result<&RegistrationBase, RegistryError>
```

Require an accepted view for inspection or restoration.

### `RegisteredIntent::tree_of`

```rust
pub fn tree_of(&self, id: PluginId) -> Option<ContentHash>
```

The files of the source directory registered for a plugin identity, by their address.

### `RegisteredIntent::plugin_by_id`

```rust
pub fn plugin_by_id(&self, id: PluginId) -> Option<(&PluginName, &RegisteredPlugin)>
```

The name and intent of a plugin identity.

### `RegisteredIntent::changed_by`

```rust
pub fn changed_by(&self, path: &IntentPath) -> Option<&ChangedBy<N>>
```

Which accepted registration last changed `path` in the home, if any has.

Implements:

```rust
impl<N: Clone> Clone for RegisteredIntent<N>
```

## struct `RegisteredNodeIntent`

`src/registry/node.rs`

```rust
pub struct RegisteredNodeIntent {
    pub registration: Option<NodeRegistrationRef>,
    pub configuration: Option<RegisteredUnit<Configuration, NodeRegistrationRef>>,
    pub readme: Option<RegisteredUnit<RegisteredText, NodeRegistrationRef>>,
}
```

What this node's own registrations leave registered at one point of their history.

- `registration` — The latest of the node's own registrations included; none before its first.
- `configuration` — `node/config.toml`, when the node registers one.
- `readme` — `node/README.md`, when the node registers one.

Implements:

```rust
impl Clone for RegisteredNodeIntent
impl Debug for RegisteredNodeIntent
impl Default for RegisteredNodeIntent
impl PartialEq for RegisteredNodeIntent
```

## struct `RegisteredPlugin`

`src/registry/intent.rs`

```rust
pub struct RegisteredPlugin {
    pub id: PluginId,
    pub selected: Option<Selection>,
    pub here: Option<LocalCode>,
    pub factory: Option<FactoryStatus>,
}
```

A name the registered intent holds or this host reserves: what it is registered to run, and
what that is on this node.

- `id` — Immutable plugin identity.
- `selected` — What the name is registered to run; absent while no registration has given it, as for a
  name this host newly reserves.
- `here` — The code that is on this node; absent without a selection, and when the selection follows
  the host and this host ships no factory code for the plugin.
- `factory` — Host-owned code, when the name is reserved.

### `RegisteredPlugin::source`

```rust
pub fn source(&self) -> Option<&CodeSource>
```

Where the registered code came from; absent while no registration has given the name.

### `RegisteredPlugin::directory`

```rust
pub fn directory(&self) -> Option<&SourceDirectory>
```

The registered source directory; absent as `source` is, and for a plugin that follows the
host.

A build of a directory is the registered code only when it gave this one's bytes, even
where those are the bytes of a factory plugin.

### `RegisteredPlugin::unregistered_factory`

```rust
pub fn unregistered_factory(&self) -> bool
```

Whether the name is one this host reserves that no registration has given code yet.

Implements:

```rust
impl Clone for RegisteredPlugin
impl Serialize for RegisteredPlugin
```

## struct `RegisteredUnit`

`src/registry/intent.rs`

```rust
pub struct RegisteredUnit<T, R = RegistrationId> {
    pub registration: R,
    pub content: T,
}
```

One unit of the intent as registered: its content, and the registration that left it so.

`R` is how a registration of the unit's scope is named.

- `registration` — The registration that last changed the unit.
- `content` — What the unit holds.

Implements:

```rust
impl<T: Clone, R: Clone> Clone for RegisteredUnit<T, R>
impl<T: Debug, R: Debug> Debug for RegisteredUnit<T, R>
impl<T: PartialEq, R: PartialEq> PartialEq for RegisteredUnit<T, R>
```

## struct `RegistrationBase`

`src/registry/intent.rs`

```rust
pub struct RegistrationBase {
    pub id: RegistrationId,
    pub configuration: RegisteredUnit<Configuration>,
}
```

An accepted history position always has a complete configuration.

- `id` — Latest registration included in this view.
- `configuration` — The registered configuration.

Implements:

```rust
impl Clone for RegistrationBase
```

## enum `RegistrationDecision`

`src/ports/store/registry.rs`

```rust
pub enum RegistrationDecision {
    Accepted {
        registration: RegistrationId,
    },
    NotNext,
}
```

How the control plane decided a registration offered to it.

- `Accepted` — It was recorded, and is now the latest.
  - `registration` — The number it carried.
- `NotNext` — Nothing was recorded: its number does not follow the latest registration.

Implements:

```rust
impl Clone for RegistrationDecision
impl Copy for RegistrationDecision
impl Debug for RegistrationDecision
impl Eq for RegistrationDecision
impl PartialEq for RegistrationDecision
```

## struct `RegistrationDetails`

`src/registry/details.rs`

```rust
pub struct RegistrationDetails<N = NodeName> {
    pub id: RegistrationRef,
    pub previous: Option<RegistrationRef>,
    pub node: N,
    pub initiator: Initiator,
    pub created_at: DateTime<Utc>,
    pub changes: Vec<UnitChange>,
}
```

A bounded description of one accepted registration, without unrelated history.

`N` is how it names the node that offered it: by the name the Space gives the node, once
the member records were read.

- `id` — The registration, as it is named.
- `previous` — The registration before it in its own scope, absent for the scope's first.
- `node` — The node that offered it; one of a node's own registrations is that node's.
- `initiator` — Caller and their explanation.
- `created_at` — Observation time, used only for presentation.
- `changes` — What it changed, unit by unit.

Implements:

```rust
impl<N> Serialize for RegistrationDetails<N> where N: Serialize
```

## struct `RegistrationRequest`

`src/registry/request.rs`

```rust
pub struct RegistrationRequest {
    pub initiator: Initiator,
    pub base: Option<RegistrationId>,
    pub configuration: Option<Configuration>,
    pub plugins: std::collections::BTreeMap<PluginName, PluginRequest>,
    pub instructions: InstructionsChanges,
}
```

One intentional change. All supplied parts are accepted or rejected together.

- `initiator` — Caller responsible for this change.
- `base` — Last accepted registration used to prepare the request; absent only on first boot.
- `configuration` — A changed configuration document, or the initial document at startup.
- `plugins` — Code, removal and name changes keyed by their user-facing names.
- `instructions` — The standing instructions that changed: each file's new text, or none to remove it.

Implements:

```rust
impl Clone for RegistrationRequest
```

## struct `Registry`

`src/registry.rs`

```rust
pub struct Registry {
    /* private fields */
}
```

Routing is published only after the durable mutation commits, and again whenever this
node's open secrets change.

### `Registry::catch_up`

`src/registry/catch_up.rs`

```rust
pub async fn catch_up(&self, stop: &CancellationToken) -> Result<(), RegistryError>
```

Try now to move this node to the target of the accepted registrations it has not
followed through, and publish what the node then runs.

The target is tried whether or not it was tried before: what kept the node back may
have changed. The registry tries by itself when it starts, when the open secrets
change, when a registration it offered is accepted and before a rollback, and the
kernel has it try a registration the control plane applies here. This is for whoever
asks beyond that: an apply that has nothing to register.

The target's code is obtained and loaded and its new calls are made outside the
registry's lock, and the target is admitted and written while the node is still as it
was read from; when it is not, the target is read again.

A target that is not taken up leaves the node where it was, running what it ran; why
is kept in the state for the status to show, with the registration that was the latest.
A failure after the write leaves the references written and the view as last
published. Nothing schedules another try.

Fails with `RegistryError::Stopped` when `stop` ended the try while it obtained and
loaded the target's code, which may wait for members this node does not reach. Nothing
is written by then, and nothing is recorded. A stop that comes later lets the try
finish.

### `Registry::lifeline`

`src/registry/configuration.rs`

```rust
pub fn lifeline(&self) -> &[String]
```

The host's repair set, also used when validating profile tool restrictions.

### `Registry::history`

`src/registry/details.rs`

```rust
pub async fn history(&self, before: Option<&RegistrationRef>, limit: usize) -> Result<Vec<RegistrationDetails>, RegistryError>
```

Read the accepted changes of both scopes newest first, stopping before the supplied
cursor.

### `Registry::registration`

`src/registry/details.rs`

```rust
pub async fn registration(&self, id: &RegistrationRef) -> Result<RegistrationDetails, RegistryError>
```

Read one accepted registration of either scope.

### `Registry::report`

`src/registry/health.rs`

```rust
pub async fn report(&self, code: &CodeRef, verdict: Verdict, session: Option<SessionId>) -> Result<(), RegistryError>
```

Only the current trial's attributable failures change health; late reports, and reports
about factory code, which is never on trial, are harmless.

### `Registry::registered_intent`

`src/registry/intent.rs`

```rust
pub async fn registered_intent(&self, at: Option<RegistrationId>) -> Result<RegisteredIntent, RegistryError>
```

The registered intent as of `at`, or of the latest registration, without runtime status
or generation history.

The accepted registrations are read first, so the latest is the one the control plane
accepted last, whether or not this node has followed through it: a change is prepared
on that. Nothing is followed.

### `Registry::node_intent`

`src/registry/node.rs`

```rust
pub async fn node_intent(&self, at: Option<&NodeRegistrationRef>) -> Result<RegisteredNodeIntent, RegistryError>
```

What this node's own registrations leave registered, as of `at` or of the latest.

It reads this node's facts alone, so it answers while the node has not caught up with
the Space's registrations.

### `Registry::node_registration_by`

`src/registry/node.rs`

```rust
pub async fn node_registration_by(&self, call: CallId) -> Option<NodeRegistered>
```

The registration of this node's own intent that the tool call `call` made, if it made one.

### `Registry::register_node_intent`

`src/registry/node.rs`

```rust
pub async fn register_node_intent(&self, request: NodeRegistrationRequest) -> Result<NodeRegistered, RegistryError>
```

Check one change to this node's own intent, commit it on this node, and publish what
the node then runs.

The control plane takes no part, so this succeeds while it is stopped and while the node
has not caught up. A committed registration stands: when the view cannot be published
after it, the registration is returned all the same, and says so.

### `Registry::register`

`src/registry/registration.rs`

```rust
pub async fn register(&self, request: RegistrationRequest) -> Result<Registered, RegistryError>
```

Validate a change, offer every part of it to the control plane as one registration, and
follow through the accepted registration on this node.

The change is admitted on this node as the end of the target it would then move to: the
accepted registrations it has not followed through, and this one. So the node moves to
all of them in one follow, and a node that stays behind for what only it can see may
register what repairs it.

The control plane accepts it only while the registration it was planned on is still the
latest. An accepted registration this node could not follow through or publish is
returned all the same, and says so.

### `Registry::registration_decision`

`src/registry/registration.rs`

```rust
pub async fn registration_decision(&self, call: CallId) -> Result<Option<RegistrationDecision>, RegistryError>
```

How the control plane decided the registration that the tool call `call` offered; none when
no decision on one is known here.

### `Registry::rollback`

`src/registry/rollback.rs`

```rust
pub async fn rollback(&self) -> Result<Rollback, RegistryError>
```

Restore what this node ran before its newest follow that is still in effect.

The node first tries to catch up. A registration it has yet to follow through would
otherwise be followed at the next occasion, over what the rollback restored; followed
now, it is the newest follow, the one the owner means. One the node cannot follow
through stays unfollowed, and says why in the status.

A follow that passed several registrations is undone as a whole: the node ran none of
them by itself. The registered intent is unchanged.

### `Registry::refresh_secrets`

`src/registry/secrets.rs`

```rust
pub async fn refresh_secrets(&self) -> Result<(), RegistryError>
```

Publish the view again unless it was built from the publication the secrets store holds
now; once this returns, the published view reflects that publication.

Fails when committed facts cannot form a view; the view then stays as last published.

### `Registry::status`

`src/registry/status.rs`

```rust
pub async fn status(&self) -> Result<RegistryStatus, RegistryError>
```

Inspect facts, never infer which sequence of recovery actions produced them.

The registered layer is read as the control plane holds it now; nothing is followed.

### `Registry::open`

```rust
pub async fn open(deps: RegistryDeps) -> Result<Startup, RegistryError>
```

Open the registry on what the store holds.

While no registration is accepted yet, it gives the `FirstStart` on which the host
registers the Space's first one, and which then gives the registry.

A node that runs nothing yet follows through the accepted registrations before it
starts, and fails when what it would run is not admitted here. One that has followed
before starts on what it ran and then tries to catch up; when it stays behind,
`RegistryStatus::behind` says why.

From here on, until `Registry::shutdown`, the registry publishes its view again
whenever the open secrets change, and then tries to catch up. The kernel has it try
whenever the control plane applies a new registration here, and
`Registry::catch_up` is for whoever asks beyond that.

### `Registry::shutdown`

```rust
pub async fn shutdown(&self) -> Result<(), tokio::task::JoinError>
```

Stop following the open secrets, and wait until no publication or catch-up that
following started is in progress.

The view stays as last published.

### `Registry::view`

```rust
pub fn view(&self) -> Arc<View>
```

Read an immutable view without retaining a watch borrow.

### `Registry::environment_with`

```rust
pub fn environment_with(&self, configuration: Option<&Configuration>) -> Result<Arc<Environment>, RegistryError>
```

The variables the processes this node starts get once a registration that brings
`configuration` stands; those in effect now for one that brings none.

Fails as that registration does, with every table of the configuration this host does not
interpret. So what is built with the variables is built only for one it interprets.

### `Registry::subscribe`

```rust
pub fn subscribe(&self) -> watch::Receiver<Arc<View>>
```

Each component follows changes at its own ownership boundary.

## struct `RegistryDeps`

`src/registry.rs`

```rust
pub struct RegistryDeps {
    pub store: std::sync::Arc<dyn Store>,
    pub runtime: std::sync::Arc<dyn Runtime>,
    pub secrets: std::sync::Arc<dyn Secrets>,
    pub factory: Vec<FactoryPlugin>,
    pub composer: PluginName,
    pub owners: Vec<TableOwner>,
    pub host_tool_names: Vec<String>,
    pub lifeline: Vec<String>,
    pub clock: std::sync::Arc<dyn Clock>,
}
```

Durable registry dependencies assembled by the application.

- `store` — Sole persistence port for registry facts and component artifacts.
- `runtime` — Component compilation and export discovery.
- `secrets` — This node's open secrets, which decide whether code that reads them can run here.
- `factory` — Host-reserved identities and embedded bytes.
- `composer` — The factory plugin that composes for profiles naming no composer, and in safe mode.
- `owners` — Host-owned tables and their declaration functions.
- `host_tool_names` — Names from the native tool declarations assembled by the composition root.
- `lifeline` — Native repair tool names required by profiles that request the lifeline.
- `clock` — Observation time, never generation ordering.

## enum `RegistryError`

`src/registry/error.rs`

```rust
pub enum RegistryError {
    Rejected(Vec<Cause>),
    NotNext,
    NodeChanged,
    Control(crate::ControlError),
    Unobtained(crate::Unobtained),
    FactoryNotShipped(PluginName),
    UnknownPlugin(PluginName),
    UnknownRegistration {
        registration: RegistrationRef,
        latest: Option<RegistrationRef>,
    },
    OtherNode {
        registration: NodeRegistrationRef,
        node: NodeName,
    },
    NoRollbackTarget,
    Stopped,
    Fault(RegistryFault),
}
```

An explicit registry operation could not complete.

Its message is the one text of the failure, wherever it is read: a clause that whoever shows
it puts in a sentence.

- `Rejected` — This node does not take an intent, offered or registered; each cause names the part it
  concerns.
- `NotNext` — Another registration was accepted since the one this was prepared on.
- `NodeChanged` — What this node runs changed while a move of it was prepared.
- `Control` — This node has no decision of the control plane on a registration.
- `Unobtained` — Component bytes this node lacks were obtained from no other member.
- `FactoryNotShipped` — A registration gives a plugin this host's factory code, and this host ships none for it.
- `UnknownPlugin` — No registered plugin matches this name.
- `UnknownRegistration` — No registration of the scope has this number.
  - `registration` — The registration asked for.
  - `latest` — The latest one of its scope; none before the first.
- `OtherNode` — The registration is of another node's own intent, which only that node holds.
  - `registration` — The registration asked for.
  - `node` — This node's name.
- `NoRollbackTarget` — No accepted change remains to roll back.
- `Stopped` — The operation was told to stop, and stopped before it wrote anything.
- `Fault` — The registry is at fault, or the host that asked it.

### `RegistryError::decision_unknown`

```rust
pub fn decision_unknown(&self) -> bool
```

Whether the failure is a registration the control plane took, or may have taken, whose
decision is not known here.

Implements:

```rust
impl Clone for RegistryError
impl Debug for RegistryError
impl Display for RegistryError
impl Error for RegistryError
impl From<ControlError> for RegistryError
impl From<FetchError> for RegistryError
impl From<RegistryFault> for RegistryError
impl From<StoreError> for RegistryError
impl From<SubmitError> for RegistryError
impl From<Unobtained> for RegistryError
impl Serialize for RegistryError
```

## enum `RegistryFault`

`src/registry/error.rs`

```rust
pub enum RegistryFault {
    Store(crate::StoreError),
    Inconsistent(String),
    NoRegistrations,
    UnknownGeneration(GenerationId),
    FactoryIdentity(PluginName),
    TableOwner(String),
    EmptyRequest,
    NotFactory(PluginName),
    FactoryRemoval(PluginName),
    RenameWithSettings(PluginName),
}
```

A fault of the registry or of the host that asked it, which no change of the intent repairs.

- `Store` — The store could not read or write.
- `Inconsistent` — Recorded facts cannot form a complete accepted view.
- `NoRegistrations` — No registration exists yet; only what prepares the first one may read an empty intent.
- `UnknownGeneration` — No generation has this identity.
- `FactoryIdentity` — A stored factory identity differs from the host's reserved identity.
- `TableOwner` — The host composition assigns a table to more than one owner.
- `EmptyRequest` — A registration request supplied no change.
- `NotFactory` — Factory intent was requested for a name the host does not reserve.
- `FactoryRemoval` — Removal was requested for a host-reserved name; factory intent replaces source instead.
- `RenameWithSettings` — A rename came with a configuration that holds other settings for the plugin.

Implements:

```rust
impl Clone for RegistryFault
impl Debug for RegistryFault
impl Display for RegistryFault
impl Error for RegistryFault
impl From<RegistryFault> for RegistryError
impl From<StoreError> for RegistryFault
```

## struct `RegistryState`

`src/ports/store/registry.rs`

```rust
pub struct RegistryState {
    pub registrations: Vec<Registration>,
    pub node: NodeState,
    pub node_registrations: Vec<NodeRegistration>,
}
```

Durable facts; compiled code and admission are projections of them.

- `registrations` — The registrations the control plane has accepted, in order, as far as this node has
  applied it; a member that applied as far holds the same.
- `node` — What runs on this node and how it fared.
- `node_registrations` — The registrations of this node's own intent, in order; no other node holds them.

Implements:

```rust
impl Clone for RegistryState
impl Default for RegistryState
```

## struct `RegistryStatus`

`src/registry/status.rs`

```rust
pub struct RegistryStatus {
    pub registered: RegisteredIntent,
    pub node: RegisteredNodeIntent,
    pub plugins: Vec<PluginStatus>,
    pub config: ConfigStatus,
    pub recent_registrations: Vec<RegistrationDetails>,
    pub earlier_registrations: bool,
    pub followed: RegistrationId,
    pub behind: Option<Behind>,
    pub declined_alignment: Option<DeclinedAlignment>,
    pub view: std::sync::Arc<View>,
}
```

Plugin and configuration facts sampled under the registry's lock, so they agree.

- `registered` — The same narrow accepted-intent query used to prepare registrations.
- `node` — What this node's own registrations leave registered.
- `plugins` — Plugins that run or are registered.
- `config` — Current configuration and its validity.
- `recent_registrations` — Recent registrations of both scopes, from the same locked observation as the current
  references.
- `earlier_registrations` — Whether the history holds registrations older than the recent ones.
- `followed` — The registration this node has followed through, by which it runs; the registered
  layer is the latest accepted, which may be a later one.
- `behind` — Why this node stays on the registration it has followed through while a later one is
  accepted; none once it has followed through the latest.

  `Registry::catch_up` says when the node tries again.
- `declined_alignment` — Why the last alignment declined to move plugins that run another host's factory code
  to this host's; none when nothing was declined.
- `view` — The view these facts were sampled with.

## struct `RemoteCall`

`src/ports/remote.rs`

```rust
pub struct RemoteCall {
    pub root: SessionId,
    pub hold: Epoch,
    pub session: SessionRef,
    pub call: CallId,
    pub tool: String,
    pub arguments: serde_json::Map<String, serde_json::Value>,
}
```

A call that one node sends another to run, with everything the other needs for it.

The other looks up nothing in its own copy of the tree, which may have stopped.

- `root` — The tree of the Session, by its root.
- `hold` — The hold of the tree in which the Session proposed the call.
- `session` — The Session that proposed it.
- `call` — The call's own identity.
- `tool` — The tool, by name.
- `arguments` — What the tool is given.

Implements:

```rust
impl Clone for RemoteCall
impl Debug for RemoteCall
impl<'de> Deserialize<'de> for RemoteCall
impl PartialEq for RemoteCall
impl Serialize for RemoteCall
```

## enum `RemoteCallError`

`src/ports/remote.rs`

```rust
pub enum RemoteCallError {
    NotConnected,
    Refused(Refusal),
    NoAnswer,
}
```

Why no outcome of a call came from the node that was to run it.

- `NotConnected` — This node is not connected with it, so the call was not sent.
- `Refused` — It ran nothing, for this reason.
- `NoAnswer` — It may have run the call: the call was sent, and the outcome did not arrive whole.

Implements:

```rust
impl Clone for RemoteCallError
impl Debug for RemoteCallError
impl Eq for RemoteCallError
impl PartialEq for RemoteCallError
```

## struct `RemovedNode`

`src/ports/store/control.rs`

```rust
pub struct RemovedNode {
    pub node: NodeId,
    pub name: NodeName,
    pub at: DateTime<Utc>,
    pub knows: Vec<SecretName>,
}
```

A node that was removed from the Space, which roots and registrations may still name.

- `node` — The node's identity.
- `name` — The name it had, which a member may have now.
- `at` — When it was removed.
- `knows` — The Space secrets that still hold a value it could open, in name order; empty once each
  was set anew or removed.

Implements:

```rust
impl Clone for RemovedNode
impl Debug for RemovedNode
impl Eq for RemovedNode
impl PartialEq for RemovedNode
impl Serialize for RemovedNode
```

## struct `Replaced`

`src/ports/store/registry.rs`

```rust
pub struct Replaced {
    pub names: std::collections::BTreeMap<PluginId, Option<RegistrationId>>,
    pub configuration: Option<RegistrationId>,
}
```

The references one follow replaced on this node, so the owner can restore them here.

- `names` — For each plugin whose name it moved: the registration whose name ran before, absent for a
  plugin that had none.
- `configuration` — The configuration that ran before, when it activated another over it.

Implements:

```rust
impl Clone for Replaced
impl Debug for Replaced
impl Default for Replaced
impl Eq for Replaced
impl PartialEq for Replaced
```

## struct `ReplyModel`

`src/kernel/overview.rs`

```rust
pub struct ReplyModel {
    pub endpoint: String,
    pub model: String,
    pub window: std::num::NonZeroU32,
    pub service_limit: Option<u64>,
}
```

The first reply model of a profile that is in effect on this node, where a Session's next
request goes unless that model fails.

- `endpoint` — The endpoint's configured name.
- `model` — The model the endpoint runs.
- `window` — The endpoint's context window in tokens.
- `service_limit` — The input limit its service gave when it last turned away a request of the conversation, a
  reply or a summary.

  Present only when that limit and the output budget fall short of the configured window, so
  the conversation is turned away each time it grows past the limit, and no later answered
  request carried more input than the limit allows.

Implements:

```rust
impl Clone for ReplyModel
impl Debug for ReplyModel
```

## struct `ReplyTarget`

`src/ports/composer.rs`

```rust
pub struct ReplyTarget {
    pub budget: Budget,
    pub accepts: std::collections::BTreeSet<Modality>,
    pub passed_over: Vec<PassedOver>,
    pub previous_usage: Option<Usage>,
    pub overflowed: Option<Overflowed>,
}
```

The reply model the kernel selected, and the candidates passed over for it.

- `budget` — Limits of the selected model.
- `accepts` — Non-text inputs accepted by the selected reply endpoint.
- `passed_over` — The candidates configured before it that were passed over, in configured order.
- `previous_usage` — Token usage reported for `previous_plan`, present only when this target's combination
  served it: another model counts tokens differently.
- `overflowed` — The latest plan this target's combination turned away as too large in this Round that the
  transcript still holds every Log item of, a reply or a summary.

Implements:

```rust
impl Clone for ReplyTarget
```

## struct `RoamRequested`

`src/kernel/input.rs`

```rust
pub struct RoamRequested {
    pub from: NodeRef,
    pub to: NodeRef,
}
```

A request that a root go to another node, as it was accepted.

- `from` — The node the root was on.
- `to` — The node it is to go to, which may be the same.

Implements:

```rust
impl Clone for RoamRequested
impl Debug for RoamRequested
impl Eq for RoamRequested
impl PartialEq for RoamRequested
```

## struct `Rollback`

`src/registry/request.rs`

```rust
pub struct Rollback {
    pub since: RegistrationId,
    pub registration: RegistrationId,
    pub plugins: Vec<PluginRecord>,
    pub configuration: Option<RegistrationId>,
    pub warnings: Vec<String>,
}
```

A completed owner rollback, which may stop plugins when no recoverable code remains.

It undoes one follow of this node, which may have passed several registrations at once.

- `since` — The registration this node had followed through before the follow, to whose references
  it returns where the follow was still in effect.
- `registration` — The registration the undone follow went through.
- `plugins` — This node's references to the plugins it restored, as they stand once the node settled:
  one may have moved on to this host's factory code.
- `configuration` — Configuration activated by the rollback, when it changed.
- `warnings` — Post-commit cleanup errors; the recovered references are already active.

Implements:

```rust
impl Serialize for Rollback
```

## enum `RootOnly`

`src/ports/store/lookup.rs`

```rust
pub enum RootOnly {
    Roam,
    TakeOver,
}
```

What the owner asks of a root alone, for its whole tree.

- `Roam` — Going to another node.
- `TakeOver` — Being taken over by this node.

Implements:

```rust
impl Clone for RootOnly
impl Copy for RootOnly
impl Debug for RootOnly
impl Eq for RootOnly
impl PartialEq for RootOnly
```

## struct `RunOverview`

`src/kernel/overview.rs`

```rust
pub struct RunOverview {
    pub reply: Result<ReplyModel, NoReplyModel>,
    pub state: RunState,
    pub running_children: usize,
}
```

How a Session this node holds runs.

- `reply` — Where its next reply request goes, or why it has nowhere to go.
- `state` — Where it stands between and within Runs.
- `running_children` — Number of its unarchived direct children running a Run now.

Implements:

```rust
impl Clone for RunOverview
impl Debug for RunOverview
```

## enum `RunState`

`src/kernel/overview.rs`

```rust
pub enum RunState {
    Stopped {
        reason: String,
    },
    Running {
        started_at: DateTime<Utc>,
        round: usize,
    },
    Leaving {
        to: NodeName,
    },
    Waiting {
        position: usize,
    },
    Halted(Halt),
    Idle {
        last_run: Option<(DateTime<Utc>, RunEnd)>,
    },
}
```

Where a Session stands between and within Runs.

- `Stopped` — Its actor stopped after a storage failure.
  - `reason` — Recorded failure message.
- `Running` — A Run is executing.
  - `started_at` — When the Run started.
  - `round` — The Round it is in, starting at one.
- `Leaving` — Leaving for another node with its tree.
  - `to` — The node, by its name in the Space.
- `Waiting` — Waiting for a child Run slot.
  - `position` — FIFO position, starting at one.
- `Halted` — Halted, by the same rule a parent uses for its children.
- `Idle` — Idle between Runs.
  - `last_run` — When the latest Run ended, and how; absent before any Run has ended.

Implements:

```rust
impl Clone for RunState
impl Debug for RunState
```

## enum `Running`

`src/registry/status.rs`

```rust
pub enum Running {
    Stopped,
    Serving {
        name: PluginName,
        activation: Activation,
    },
    Unavailable {
        name: PluginName,
        activation: Activation,
        causes: Vec<Cause>,
    },
}
```

The running layer of one plugin.

- `Stopped` — Nothing runs under a name.
- `Serving` — This host serves the selected code.
  - `name` — Routing name.
  - `activation` — The selected code and how it stands here.
- `Unavailable` — Code is selected, but this host cannot serve it.
  - `name` — Routing name.
  - `activation` — The selected code and how it stands here.
  - `causes` — Why this host cannot serve it.

### `Running::name`

```rust
pub fn name(&self) -> Option<&PluginName>
```

The routing name, absent when nothing runs.

### `Running::activation`

```rust
pub fn activation(&self) -> Option<&Activation>
```

The selected code, whether or not this host can serve it.

Implements:

```rust
impl Serialize for Running
```

## enum `SafeMode`

`src/ports/composer.rs`

```rust
pub enum SafeMode {
    Owner,
    Failed(Failure),
}
```

The reason for the Round's fixed recovery mode.

- `Owner` — The owner explicitly enabled the switch; only disabling it permits normal operation.
- `Failed` — This Run failed against the same registered behavior.

Implements:

```rust
impl Clone for SafeMode
```

## enum `ScheduleError`

`src/scheduler.rs`

```rust
pub enum ScheduleError {
    EmptyMessage,
    InvalidCron(String),
    NoOccurrenceAfter(DateTime<FixedOffset>),
    TooFrequent,
    Restore {
        id: ScheduleId,
        source: Box<ScheduleError>,
    },
    Store(crate::StoreError),
}
```

Schedule validation or persistence failure.

- `EmptyMessage` — A reminder must contain meaningful text.
- `InvalidCron` — Cron parsing or evaluation failed.
- `NoOccurrenceAfter` — The rule has no occurrence after the supplied instant.
- `TooFrequent` — A likely typo would wake the Agent too frequently.
- `Restore` — A recorded schedule could not be read back into occurrences.
  - `id` — Schedule whose rule failed.
  - `source` — Parsing or occurrence failure.
- `Store` — The durable authority failed.

Implements:

```rust
impl Debug for ScheduleError
impl Display for ScheduleError
impl Error for ScheduleError
impl From<ScheduleError> for KernelError
impl From<StoreError> for ScheduleError
```

## struct `Scheduled`

`src/scheduler.rs`

```rust
pub struct Scheduled {
    pub schedule: Schedule,
    pub next_due: DateTime<Utc>,
    pub timezone: Tz,
}
```

An active schedule with its derived next occurrence, for tools and administration.

- `schedule` — The schedule as its Session's facts give it.
- `next_due` — Next planned delivery in UTC; this value is not persisted.
- `timezone` — Effective time zone for this view, including the owner's zone when implicit.

### `Scheduled::into_json`

```rust
pub fn into_json(self) -> Value
```

Shared tool and CLI view, with local offsets fixed when producing the result.
The rule echoes the creation arguments; `timezone` is the effective zone.

Implements:

```rust
impl Clone for Scheduled
impl Debug for Scheduled
```

## enum `SecretState`

`src/ports/secrets.rs`

```rust
pub enum SecretState {
    Open,
    NotUsedHere,
    Unopenable {
        reason: String,
    },
}
```

How a record that holds a value stands on this node.

- `Open` — This node resolves the name to it, and its value is in the published set.
- `NotUsedHere` — This node does not use it: it is not sealed to this node, or this node's own secret has
  the name.
- `Unopenable` — This node resolves the name to it, and it does not open with this node's key; readers of
  the name go without it until the owner sets it again.
  - `reason` — What failed.

Implements:

```rust
impl Clone for SecretState
impl Debug for SecretState
impl Eq for SecretState
impl PartialEq for SecretState
impl Serialize for SecretState
```

## struct `SecretValue`

`src/ports/secrets.rs`

```rust
pub struct SecretValue(/* private field */);
```

A secret's value: text every reader can be given, never serialized, and printed as a
placeholder.

It is never empty and holds no NUL.

### `SecretValue::new`

```rust
pub fn new(value: String) -> Result<Self, InvalidSecretValue>
```

Take `value` as a secret, unless it is text a reader could not be given.

### `SecretValue::expose`

```rust
pub fn expose(&self) -> &str
```

The value itself, for the transport or the child process that sends it on.

Implements:

```rust
impl Debug for SecretValue
```

## struct `SecretVersion`

`src/ports/secrets.rs`

```rust
pub struct SecretVersion {
    pub scope: enco_core::Scope,
    pub number: u64,
}
```

Which of a name's values a node resolves the name to; it differs whenever the value may.

- `scope` — Where the secret is kept.
- `number` — Counts how often the name was set or removed in that scope, so it never repeats there.

Implements:

```rust
impl Clone for SecretVersion
impl Copy for SecretVersion
impl Debug for SecretVersion
impl Eq for SecretVersion
impl PartialEq for SecretVersion
```

## struct `Selection`

`src/registry/intent.rs`

```rust
pub struct Selection {
    pub named_by: RegistrationId,
    pub registration: RegistrationId,
    pub settings: PluginSettings,
    pub source: CodeSource,
}
```

What a plugin is registered to run, with the registrations that left it so.

It is intent, the same on every node: code that follows the host names no bytes.

- `named_by` — The registration that gave the plugin its name.
- `registration` — The registration that gave it the settings, alone or with the code.
- `settings` — The settings the code runs with; factory code with empty ones runs as itself.
- `source` — Where the code came from: the choice that registration made, or the last one before it.

Implements:

```rust
impl Clone for Selection
impl Serialize for Selection
```

## struct `SessionArchived`

`src/ports/store/lookup.rs`

```rust
pub struct SessionArchived {
    pub name: SessionName,
    pub ids: Vec<SessionId>,
}
```

The answer to whoever acts on an archived Session: it takes no input and no command, and only
its history is left.

- `name` — The name it had.
- `ids` — The archived Sessions meant whose history this node has: several when a name was given that
  each of them had.

  Empty when this node has none, as one that joined after the archive.

### `SessionArchived::here`

```rust
pub fn here(session: SessionRef) -> Self
```

The answer about `session`, whose history this node has.

Implements:

```rust
impl Clone for SessionArchived
impl Debug for SessionArchived
impl Display for SessionArchived
impl Eq for SessionArchived
impl Error for SessionArchived
impl From<SessionArchived> for KernelError
impl From<SessionArchived> for SessionLookupError
impl PartialEq for SessionArchived
```

## enum `SessionChange`

`src/ports/store/changes.rs`

```rust
pub enum SessionChange {
    One(enco_core::SessionId),
    Any,
}
```

Which Session changed, as far as the listener can tell.

- `One` — This one changed.
- `Any` — Any may have, as when the listener fell so far behind that it missed some changes.

Implements:

```rust
impl Clone for SessionChange
impl Copy for SessionChange
impl Debug for SessionChange
impl Eq for SessionChange
impl PartialEq for SessionChange
```

## struct `SessionChanges`

`src/ports/store/changes.rs`

```rust
pub struct SessionChanges(/* private field */);
```

The Sessions the store changes in one way, each told once the transaction that changed it has
committed.

It says only where to look: whoever hears of a Session reads from the store what changed.
Whoever listens first and then reads the store misses nothing.

### `SessionChanges::of`

```rust
pub fn of(sender: &broadcast::Sender<SessionId>) -> Self
```

What `sender` sends from now on.

### `SessionChanges::next`

```rust
pub async fn next(&mut self) -> SessionChange
```

The next change.

### `SessionChanges::next_among`

```rust
pub async fn next_among(&mut self, followed: impl Fn(SessionId) -> bool) -> SessionChange
```

The next change that may be in one of the Sessions `followed` accepts.

### `SessionChanges::wait_for`

```rust
pub async fn wait_for(&mut self, session: SessionId)
```

Wait until `session` may have changed.

## struct `SessionDelivery`

`src/ports/store/commit.rs`

```rust
pub struct SessionDelivery {
    pub event: Event,
    pub kind: SessionDeliveryKind,
}
```

One input handed from a Session owner to another Session's Inbox.

- `event` — Sender-assigned identity and complete input.
- `kind` — Preconditions and whether failed delivery may leave the local facts committed.

Implements:

```rust
impl Clone for SessionDelivery
```

## enum `SessionDeliveryKind`

`src/ports/store/commit.rs`

```rust
pub enum SessionDeliveryKind {
    Boundary,
    Message,
    Delegation {
        profile: Option<ProfileName>,
        working_dir: Option<WorkingDir>,
    },
}
```

Meaning of a cross-Session write within its owning Session's commit.

- `Boundary` — A Round's reply or a Run's end; when a halt or archival blocks it, the facts still commit.
- `Message` — A message's effect is delivery itself; rejection leaves the entire commit unwritten.
- `Delegation` — A delegation's message; rejection leaves the entire commit unwritten.

  The child exists, or the settlement in the same commit creates it from its creation record.
  - `profile` — Supplied profile must match an existing child's effective profile.
  - `working_dir` — Supplied directory must match an existing child's effective directory.

Implements:

```rust
impl Clone for SessionDeliveryKind
```

## enum `SessionLookupError`

`src/ports/store/lookup.rs`

```rust
pub enum SessionLookupError {
    InvalidName(InvalidSessionName),
    Unknown(SessionSelector),
    Archived(SessionArchived),
    ChildNotFound(SessionName),
    ChildHeldElsewhere {
        child: SessionName,
        holder: Holder,
    },
    NotARoot {
        child: SessionName,
        root: SessionName,
        asked: RootOnly,
    },
    HolderConnected {
        root: SessionName,
        holder: NodeName,
        here: NodeName,
    },
    TakenElsewhere {
        root: SessionName,
        holder: Holder,
    },
}
```

Why a name or an ID given by the owner leads to no Session to act on: there is none, or what was
asked cannot be done to the one there is.

- `InvalidName` — The name breaks the rule for name segments.
- `Unknown` — This node knows of no Session that has this ID, or that has or had this name.
- `Archived` — Only archived Sessions answer to the name or the ID.
- `ChildNotFound` — This node knows of no child Session with this name, and only its parent creates it.

  When another node holds the tree, the child may exist and have yet to reach this node.
- `ChildHeldElsewhere` — The child was to be archived, and another node holds it: only there is a child archived, for
  the holder of its parent gave out its name.
  - `child` — The child's name.
  - `holder` — The node that holds it.
- `NotARoot` — The Session is a child, which goes where its root goes, and what was asked moves a whole
  tree.
  - `child` — The child the owner addressed.
  - `root` — The root it goes with.
  - `asked` — What was asked.
- `HolderConnected` — The tree was to be taken over, and can come by itself: the node that holds it is connected
  with this one.
  - `root` — The root of the tree.
  - `holder` — The node that holds it.
  - `here` — This node.
- `TakenElsewhere` — The tree was to be taken over, and another node came to hold it first.
  - `root` — The root of the tree.
  - `holder` — The node that holds it now.

Implements:

```rust
impl Debug for SessionLookupError
impl Display for SessionLookupError
impl Error for SessionLookupError
impl From<InvalidSessionName> for SessionLookupError
impl From<SessionArchived> for SessionLookupError
impl From<SessionLookupError> for KernelError
```

## struct `SessionOverview`

`src/kernel/overview.rs`

```rust
pub struct SessionOverview {
    pub session: SessionRecord,
    pub children: usize,
    pub context: ContextUsage,
    pub place: Place<RunOverview>,
    pub holder_absence: Option<HolderAbsence>,
}
```

One Session as its owner reads it, from its actor, its Log and the running configuration.

- `session` — Durable Session metadata.
- `children` — Number of its unarchived direct children.
- `context` — How much context its current conversation uses.
- `place` — Where it runs, with how it does when that is here.
- `holder_absence` — How the node that holds it is absent; none while it is there, or is this node.

Implements:

```rust
impl Clone for SessionOverview
impl Debug for SessionOverview
```

## enum `SessionSelector`

`src/ports/store/lookup.rs`

```rust
pub enum SessionSelector {
    Id(SessionId),
    Name(SessionName),
}
```

How the owner names a Session: by its ID, or by the name it has while it is unarchived.

- `Id` — Finds the Session also once it is archived, for its history.
- `Name` — Finds the unarchived Session that has the name.

Implements:

```rust
impl Clone for SessionSelector
impl Debug for SessionSelector
impl Display for SessionSelector
impl Eq for SessionSelector
impl From<SessionId> for SessionSelector
impl From<SessionName> for SessionSelector
impl FromStr for SessionSelector
impl PartialEq for SessionSelector
```

## struct `SessionStatus`

`src/kernel.rs`

```rust
pub struct SessionStatus {
    pub session: SessionRecord,
    pub place: Place<ActorState>,
    pub holder_absence: Option<HolderAbsence>,
}
```

A Session this node knows, with where it runs and what this node sees of it there, which
serialize beside the record's own fields.

- `session` — Durable Session metadata.
- `place` — Where it runs, with what its actor is doing when that is here.
- `holder_absence` — How the node that holds it is absent; none while it is there, or is this node.

Implements:

```rust
impl Serialize for SessionStatus
```

## struct `SettingsError`

`src/settings.rs`

```rust
pub struct SettingsError {
    pub table: String,
    pub message: String,
}
```

A configuration error attributed to the table that owns it.

- `table` — Owning table, including a name for endpoint and profile entries.
- `message` — Invalid field or relationship.

### `SettingsError::new`

```rust
pub fn new(table: impl Into<String>, message: impl ToString) -> Self
```

Attribute a parsing or validation failure to its table.

Implements:

```rust
impl Clone for SettingsError
impl Debug for SettingsError
impl Display for SettingsError
impl Error for SettingsError
impl Serialize for SettingsError
```

## enum `Startup`

`src/registry/startup.rs`

```rust
pub enum Startup {
    Running(std::sync::Arc<Registry>),
    First(Box<FirstStart>),
}
```

How a registry starts, as `Registry::open` finds what the store holds.

- `Running` — This node runs what the accepted registrations and its own record leave it.
- `First` — No registration is accepted yet: this node founds the Space, and registers its home first.

## struct `Status`

`src/kernel.rs`

```rust
pub struct Status {
    pub timezone: Tz,
    pub safe_mode: bool,
    pub profiles: Vec<ProfileName>,
    pub sessions: Vec<SessionStatus>,
    pub scheduler_stopped: Option<String>,
}
```

What the kernel executes on this node now.

- `timezone` — Owner's timezone from the selected configuration.
- `safe_mode` — Policy observed at the next Round boundary.
- `profiles` — Available profile names; endpoint credentials are never exposed.
- `sessions` — Every Session this node knows, as `Kernel::sessions` lists them.
- `scheduler_stopped` — Failure that stopped the Scheduler, if any.

Implements:

```rust
impl Serialize for Status
```

## enum `StoreError`

`src/ports/store/error.rs`

```rust
pub enum StoreError {
    EmptyCommit,
    Fenced {
        session: SessionId,
        binding: Binding,
        epoch: Epoch,
    },
    OutOfContact,
    AccountNotHeld {
        account: ChannelAccount,
        epoch: Epoch,
    },
    OutOfOrder {
        session: SessionId,
        expected: LogPos,
        got: LogPos,
    },
    Inbox(String),
    UnknownSession(SessionId),
    UnknownSchedule {
        session: SessionId,
        schedule: ScheduleId,
    },
    Blob(ContentHash),
    Evidence(ContentHash),
    Plan {
        hash: ContentHash,
        reason: String,
    },
    Artifact(ContentHash),
    UnknownGeneration(GenerationId),
    Backend(String),
}
```

A failed local storage operation or commit precondition of this node's store.

- `EmptyCommit` — A Commit must append at least one fact.
- `Fenced` — The tree is no longer held as the writer took it to be: another node holds it, or this one
  does again.
  - `session` — The Session written to.
  - `binding` — Who holds its tree.
  - `epoch` — The hold the writer took the tree to be in.
- `OutOfContact` — This node holds the tree, and has been out of contact for too long to write to it: another
  node may take it over.

  Nothing was written. Once contact is back, and no other node has the tree, the same write
  goes through.
- `AccountNotHeld` — This node does not hold the channel account in that hold: another node took it over, or this
  one let go of it. Nothing was written.
  - `account` — The account written to.
  - `epoch` — The hold the writer took the account to be in.
- `OutOfOrder` — The append would leave a gap or overwrite a fact.
  - `session` — Session being committed.
  - `expected` — Required next Log position.
  - `got` — Position supplied by the writer.
- `Inbox` — Input consumption does not match accepted facts.
- `UnknownSession` — The target Session does not exist.
- `UnknownSchedule` — A Session's facts name a schedule it never created.
  - `session` — Session whose commit names the schedule.
  - `schedule` — Schedule it never created.
- `Blob` — Immutable bytes are missing or do not match their address.
- `Evidence` — Recorded evidence is missing or does not match its address.
- `Plan` — A plan or one of its storage dependencies is missing or fails content verification.
  - `hash` — Address of the complete plan being restored.
  - `reason` — The missing dependency or invalid stored content.
- `Artifact` — Component bytes are missing or do not match their address.
- `UnknownGeneration` — A referenced registry record does not exist.
- `Backend` — The storage engine or filesystem operation failed.

### `StoreError::backend`

```rust
pub fn backend(reason: impl fmt::Display) -> Self
```

A failure of the storage engine or filesystem, as `reason` describes it.

Implements:

```rust
impl Clone for StoreError
impl Debug for StoreError
impl Display for StoreError
impl Error for StoreError
impl From<StoreError> for ChannelCallError
impl From<StoreError> for FetchError
impl From<StoreError> for KernelError
impl From<StoreError> for RegistryError
impl From<StoreError> for RegistryFault
impl From<StoreError> for ScheduleError
impl From<StoreError> for SubmitError
```

## enum `SubmitError`

`src/ports/store/error.rs`

```rust
pub enum SubmitError {
    Control(ControlError),
    Store(StoreError),
}
```

Why an operation that submits a command to the control plane failed.

- `Control` — This node has no decision of the control plane on the command.
- `Store` — This node's own store failed.

### `SubmitError::decision_unknown`

```rust
pub fn decision_unknown(&self) -> bool
```

Whether the command was taken, or may have been, and its decision is not known here.

Implements:

```rust
impl Clone for SubmitError
impl Debug for SubmitError
impl Display for SubmitError
impl Error for SubmitError
impl From<ControlError> for SubmitError
impl From<StoreError> for SubmitError
impl From<SubmitError> for KernelError
impl From<SubmitError> for RegistryError
```

## struct `TableDeclaration`

`src/registry.rs`

```rust
pub struct TableDeclaration {
    pub uses: Vec<Use>,
    pub affinities: Vec<Affinity>,
}
```

What one owner's tables say beyond their own settings: the invocations they configure, and
the nodes their entries name.

- `uses` — The configured invocations, which the registry admits.
- `affinities` — The `nodes` of each entry that writes them, which a registration checks against the
  Space's members.

Implements:

```rust
impl Default for TableDeclaration
```

## struct `TableOwner`

`src/registry.rs`

```rust
pub struct TableOwner {
    pub tables: &'static [ConfigTable],
    pub declare: fn(&serde_json::Value, &crate::KernelSettings) -> Result<TableDeclaration, crate::SettingsError>,
}
```

A host-owned group of tables and its pure declaration function.

- `tables` — Top-level tables exclusively owned by this component.
- `declare` — Parse the owned tables and project their configured invocations and node affinities.

  It reads the document alone, so it interprets a registered configuration the same way
  whenever it runs; whether the nodes it names are members is admission's to check.

## enum `Takeover`

`src/kernel/takeover.rs`

```rust
pub enum Takeover {
    Already,
    Done {
        holder: Holder,
        until: Option<DateTime<Utc>>,
    },
}
```

What came of the owner's request that this node take a tree over.

- `Already` — The tree was here already.
- `Done` — This node holds the tree now.
  - `holder` — The node that held it.
  - `until` — The time of the last thing here, from which the tree goes on; none when nothing of it
    was here.

Implements:

```rust
impl Clone for Takeover
impl Debug for Takeover
impl Eq for Takeover
impl PartialEq for Takeover
```

## struct `TakeoverCandidate`

`src/kernel/takeover.rs`

```rust
pub struct TakeoverCandidate {
    pub root: SessionName,
    pub until: Option<DateTime<Utc>>,
    pub obstacle: Option<HoldObstacle>,
}
```

A root whose tree this node can take over from the node that holds it.

- `root` — The root's name.
- `until` — The time of the last thing here, from which the tree would go on; none when nothing of it is
  here.
- `obstacle` — What keeps this node from going on with the tree; none when nothing does.

Implements:

```rust
impl Clone for TakeoverCandidate
impl Debug for TakeoverCandidate
impl Eq for TakeoverCandidate
impl PartialEq for TakeoverCandidate
```

## struct `Transcript`

`src/ports/composer.rs`

```rust
pub struct Transcript {
    pub summary: Option<String>,
    pub items: Vec<TranscriptItem>,
    pub round_ends: Vec<LogPos>,
    pub run_ends: Vec<(LogPos, RunEnd)>,
}
```

Model-facing projection of immutable Log facts.

- `summary` — Latest replacement for summarized history.
- `items` — Canonical messages still visible after that summary, in ascending Log position order.
- `round_ends` — Complete Round boundaries eligible for compaction, in ascending Log position order.
- `run_ends` — Run outcomes after the summary, in Log order; the composer decides how to describe them.

Implements:

```rust
impl Clone for Transcript
impl Debug for Transcript
impl Default for Transcript
```

## enum `TranscriptFact`

`src/ports/composer.rs`

```rust
pub enum TranscriptFact {
    Reply(CodeRef),
    CallResult,
    Input(Box<Event>),
    HolderChanged {
        from: NodeName,
        to: NodeName,
        cause: ArrivalCause,
    },
    RoamFailed {
        from: NodeName,
        to: NodeName,
        by: Option<SessionRef>,
        failure: RoamFailure,
    },
    NodeIntroduced(Box<Introduction>),
}
```

What a transcript item records.

- `Reply` — The Agent said something, in a reply this Provider code produced.
- `CallResult` — A call of the Agent came to a result.
- `Input` — The Session took an input.
- `HolderChanged` — The Session went on at another node from here on.
  - `from` — The node it was on.
  - `to` — The node it went on at.
  - `cause` — Why.
- `RoamFailed` — The root did not get to another node, and is where it was.
  - `from` — The node it is on.
  - `to` — The node it was to go to.
  - `by` — The root, when it decided to go; absent when the owner asked it to.
  - `failure` — What kept it.
- `NodeIntroduced` — Another node introduced itself, for the Agent to know it before a call runs there.

Implements:

```rust
impl Clone for TranscriptFact
impl Debug for TranscriptFact
```

## struct `TranscriptItem`

`src/ports/composer.rs`

```rust
pub struct TranscriptItem {
    pub pos: LogPos,
    pub message: Message,
    pub fact: TranscriptFact,
}
```

One canonical message and its immutable source.

- `pos` — Position of the originating fact.
- `message` — Canonical message used when resolving a plan reference.
- `fact` — What the fact is; the composer narrates its circumstances.

### `TranscriptItem::input`

```rust
pub fn input(&self) -> Option<&Event>
```

The input it records; none for anything else.

### `TranscriptItem::provider`

```rust
pub fn provider(&self) -> Option<CodeRef>
```

The Provider code that produced it, when it is a reply.

Implements:

```rust
impl Clone for TranscriptItem
impl Debug for TranscriptItem
```

## struct `TreeCopy`

`src/ports/store/lookup.rs`

```rust
pub struct TreeCopy {
    pub until: Option<DateTime<Utc>>,
    pub stopped: Option<String>,
}
```

This node's copy of a tree that another node holds: its root with every Session under it.

The copy follows its holder while the two are connected. What the holder did after the copy
ends is not known here.

- `until` — The time of the last commit the copy took; none before the first.
- `stopped` — Why the copy takes no further commit until the host restarts or the tree changes its holder;
  none while it follows.

Implements:

```rust
impl Clone for TreeCopy
impl Debug for TreeCopy
impl Eq for TreeCopy
impl PartialEq for TreeCopy
impl Serialize for TreeCopy
```

## enum `Unavailable`

`src/ports/store/control.rs`

```rust
pub enum Unavailable {
    Stopped {
        reason: String,
    },
    OutOfReach {
        missing: Vec<MissingNode>,
    },
}
```

Why the Space's control plane takes no command from this node.

Meanwhile the Sessions this node holds run on, delegating and archiving their children as
before, and this node's own registrations and secrets are written. Creating or archiving a
root, registering the shared intent, setting a Space secret, saving or changing a memory,
having a node join, removing a member and changing who votes fail with the reason this names.

- `Stopped` — This node's replica of the control plane stopped after a failure; it takes and applies
  nothing until the host restarts.
  - `reason` — Why it stopped.
- `OutOfReach` — This node misses nodes that it takes to decide its commands.
  - `missing` — The nodes it misses, at least one.

Implements:

```rust
impl Clone for Unavailable
impl Debug for Unavailable
impl Display for Unavailable
impl Eq for Unavailable
impl Error for Unavailable
impl From<Unavailable> for ControlError
impl PartialEq for Unavailable
impl Serialize for Unavailable
```

## enum `UnitChange`

`src/registry/changes.rs`

```rust
pub enum UnitChange {
    Plugin {
        name: PluginName,
        change: PluginChangeKind,
    },
    File {
        path: IntentPath,
        change: FileChangeKind,
    },
}
```

What a registration did to one unit of the intent.

- `Plugin` — A plugin changed.
  - `name` — The name it had once the registration stood; a removed plugin's is the one before.
  - `change` — What the registration did to it.
- `File` — A unit that is one file changed, in either scope.
  - `path` — Where the file is in the home.
  - `change` — What the registration did to it.

### `UnitChange::path`

```rust
pub fn path(&self) -> IntentPath
```

The path of the unit, as history, status and rewind name it.

Implements:

```rust
impl Clone for UnitChange
impl Debug for UnitChange
impl Serialize for UnitChange
```

## struct `Unobtained`

`src/ports/store/error.rs`

```rust
pub struct Unobtained {
    pub kind: super::ContentKind,
    pub hash: ContentHash,
    pub unreached: Vec<NodeName>,
}
```

Content this node lacks and obtained from no other member: none that answered holds it.

- `kind` — Which kind of content was asked for.
- `hash` — The address of the content this node lacks.
- `unreached` — The members that could not be asked or did not answer, by name; empty when every
  other member answered, or there is none.

Implements:

```rust
impl Clone for Unobtained
impl Debug for Unobtained
impl Display for Unobtained
impl Eq for Unobtained
impl Error for Unobtained
impl From<Unobtained> for FetchError
impl From<Unobtained> for RegistryError
impl PartialEq for Unobtained
```

## struct `UnservedUse`

`src/registry/status.rs`

```rust
pub struct UnservedUse {
    pub user: String,
    pub target: ConfigEntry,
    pub cause: Cause,
}
```

One current configured use that cannot be served by the selected exports.

- `user` — Configured consumer, such as `memory.embedding`.
- `target` — Configuration entry named by that consumer.
- `cause` — Why the selected exports cannot serve it.

Implements:

```rust
impl Serialize for UnservedUse
```

## struct `Use`

`src/registry.rs`

```rust
pub struct Use {
    pub user: String,
    pub target: UseTarget,
}
```

One configured caller and the invocation it requires.

- `user` — Human-readable caller, such as `profile default.reply`.
- `target` — The invocation this caller configures.

Implements:

```rust
impl Clone for Use
```

## enum `UseTarget`

`src/registry.rs`

```rust
pub enum UseTarget {
    Channel {
        name: String,
        plugin: PluginName,
        settings: crate::ChannelSettings,
    },
    Endpoint {
        endpoint: crate::Endpoint,
        need: Need,
    },
    Composer {
        profile: ProfileName,
        settings: crate::ComposerSettings,
    },
}
```

The configured invocation, preserving the facts its actual interface consumes.

- `Channel` — One connection's pure channel mapper and credential bindings.
  - `name` — Connection name in the channel table.
  - `plugin` — Registered plugin exporting the protocol mapper.
  - `settings` — Transport parameters and credential names.
- `Endpoint` — A model service and the behavior its consumer requires.
  - `endpoint` — Named service and its invocation parameters.
  - `need` — Required model interface and behavior.
- `Composer` — A profile's pure composer invocation.
  - `profile` — Profile owning these options, used to attribute repair.
  - `settings` — Plugin and invocation options.

Implements:

```rust
impl Clone for UseTarget
```

## enum `Verdict`

`src/registry.rs`

```rust
pub enum Verdict {
    Ok,
    Failed(Failure),
}
```

One completed invocation's verdict, before caller-specific result handling.

- `Ok` — The result passed its interface contract checks, including composer plan binding.
- `Failed` — A failed invocation; only attributable plugin faults affect health.

## struct `View`

`src/registry.rs`

```rust
pub struct View {
    pub exports: Exports,
    pub config: ActiveConfig,
    pub instructions: std::collections::BTreeMap<InstructionsFile, RegisteredUnit<RegisteredText>>,
    pub node: ActiveNode,
    pub environment: std::sync::Arc<crate::Environment>,
}
```

The one published snapshot of routing, registered configuration and standing instructions.

- `exports` — Derived invocation routes.
- `config` — Registered content and parsed kernel tables.
- `instructions` — Each file of standing instructions in effect on this node, with the registration that
  last changed it.

  They are as the registrations this node has followed through left them; which of them
  a Round reads is the Round's own matter.
- `node` — This node's own registered intent.
- `environment` — The variables in effect for the processes this node starts: the Space's, with the node's
  own laid over them.

### `View::endpoint_secrets`

`src/registry/secrets.rs`

```rust
pub fn endpoint_secrets(&self) -> impl Iterator<Item = (&str, &SecretName)>
```

Each endpoint in effect on this node that names a secret, with the secret, in endpoint
order.

### `View::variable_secrets`

`src/registry/secrets.rs`

```rust
pub fn variable_secrets(&self) -> impl Iterator<Item = (&VariableName, &SecretName)>
```

Each variable in effect on this node that names a secret, with the secret, in variable
order.

### `View::variables`

`src/registry/secrets.rs`

```rust
pub fn variables(&self) -> Vec<Variable>
```

The variables in effect on this node, each as a process started here was given it when
this view was built, in name order.

### `View::can_reply`

```rust
pub fn can_reply(&self, name: &ProfileName) -> bool
```

Whether a Session with the profile `name` finds a reply model it can use on this node.

## trait `Channel`

`src/ports/channel.rs`

```rust
pub trait Channel: Send + Sync
```

Opens accounts through one loaded, pure protocol mapper.

### `Channel::identify`

```rust
async fn identify(&self, settings: &ChannelSettings, code: CodeRef, store: Arc<dyn Store>) -> Result<Arc<dyn IdentifiedChannel>, ChannelCallError>
```

Ask the service which account `settings` reach, recording this mapper code for all calls.

Any node may ask, whether it holds the account or not, and learns that it can serve it.

## trait `ChannelAdapter`

`src/ports/channel.rs`

```rust
pub trait ChannelAdapter: Send + Sync
```

The connection of one account in one hold, using the same mapper code until it is stopped.

### `ChannelAdapter::pacing`

```rust
fn pacing(&self) -> Option<ChannelPacingGap>
```

The mapper's declared gap before each send; absent sends each as soon as it is ready.

### `ChannelAdapter::receive`

```rust
async fn receive(&self, protocol: Option<Value>, readings: mpsc::UnboundedSender<ChannelReading>, stop: CancellationToken) -> Result<(), ChannelCallError>
```

Receive arrivals without waiting for preparation; drain receipt acknowledgments on stop.

### `ChannelAdapter::fetch_file`

```rust
async fn fetch_file(&self, locator: &str) -> Result<Fetched<Vec<u8>>, ChannelCallError>
```

Fetch the file at an attachment's locator; an address from content outside the mapper's
origins is unavailable. Reads have no external effects.

### `ChannelAdapter::fetch_quote`

```rust
async fn fetch_quote(&self, locator: &str) -> Result<Fetched<Vec<ChannelQuotedMessage>>, ChannelCallError>
```

Fetch the messages at a quote's locator, in protocol order. Reads have no external effects.

### `ChannelAdapter::fetch_conversation_name`

```rust
async fn fetch_conversation_name(&self, locator: &str) -> Result<Fetched<String>, ChannelCallError>
```

Fetch the conversation name at a locator. Reads have no external effects.

### `ChannelAdapter::split`

```rust
async fn split(&self, message: Outgoing<FileData>) -> Result<Vec<Outgoing<FileData>>, ChannelCallError>
```

Lay out all content as ordered protocol messages; at least one, none empty.

### `ChannelAdapter::send`

```rust
async fn send(&self, target: &str, message: &Outgoing<FileData>) -> Result<ChannelSent, ChannelCallError>
```

Send once without internal retries, retaining evidence for the returned outcome.

### `ChannelAdapter::commands`

```rust
async fn commands(&self, commands: &[ChannelCommand]) -> Result<(), ChannelCallError>
```

Offer the host's commands in the protocol's menus.

### `ChannelAdapter::respond`

```rust
async fn respond(&self, handle: &str, text: Option<&str>) -> Result<(), ChannelCallError>
```

Answer an accepted message after its receipt acknowledgment completes.

### `ChannelAdapter::activity`

```rust
async fn activity(&self, target: &str, shown: Option<&str>, update: &ChannelActivityUpdate) -> Result<Option<String>, ChannelCallError>
```

Create, refresh, rewrite or remove a Run's view; returns the protocol's ID for it, if the
protocol gives one.

### `ChannelAdapter::presence`

```rust
async fn presence(&self, target: &str) -> Result<(), ChannelCallError>
```

Show in `target` that the Agent is working, when the protocol can; nothing is kept.

### `ChannelAdapter::open_conversation`

```rust
async fn open_conversation(&self, beside: &str, session: &[String]) -> Result<Option<String>, ChannelCallError>
```

Open a child Session's own conversation beside `beside`, returning its ID.

`None` when the mapper knows the protocol cannot open one there; a protocol's refusal is an
error.

### `ChannelAdapter::close_conversation`

```rust
async fn close_conversation(&self, target: &str) -> Result<(), ChannelCallError>
```

Put away a conversation opened for a child Session once that Session is archived.

## trait `ChannelHold`

`src/ports/channel.rs`

```rust
pub trait ChannelHold: Send + Sync
```

This node's hold of a channel account, by which it speaks to the service for the account.

Only the node that has one does, and only while it is in contact with the rest of its Space.

### `ChannelHold::may_send`

```rust
async fn may_send(&self) -> Result<(), NotSent>
```

Wait until this node may send the service a request.

It may at once unless it has been out of contact for too long; then it waits until contact
is back. Fails when the hold ends meanwhile, or the connection is to stop.

### `ChannelHold::suspended`

```rust
async fn suspended(&self) -> ()
```

Resolve once this node may send nothing for now, so nothing should stay open to the service.

## trait `Clock`

`src/ports/clock.rs`

```rust
pub trait Clock: Send + Sync
```

Time boundary used for reminders and observation, never Log ordering.

### `Clock::now`

```rust
fn now(&self) -> DateTime<Utc>
```

Current UTC instant; local time is derived using the owner's configured zone.

## trait `Composer`

`src/ports/composer.rs`

```rust
pub trait Composer: Send + Sync
```

Pure policy boundary: identical inputs must produce identical plans.

### `Composer::compose`

```rust
async fn compose(&self, options: &crate::ComposerOptions, input: &ComposeInput) -> Result<Composition, Failure>
```

Select, order and budget content using options already checked against this code.

## trait `ContextSource`

`src/ports/context.rs`

```rust
pub trait ContextSource: Send + Sync
```

Supplies the memories offered for a Round; never called in safe mode or without the
owner's context.

### `ContextSource::contribute`

```rust
async fn contribute(&self, query: &ContextQuery) -> Result<OfferedMemories, ContextError>
```

Stop external waits on cancellation, then finish any local write before returning.

## trait `Decision`

`src/ports/decision.rs`

```rust
pub trait Decision: Send + Sync
```

Typed judgments consumed by host policies, independently of Session completion.

### `Decision::decide`

```rust
async fn decide(&self, settings: &ProviderSettings, state: String, questions: Vec<Question>) -> Result<Vec<Answer>, Failure>
```

Evaluate each question against the same state; answers follow question order.

## trait `Embedding`

`src/ports/embedding.rs`

```rust
pub trait Embedding: Send + Sync
```

Embedding boundary consumed by host memory, independently of completion.

### `Embedding::embed`

```rust
async fn embed(&self, settings: &ProviderSettings, inputs: Vec<String>) -> Result<Vec<Vec<f32>>, Failure>
```

Embed texts in input order; credentials are never persisted with settings.
Return one nonempty, finite vector per input, all with the same width.

## trait `IdentifiedChannel`

`src/ports/channel.rs`

```rust
pub trait IdentifiedChannel: Send + Sync
```

An account the service answered for, over which nothing is sent yet.

### `IdentifiedChannel::identity`

```rust
fn identity(&self) -> ChannelIdentity
```

The account.

### `IdentifiedChannel::connect`

```rust
fn connect(&self, hold: Arc<dyn ChannelHold>) -> Arc<dyn ChannelAdapter>
```

The account's connection in `hold`, by which every request of it goes.

## trait `Lifecycle`

`src/ports/runtime.rs`

```rust
pub trait Lifecycle: Send + Sync
```

Component lifecycle shared by all exported interfaces.

### `Lifecycle::probe`

```rust
async fn probe(&self) -> Result<(), Failure>
```

Run a local self-check without contacting external services.

## trait `Provider`

`src/ports/provider.rs`

```rust
pub trait Provider: Send + Sync
```

Completion boundary. Implementations own timeouts and per-invocation state.

### `Provider::complete`

```rust
async fn complete(&self, settings: &ProviderSettings, request: ProviderRequest, record: Option<Recording>) -> Result<Answered, StoreError>
```

Complete a frozen request; the transport resolves credentials from the settings.

With `record`, the service's response is recorded there before it is decoded, and the
answer names that record; failing to record it is a store error, not an answer. Dropping
the future cancels local work.

## trait `RemoteNodes`

`src/ports/remote.rs`

```rust
pub trait RemoteNodes: Send + Sync
```

The Space's other nodes, as the Sessions here work on them from afar.

### `RemoteNodes::introduction`

```rust
async fn introduction(&self, node: NodeId) -> Result<Introduction, IntroductionError>
```

Ask `node` to introduce itself, which changes nothing there.

### `RemoteNodes::call`

```rust
async fn call(&self, node: NodeId, call: &RemoteCall) -> Result<Result<StoredOutcome, RemoteCallError>, StoreError>
```

Have `node` run `call` as if the Agent were there, and wait for what it came to.

What the outcome names is in this node's store when this returns; it fails when the store
cannot take it. Dropping the future gives the call up, and `node` stops it
once it hears of that.

### `RemoteNodes::cancel`

```rust
async fn cancel(&self, node: NodeId, session: SessionId) -> Option<CancelAnswer>
```

Have `node`, which holds `session`, cancel the Run going there, as
`Kernel::serve_cancel` does.

None when no answer came soon: whether the Run goes on is not known then.

## trait `Runtime`

`src/ports/runtime.rs`

```rust
pub trait Runtime: Send + Sync
```

Compile and describe component bytes without knowing registry identities or routing.

### `Runtime::load`

```rust
async fn load(&self, artifact: &[u8], settings: &PluginSettings) -> Result<Loaded, LoadError>
```

Load the component and validate its imports and configuration.

## trait `Secrets`

`src/ports/secrets.rs`

```rust
pub trait Secrets: Send + Sync
```

A node's secrets store, as the readers of secrets see it.

The store alone opens secrets, and publishes the whole set this node can open whenever it
changes. A reader takes the set as it is when it reads, so a value the owner replaces is used
from the next read on, without a registration or a restart.

### `Secrets::subscribe`

```rust
fn subscribe(&self) -> watch::Receiver<Arc<OpenSecrets>>
```

Follow the published set; the receiver starts at the latest one.

### `Secrets::current`

```rust
fn current(&self) -> Arc<OpenSecrets>
```

The set as last published.

## trait `Store`

`src/ports/store.rs`

```rust
pub trait Store: Send + Sync
```

Persistence boundary; only the owning actor may commit its state.

### `Store::node`

```rust
fn node(&self) -> NodeRef
```

This node, as it was when the store opened; read without waiting.

### `Store::safe_mode`

```rust
async fn safe_mode(&self) -> Result<bool, StoreError>
```

Whether the next Round uses only the lifeline.

### `Store::set_safe_mode`

```rust
async fn set_safe_mode(&self, enabled: bool) -> Result<(), StoreError>
```

Kernel-owned update, observed at the next Round boundary.

### `Store::log_changes`

```rust
fn log_changes(&self) -> SessionChanges
```

The Sessions whose Log gets entries from now on.

### `Store::inbox_changes`

```rust
fn inbox_changes(&self) -> SessionChanges
```

The Sessions whose Inbox gets an input from now on, whoever wrote it.

Whoever writes an input does nothing more: the kernel hears of it here and has the
Session's actor look at its Inbox.

### `Store::tree_changes`

```rust
fn tree_changes(&self) -> SessionChanges
```

The trees that get a commit or an input from now on, each by its root, whichever node did
that.

Whoever goes by what a tree does next, or by its schedules, hears of it here: that follows
from its Logs and Inboxes alone.

### `Store::sessions`

```rust
async fn sessions(&self) -> Result<Vec<KnownSession>, StoreError>
```

Every Session this node knows, archived ones included, read in one transaction: those it
holds, and its copies of those that other nodes hold.

### `Store::elsewhere`

```rust
async fn elsewhere(&self, id: SessionId) -> Result<Option<Elsewhere>, StoreError>
```

Where a Session is, when another node holds it; none when this node does.

Fails with `UnknownSession` when this node has no such Session.

### `Store::session`

```rust
async fn session(&self, id: SessionId) -> Result<Option<SessionRecord>, StoreError>
```

Read a Session's effective view: its committed row with its pending commands applied, read
in one transaction.

Readers outside the Session see it; the Session's actor and Rounds read the committed view.

### `Store::committed_session`

```rust
async fn committed_session(&self, id: SessionId) -> Result<Option<SessionRecord>, StoreError>
```

Read a Session's committed view, the row its own Log and recorded facts give; the actor
reads it after consuming the commands acting on the Session.

### `Store::committed_lineage`

```rust
async fn committed_lineage(&self, id: SessionId) -> Result<(SessionRecord, Vec<SessionRecord>), StoreError>
```

Read a Session's committed view and its ancestors', nearest first, in one transaction.

It is what a Round samples, so its permissions narrow along one state of the tree.

### `Store::profiles_in_use`

```rust
async fn profiles_in_use(&self) -> Result<BTreeMap<ProfileName, Vec<SessionName>>, StoreError>
```

The profiles that Rounds of the unarchived Sessions this node knows may read from now on,
each with the Sessions that name it.

They are read in one transaction, whichever node holds the Sessions. A Session names one in
its committed view, and in each that view becomes as the Session consumes its pending
commands, a prefix at a time.

### `Store::profiles_in_tree`

```rust
async fn profiles_in_tree(&self, root: SessionId) -> Result<BTreeMap<ProfileName, SessionName>, StoreError>
```

The profiles that the tree of `root` uses as this node has it, each with one of the Sessions
that use it; those that the commands waiting here name count too.

### `Store::look_up`

```rust
async fn look_up(&self, selector: &SessionSelector) -> Result<Result<SessionRecord, SessionLookupError>, StoreError>
```

Find the one of `Store::sessions` that `selector` names, or why there is none, read in
one transaction.

A name finds an unarchived Session, and an ID one that is archived too, whichever node holds
it.

A name that only archived Sessions had fails with `Archived`, and so does the ID of a root
that was archived before this node had a row for it. Anything else is `Unknown`.

### `Store::session_by_name`

```rust
async fn session_by_name(&self, name: &str) -> Result<Option<SessionRecord>, StoreError>
```

The unarchived Session called `name`, in its effective view.

### `Store::children`

```rust
async fn children(&self, parent: SessionId) -> Result<Vec<SessionRecord>, StoreError>
```

The unarchived Sessions this one delegated to, in creation order and effective view.

### `Store::control_plane`

```rust
async fn control_plane(&self) -> Result<ControlPlane, StoreError>
```

How far this node has applied the Space's control plane.

### `Store::applied`

```rust
fn applied(&self) -> watch::Receiver<Option<u64>>
```

The index of the last log entry this node applied; none before the first.

It changes after every transaction that applies the control plane here, whichever node
sent the commands: whoever follows the control plane waits on it and reads the store
again.

### `Store::contact`

```rust
fn contact(&self) -> watch::Receiver<Contact>
```

Which nodes of the Space are in contact, as this node can tell now and from now on.

### `Store::absences_heard_of`

```rust
async fn absences_heard_of(&self, main: Option<SessionId>) -> Result<Vec<(SessionRecord, AbsenceId)>, StoreError>
```

The absences that roots on this node have heard of, each root with the latest one of each
node: it was told of it, or went on here for it.

`main` alone is told that a node is gone.

### `Store::until_in_contact`

```rust
async fn until_in_contact(&self) -> Result<(), StoreError>
```

Wait until this node may write to the trees it holds, which it may unless it is out of
contact for too long.

### `Store::create_root`

```rust
async fn create_root(&self, command: CommandId, root: NewRoot, if_taken: IfTaken) -> Result<SessionId, SubmitError>
```

Have the control plane give a root name a Session, and read which root the request was
given.

When an unarchived root holds the name, `if_taken` says whether that root is the one
given or `root` is listed under a numbered name. A listed root starts on this node, in its
default working directory, and has its row when this returns.

`command` identifies the request. Sent again, it changes nothing and reads the root the
first decision gave. That root may be one another node holds, or archived by now.

### `Store::given_root`

```rust
async fn given_root(&self, command: CommandId) -> Result<Option<SessionId>, StoreError>
```

The root that the request `command` to create one was given; none when no such request was
decided, as far as this node knows.

### `Store::default_working_dir`

```rust
fn default_working_dir(&self) -> WorkingDir
```

Where a Session works that starts on this node, or comes to it from another, until the owner
says otherwise.

### `Store::arrival`

```rust
async fn arrival(&self, session: SessionId) -> Result<Option<Arrival>, StoreError>
```

How the tree of `session` came to this node since the Session's Log was last written.

None when it was written last in the hold the tree is in now, or the Session was created in
it. A takeover since then counts before a roam after it: what the node it took the tree from
had done may be missing from the Log.

### `Store::roam_obstacle`

```rust
async fn roam_obstacle(&self, root: SessionId, to: NodeId) -> Result<Option<RoamObstacle>, StoreError>
```

What stands in the way now of the tree of `root`, which this node holds, going to `to`; none
when it can go.

`to` says itself whether it can hold the tree, going by what this node says the tree uses.

### `Store::prepare_holder`

```rust
async fn prepare_holder(&self, root: SessionId, to: NodeId) -> Result<Option<RoamFailure>, StoreError>
```

Have `to` ready to hold the paused tree of `root`; why it is not, none when it is.

`to` gets some time to receive every commit to the tree and every input that waits here for
it, and then says whether it can hold the tree as it has it, with the inputs it accepted
itself.

### `Store::change_holder`

```rust
async fn change_holder(&self, command: CommandId, root: SessionId, held: Epoch, to: NodeId, cause: HolderChangeCause) -> Result<HolderChangeOutcome, StoreError>
```

Have the control plane give the tree of `root` to `to`, as `command`, unless the hold `held`
has ended.

It returns once what became of the tree is certain, however long that takes: a command whose
decision does not reach this node may still take effect, so it is withdrawn first.

### `Store::withdraw_holder_change`

```rust
async fn withdraw_holder_change(&self, command: CommandId) -> Result<HolderChangeOutcome, StoreError>
```

Withdraw `command`, which may have been handed over by `Store::change_holder` before a
restart; what became of the tree, as that one returns it.

### `Store::prepare_takeover`

```rust
async fn prepare_takeover(&self, root: SessionId) -> Result<BeforeTakeover, StoreError>
```

How the tree of `root` stands for being taken over by this node, whose copy first takes what
more of it the connected members have.

It takes nothing when this node holds the tree, or the tree can come by itself. Either may
come to be so while it takes some, and that is the answer then. A copy that stopped stays
where it is.

### `Store::take_over`

```rust
async fn take_over(&self, command: CommandId, root: SessionId, held: Epoch, by: TakeoverBy) -> Result<Result<(), SessionArchived>, SubmitError>
```

Have the control plane give the tree of `root` to this node, which `by` allows, unless the
hold `held` has ended, or answer that the root is archived.

Once this returns, that hold has ended, or `by` allows it no more. This node holds the tree
then, unless another change of its holder came first or the node that holds it is back. A
decision that does not reach this node may still make it the holder later.

`command` identifies the request. Sent again, by this node or another, it changes nothing:
the tree is where the first decision and those after it left it, be it in the hold `held`.

### `Store::archive`

```rust
async fn archive(&self, top: SessionId, by: Option<SessionRef>, at: DateTime<Utc>) -> Result<Result<(), SessionArchived>, SubmitError>
```

Archive a Session with its unarchived subtree, or answer that it was archived already.

The control plane archives a root, whichever node holds it, and this node a child it holds.
Once this returns, each Session of the subtree is archived and its name is free, and the
node that holds the tree has given each its halt, or does as it applies the archive. The
halt of a root comes from the control plane, any other's from its parent, whoever asked for
the archive, and each says that `by` did, or the owner when there is none. Only the owner
archives a root.

A root this node knows to be archived is answered without the control plane.

### `Store::halted`

```rust
async fn halted(&self, top: SessionId, halt: EventId) -> Result<Vec<SessionRef>, StoreError>
```

The Sessions of the subtree under `top` that this node gave the halt that `top` was given as
`halt`, `top` first; the halt of an archive too.

A halt is a recorded fact, so this reads the same at any later time. The node that holds the
tree has given it to each Session it halts once `top` has it.

### `Store::halt_waits`

```rust
async fn halt_waits(&self, session: SessionId) -> Result<bool, StoreError>
```

Whether a halt waits in the Session's Inbox.

It waits from the transaction that wrote it until the Session's actor consumes it, which it
does only between Runs: once none waits, every Run a halt stopped has ended.

### `Store::log`

```rust
async fn log(&self, session: SessionId, after: Option<LogPos>) -> Result<Vec<Entry>, StoreError>
```

Read immutable facts in structural order after an optional position.

Fails with `UnknownSession` when this node has no such Session, or has it no more: one
created here after another node had taken its tree over goes with what was left out.

### `Store::log_before`

```rust
async fn log_before(&self, session: SessionId, before: Option<LogPos>, limit: usize) -> Result<Vec<Entry>, StoreError>
```

Read at most `limit` entries immediately before `before`, or before the end without it, in
structural order; fewer means the read reached the start of the Log.

### `Store::child_state`

```rust
async fn child_state(&self, child: SessionId) -> Result<ChildState, StoreError>
```

Fold a child's unconsumed inputs, then its Log, newest first through `ChildStateFold`,
reading only as far back as the fold needs.

### `Store::commit`

```rust
async fn commit(&self, session: SessionId, commit: Arc<Commit>) -> Result<CommitOutcome, StoreError>
```

Atomically append facts and consume their Inbox inputs after checking ownership and
positions.

Fails with `StoreError::OutOfContact` while this node may not write to the trees it holds.

While a halt waits, also in the commit that consumes it, the Session starts nothing: a
commit that creates a child or sends a message or delegation is rejected as `Halted`, and
any other is written without its boundaries. Otherwise a child a fact creates gets its row
from that creation record before any delivery, so a delegation's message reaches it in the
same commit.

### `Store::plan`

```rust
async fn plan(&self, hash: &ContentHash) -> Result<ContextPlan, StoreError>
```

Restore a recorded request plan and verify its complete content address.

### `Store::consumed_message`

```rust
async fn consumed_message(&self, account: &ChannelAccount, conversation: &str, message: &str) -> Result<Vec<ConsumedMessage>, StoreError>
```

Find where the message with this protocol ID, from this conversation of `account`, was
consumed, in each Session that was given it.

Commands recorded as inputs, such as backtracks, never match.

### `Store::accept`

```rust
async fn accept(&self, events: &[Event], connection: Option<&ConnectionWrite>) -> Result<Vec<Accepted>, StoreError>
```

Atomically accept Events with a connection's state, and with what the connection is done
with, if anything.

A halt given to the Session at the top of a subtree goes to every Session under it in the
same transaction on the node that holds the tree, so the subtree stops as one.

An Event for a Session another node holds waits here, is handed to that node, and leaves
once this node's copy shows it consumed; one that node refuses leaves too.

Returns how each Event was accepted, in input order. One that is refused is not written, and
everything else commits all the same. Accepting an update key twice is an error: the
connection checks it before preparing. Fails with `StoreError::AccountNotHeld` when this
node does not hold the channel account in the hold that the connection names.

### `Store::pending`

```rust
async fn pending(&self, session: SessionId) -> Result<Vec<Event>, StoreError>
```

Read unconsumed inputs in acceptance order.

### `Store::schedules`

```rust
async fn schedules(&self, session: Option<SessionId>) -> Result<Vec<Schedule>, StoreError>
```

The schedules of every unarchived Session, or of one, in their effective view.

That is the committed rows with the owners' pending cancels and the pending reminders
applied.

### `Store::schedules_given_here`

```rust
async fn schedules_given_here(&self) -> Result<Vec<Schedule>, StoreError>
```

The schedules of unarchived Sessions whose reminders this node gives, in their effective
view.

They are those of the Sessions it holds, and of those whose node is gone for so long that it
gives none. Several nodes may give one then, under one identity.

### `Store::registry`

```rust
async fn registry(&self) -> Result<RegistryState, StoreError>
```

Read the accepted registrations and this node's references, restored at startup.

### `Store::register`

```rust
async fn register(&self, command: CommandId, registration: &Registration) -> Result<RegistrationDecision, SubmitError>
```

Offer `registration` to the control plane as `command`; returns how it was decided.

Nothing changes on this node: it follows through an accepted registration with
`Store::follow`. A command offered again changes nothing and reads its first decision.
The content the registration names goes to the member that decides it first. Fails with
`StoreError::Artifact` or `StoreError::Blob` when this node does not hold that
content, and with `ControlError` when no decision on it reached this node.

### `Store::registration_decision`

```rust
async fn registration_decision(&self, command: CommandId) -> Result<Option<RegistrationDecision>, StoreError>
```

How the control plane decided the registration offered as `command`; none when it
decided no such command.

### `Store::unfollowed`

```rust
async fn unfollowed(&self) -> Result<Vec<Registration>, StoreError>
```

The registrations accepted after the last one this node followed through, in order.

### `Store::follow`

```rust
async fn follow(&self, write: &FollowWrite) -> Result<(), StoreError>
```

Atomically write what one follow changes on this node.

Fails unless it goes through an accepted registration after the last this node followed
through.

### `Store::record_node_registration`

```rust
async fn record_node_registration(&self, registration: &NodeRegistration) -> Result<(), StoreError>
```

Atomically record a registration of this node's own intent, which the control plane
does not see.

Fails unless it is this node's, and its number the one after the node's latest.

### `Store::promote`

```rust
async fn promote(&self, generation: GenerationCode) -> Result<(), StoreError>
```

Record that a generation on trial is healthy on this node with the code it runs, keeping
its rollback target.

### `Store::activate`

```rust
async fn activate(&self, change: &ActivationWrite) -> Result<(), StoreError>
```

Atomically move this node's references, start the trials the moves bring, and record
attributable failures and a notice.

### `Store::retain_artifacts`

```rust
async fn retain_artifacts(&self, hashes: &std::collections::HashSet<ContentHash>) -> Result<(), StoreError>
```

Remove every component file but `hashes` and those the store keeps for a registration
whose command is neither rejected nor followed through on this node yet.

### `Store::fetch_artifact`

```rust
async fn fetch_artifact(&self, hash: &ContentHash, wait: FetchWait) -> Result<Vec<u8>, FetchError>
```

Read component bytes by address, asking the other members when this node lacks them.

Bytes another member gives count only once they match `hash`, and are stored before they
are returned; a member that gives other bytes is passed over. `wait` says whether
members this node does not reach are waited for. Fails with `FetchError::Unobtained`
when no member gave the bytes.

### `Store::held_artifact`

```rust
async fn held_artifact(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, StoreError>
```

The component bytes this node itself holds at `hash`; none when it holds none that match
the address. No other member is asked.

### `Store::put_artifact`

```rust
async fn put_artifact(&self, bytes: &[u8]) -> Result<ContentHash, StoreError>
```

Persist immutable component bytes separately from removable history blobs.

### `Store::artifact`

```rust
async fn artifact(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError>
```

Read component bytes this node is to hold itself, such as those it just built; fails
with `StoreError::Artifact` when it holds none that match the address.

### `Store::put_blob`

```rust
async fn put_blob(&self, bytes: &[u8]) -> Result<ContentHash, StoreError>
```

Persist content the Agent or the owner may read by path, such as an attachment, an image
or a long tool result, before recording its content address.

### `Store::fetch_blob`

```rust
async fn fetch_blob(&self, hash: &ContentHash, wait: FetchWait) -> Result<Vec<u8>, FetchError>
```

Read blob bytes by address, asking the other members when this node lacks them.

Bytes another member gives count only once they match `hash`, and are stored before they
are returned; a member that gives other bytes is passed over. `wait` says whether
members this node does not reach are waited for. Fails with `FetchError::Unobtained`
when no member gave the bytes.

### `Store::held_blob`

```rust
async fn held_blob(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, StoreError>
```

The blob bytes this node itself holds at `hash`; none when it holds none that match the
address. No other member is asked.

### `Store::get_blob`

```rust
async fn get_blob(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError>
```

Read blob bytes this node is to hold itself, such as a local attachment; fails with
`StoreError::Blob` when it holds none that match the address.

### `Store::blob_path`

```rust
fn blob_path(&self, hash: &ContentHash) -> PathBuf
```

This node's path of a blob, which the Agent reads with its tools; the file holds the bytes
as written.

### `Store::put_evidence`

```rust
async fn put_evidence(&self, bytes: &[u8]) -> Result<ContentHash, StoreError>
```

Persist evidence of a mapper call, such as its record or a response it read, addressed by
its bytes; nothing reads it by path.

### `Store::evidence`

```rust
async fn evidence(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError>
```

Read evidence and verify it matches its address.

## trait `Tool`

`src/ports/tool.rs`

```rust
pub trait Tool: Send + Sync
```

A capability the host implements; plugins' tools reach dispatch through their exports.

### `Tool::spec`

```rust
fn spec(&self) -> ToolSpec
```

Model-facing contract, frozen into the Round's plan.

### `Tool::code`

```rust
fn code(&self) -> NativeCode
```

The host code implementing the invocation.

### `Tool::uses_machine`

```rust
fn uses_machine(&self) -> bool
```

Whether what a call does or answers depends on the node it runs on: on its files, its
programs or its home.

A call of such a tool can name another node of the Space to run on. It runs there as any
call does; only the further calls that its result suggests have to name that node, which
`CallContext::node` gives.

### `Tool::call`

```rust
async fn call(&self, ctx: CallContext, args: serde_json::Map<String, serde_json::Value>) -> Outcome
```

Execute a call whose disclosure and arguments dispatch has already checked.

The arguments fit the tool's schema, with optional properties given as null removed.
Respond to cancellation and wait until started work is quiescent before returning.
Pageable results should fit `ctx.result_budget` and explain how to continue.

### `Tool::interrupted_call`

```rust
async fn interrupted_call(&self, _call: CallId, _args: serde_json::Map<String, serde_json::Value>) -> Option<Outcome>
```

What `call` came to, when it was cut off before that was recorded; none when nothing says.

A tool whose effects leave a record of the call answers from it as `Tool::call` would
have, and changes nothing. `args` are what the call was given. The kernel asks for a call
that started, or may have at a node the tree was taken over from, and is not read-only. It
settles one without an answer as unknown.

## trait `Tools`

`src/ports/runtime.rs`

```rust
pub trait Tools: Send + Sync
```

A plugin's tools interface, independent of the registry-assigned code identity.

### `Tools::call`

```rust
async fn call(&self, ctx: CallContext, spec: &ToolSpec, args: serde_json::Map<String, serde_json::Value>) -> Outcome
```

Execute a declared tool and wait for any started work to become quiescent on cancellation.

## fn `builtin_tool_specs`

`src/builtin.rs`

```rust
pub fn builtin_tool_specs() -> Result<Vec<ToolSpec>, SchemaError>
```

The declarations of the kernel's own tools, for whoever declares every tool of a host.

## fn `described`

`src/registry/health.rs`

```rust
pub fn described(code: PluginCode, factory: Option<ContentHash>) -> String
```

Names a plugin's code for the model and the owner, saying which host shipped factory code.

It reads `registration 15`, `this host's factory code`, or `another host's factory code with
the settings of registration 15`.

`factory` is this host's factory code for the plugin, absent when it ships none.

## fn `fork_notice`

`src/fork.rs`

```rust
pub fn fork_notice(parts: &[ForkPart], unread: &[(SessionName, Event)], plans: &std::collections::HashMap<ContentHash, ContextPlan>, record: ForkRecord, path: &str) -> Option<ForkNotice>
```

What the root is told of a fork: of `parts`, its own first, and of the `unread` inputs; none
when there is nothing to tell.

`unread` holds what no Session had taken yet, with the Session each is for. `plans` are those
that the entries name, by which a call is told with the arguments its tool requires. All of it
is in `record`, whose items can be read at `path`.

## fn `name_list`

`src/phrase.rs`

```rust
pub fn name_list(names: impl IntoIterator<Item = impl Display>) -> String
```

`names` as one phrase: "`a`", "`a` and `b`", or "`a`, `b` and `c`".

## fn `one_line`

`src/phrase.rs`

```rust
pub fn one_line<'a>(texts: impl IntoIterator<Item = &'a str>, max: usize) -> String
```

The words of `texts`, joined by single spaces, on one line of at most `max` characters, which
ends in `…` when it is cut.

No more is read than the line takes, however long the texts are.

## fn `parse_table`

`src/settings.rs`

```rust
pub fn parse_table<T: DeserializeOwned>(document: &serde_json::Value, table: &str) -> Result<T, SettingsError>
```

Parse one owner's table without interpreting other tables.

## fn `plugin_settings`

`src/registry/configuration.rs`

```rust
pub fn plugin_settings(document: &serde_json::Value) -> Result<std::collections::BTreeMap<PluginName, PluginSettings>, crate::SettingsError>
```

Parse plugin settings using the same ownership boundary as registration.

## fn `required_arguments`

`src/phrase.rs`

```rust
pub fn required_arguments<'a>(plan: &enco_core::ContextPlan, tool: &str, arguments: &'a serde_json::Map<String, serde_json::Value>) -> Vec<std::borrow::Cow<'a, str>>
```

What a call of `tool` was given for each argument the tool requires, in the order in which
`plan` lists them; what else it was given is left out.

## fn `why_missing`

`src/ports/store/control.rs`

```rust
pub fn why_missing(missing: &[MissingNode]) -> String
```

Why this node cannot count on `missing`, as clauses that go on after a colon.

## type `CancelAnswer`

`src/ports/remote.rs`

```rust
pub type CancelAnswer = Result<bool, String>;
```

What a node answers that is asked to cancel the Run of a Session it holds: whether there was
one, or the failure that stopped the Session.

## type `ComposerOptions`

`src/profile.rs`

```rust
pub type ComposerOptions = serde_json::Map<String, serde_json::Value>;
```

A profile's composer options: a JSON object whose shape the composer's schema declares.

## const `CHANNEL_MAX_BACKOFF`

`src/limits.rs`

```rust
pub const CHANNEL_MAX_BACKOFF: std::time::Duration = _;
```

The longest wait between attempts of a channel operation, and how long a socket must stay open
before its reconnect skips the wait.

## const `CHANNEL_UNANSWERED_MAX`

`src/limits.rs`

```rust
pub const CHANNEL_UNANSWERED_MAX: std::time::Duration = _;
```

How long reading from a channel's service may go on failing, attempt after attempt, before this
node counts as one that cannot serve the account.

## const `ENDPOINT_TABLE`

`src/settings.rs`

```rust
pub const ENDPOINT_TABLE: crate::ConfigTable = _;
```

Named endpoint entries: `[endpoint.<name>]`.

## const `ENV_TABLE`

`src/environment.rs`

```rust
pub const ENV_TABLE: crate::ConfigTable = _;
```

One entry per variable: `[env]`. `NAME = "text"` sets the text, and
`NAME = { secret = "<name>" }` the value of a secret.

It cannot register `ENCO_HOME`, which the host sets on every process.

## const `IMAGE_MAX_BYTES`

`src/limits.rs`

```rust
pub const IMAGE_MAX_BYTES: u64 = _;
```

Maximum original bytes accepted for one image.

## const `PLUGIN_SETTINGS_TABLE`

`src/registry/configuration.rs`

```rust
pub const PLUGIN_SETTINGS_TABLE: ConfigTable = _;
```

The registry owns the named settings sections of plugins.

## const `PROFILE_TABLE`

`src/settings.rs`

```rust
pub const PROFILE_TABLE: crate::ConfigTable = _;
```

Named profile entries: `[profile.<name>]`.

## const `RECENT_REGISTRATIONS`

`src/registry/status.rs`

```rust
pub const RECENT_REGISTRATIONS: usize = 5;
```

The bounded registration history shown with current state.

## const `TRIAL_CALLS`

`src/limits.rs`

```rust
pub const TRIAL_CALLS: u32 = 5;
```

Successful trial calls required before a generation becomes a rollback target.
