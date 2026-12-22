<!-- Generated from rustdoc by `cargo xtask docs`. Do not edit. -->
# crate `enco_kernel`

`src/lib.rs`

Session execution through explicit ports.

- enum `Accepted` — Whether an Event was newly accepted.
- struct `AcceptedIntent` — Accepted changes and the content they brought; identities derive from registrations, so every node agrees on them.
- struct `Activation` — One reference on this node and where its code came from.
- struct `ActivationWrite` — Recovery and aligning move this node's references; neither creates new intent.
- struct `Active` — The code that runs under one name in ordinary operation.
- struct `ActiveConfig` — The active configuration generation: registered content plus the declarations derived from it.
- struct `ActiveNode` — This node's own registered intent as its Rounds and the processes it starts read it.
- struct `Affinity` — The `nodes` a configuration entry writes, attributed to the entry's table, such as `endpoint.local` or `channel.telegram`.
- enum `Answer` — Finite probabilities in [0, 1], or a refusal for this question. Choice and score distributions follow label order and sum to one, allowing rounding.
- struct `Answered` — How a completion call ended, with the recorded call that decoded the service's response.
- enum `ArtifactSource` — Newly built bytes or a content address already known to the store.
- struct `Behind` — Why this node stays where it is while a later registration is accepted.
- struct `BoundComposer` — A composer generation paired with options accepted by that generation's schema.
- struct `Budget` — Context limits supplied by configuration.
- struct `CallContext` — Invocation identity, what the Round pinned for its calls, cooperative cancellation and the inline result budget.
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
- enum `CodeSource` — How the bytes a plugin runs entered the registry; new settings keep the source of the bytes they reuse.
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
- enum `CompositionItem` — Text written by a composer, or a reference to a recorded message.
- struct `CompositionPlan` — Composer output before the kernel freezes the Round's tool definitions with it.
- struct `ConfigStatus` — Configuration is one intent document; a rollback changes only its active reference.
- enum `ConfigTable` — The structural unit owned by one configuration declaration.
- struct `ConfigurationSource` — Parsed configuration paired with the exact input retained by the host.
- struct `ConnectionWrite` — State returned to the connection owner for atomic acceptance.
- struct `ConsumedMessage` — Where a channel message became a Session's input.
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
- struct `DeliveryStatus` — A delivery failure with the Session name resolved before presentation.
- enum `Difference` — One layer in which a registered plugin runs otherwise than registered.
- struct `Endpoint` — A resolved model service, independent of its caller and code generation.
- struct `EndpointFailure` — A candidate and the reason the kernel passed it over.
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
- struct `FirstStart` — The first registrations of a home, prepared before either is committed.
- struct `FollowWrite` — What one follow writes on this node: its references move to what the registrations through `through` leave registered, and the node records what they replaced.
- enum `Given` — What a process started on this node is given for one registered variable.
- struct `Halted` — A halted subtree, as far as its actors could take the halt.
- struct `HeaderPlacement` — A request header carrying a credential.
- struct `Holder` — The other node that holds a root.
- struct `Inspection` — An Attempt reconstructed exclusively from its recorded plan and Log prefix.
- enum `InstructionsChangeKind` — What a registration did to one file of standing instructions.
- enum `IntentPart` — The part of the owner's intent that a cause points to.
- enum `InvalidSecretValue` — Why text cannot be a secret's value.
- struct `InvalidVariableName` — A variable name outside the naming rule.
- struct `Kernel` — Single-node execution owner. Sessions serialize their own Log writes.
- struct `KernelDeps` — Ports assembled once by the application; no service locator is involved.
- enum `KernelError` — Public command failure; Round failures are recorded in the Log instead.
- struct `KernelSettings` — Parsed kernel tables, sampled by each consumer at its own boundary.
- struct `Label` — An option or score level. Names are unique within a question.
- struct `LastRequest` — The latest completed reply request in a conversation, as the service reported it.
- struct `ListedSecret` — One record that holds a value, as a node's owner sees it: never the value.
- enum `LoadError` — Why a component cannot be loaded, attributed to its code or to the settings it was given.
- struct `Loaded` — Exports returned by loading a component. Each invocation owns its own runtime state.
- struct `LoadedComposer` — A composer's option declaration and invocation, loaded from the same content.
- struct `LoadedTools` — Tool declarations are evaluated once with the code's accepted configuration.
- enum `Located` — Where a Session is, as this node knows it: here, or a root that another node holds.
- enum `Location` — Where transport alone writes a credential value.
- enum `Need` — A use's interface and behavior requirements, shared by wiring checks and real probes.
- struct `NewRoot` — A root Session to list in the root directory, the authority over root names.
- enum `NoReplyModel` — Why a Session has no reply model on this node; its next Round fails for the same reason.
- enum `NodeConfigurationChange` — What a registration did to `node/config.toml`.
- struct `NodeDescription` — The node running a Round, as a Session with the owner's context is told of it.
- struct `NodeIntent` — The registrations of one node's own intent, in the order the node counted them.
- struct `NodeRegistered` — A committed registration of this node's own intent.
- struct `NodeRegistrationRequest` — One intentional change to this node's own intent; its parts are accepted or rejected together.
- struct `NodeSettings` — The tables of a node's own configuration, `node/config.toml`: those that concern the node alone.
- struct `NodeState` — This node's references and observations; another node keeps its own.
- enum `NotTaken` — Why the member that leads the control plane took nothing of a command handed to it.
- struct `OfferedMemories` — The memories offered for one Round, and what could not be offered.
- struct `OpenSecret` — One secret as a node opened it.
- struct `OpenSecrets` — What a secrets store publishes: the secrets a node can open, and every record that holds a value, as it stood on the node then.
- struct `Overflowed` — A plan its target turned away as too large, and what the service said about it.
- struct `Placement` — One credential recipient and the location populated for that recipient.
- struct `PlanWrite` — An immutable request plan whose complete content address is computed once before committing.
- enum `PluginChange` — One plugin's contribution to an atomic registration.
- enum `PluginChangeKind` — Accepted changes to one plugin; each variant carries only its own facts.
- struct `PluginStatus` — What runs for one plugin, and how that differs from its registered intent.
- struct `Probe` — A successful real call made while applying configuration.
- struct `Profile` — Session policy sampled once at the start of a Round.
- struct `ProfileEndpoint` — A reply endpoint's declared model capabilities and budget.
- enum `Proposed` — What a candidate generation changes, which decides the part its failure concerns.
- struct `ProviderRequest` — A canonical model request. Session requests resolve a frozen, recorded plan; registry probes contain only fixed validation content.
- struct `Question` — Instructions and the allowed answer shape for one independent judgment.
- enum `QuestionKind` — A predicate, unordered alternatives, or score levels ordered from low to high.
- struct `Recording` — Where a Provider records the responses it decodes, under the code that decodes them.
- enum `Referrer` — What in the configuration refers to a plugin name.
- struct `Registered` — The result of one accepted registration, with the evidence gathered before acceptance.
- struct `RegisteredInstructions` — One registered file of standing instructions.
- struct `RegisteredIntent` — Only the facts needed to compare and prepare new intent.
- struct `RegisteredNodeIntent` — What this node's own registrations leave registered at one point of their history.
- struct `RegisteredNodeUnit` — One unit of this node's own intent as registered: its content, and the registration that left it so.
- struct `RegisteredPlugin` — An accepted name, plus the code choice and current host implementation available to it.
- enum `RegisteredSource` — The code a registration chose for a plugin by intent, independent of mechanical recovery.
- struct `RegistrationBase` — An accepted history position always has a complete configuration.
- enum `RegistrationDecision` — How the control plane decided a registration offered to it.
- struct `RegistrationDetails` — A bounded description of one accepted registration, without unrelated history.
- struct `RegistrationRequest` — One intentional change. All supplied parts are accepted or rejected together.
- struct `Registry` — Routing is published only after the durable mutation commits, and again whenever this node's open secrets change.
- struct `RegistryDeps` — Durable registry dependencies assembled by the application.
- enum `RegistryError` — An explicit registry operation could not complete.
- struct `RegistryState` — Durable facts; compiled code and admission are projections of them.
- struct `RegistryStatus` — Plugin and configuration facts sampled under the registry's lock, so they agree.
- struct `RemovedNode` — A node that was removed from the Space, which roots and registrations may still name.
- struct `Replaced` — The references one follow replaced on this node, so the owner can restore them here.
- struct `ReplyModel` — The first reply model of a profile that is in effect on this node, where a Session's next request goes unless that model fails.
- struct `ReplyTarget` — The reply model the kernel selected, and why earlier candidates were passed over.
- struct `RewindScope` — The paths a rewind between two accepted states can address, decided once for every caller.
- struct `RewindSelection` — The configuration file, plugin directories and instruction files one rewind writes.
- struct `Rollback` — A completed owner rollback, which may stop plugins when no recoverable code remains.
- struct `RootElsewhere` — A root another node holds, as the root directory lists it while it is unarchived: this node has neither a row nor a Log for it.
- enum `RunState` — Where a Session stands between and within Runs.
- enum `Running` — The running layer of one plugin.
- enum `SafeMode` — The reason for the Round's fixed recovery mode.
- enum `ScheduleError` — Schedule validation or persistence failure.
- struct `Scheduled` — An active schedule with its derived next occurrence, for tools and administration.
- enum `ScopeError` — A requested rewind that the scope cannot address.
- enum `SecretStanding` — How a record that holds a value stands on this node.
- struct `SecretValue` — A secret's value: text every reader can be given, never serialized, and printed as a placeholder.
- struct `SecretVersion` — Which of a name's values a node resolves the name to; it differs whenever the value may.
- struct `SelectedCode` — Code a registration selected, as it stands now on this node.
- struct `Selection` — The code the registered intent selects for a plugin, and how it stands on this node.
- struct `SessionArchived` — The answer to whoever acts on an archived Session: it takes no input and no command, and only its history is left.
- struct `SessionDelivery` — One input handed from a Session owner to another Session's Inbox.
- enum `SessionDeliveryKind` — Meaning of a cross-Session write within its owning Session's commit.
- enum `SessionLookupError` — Why a name or an ID given by the owner leads to no Session to act on.
- struct `SessionOverview` — One Session as its owner reads it, from its actor, its Log and the running configuration.
- enum `SessionSelector` — How the owner names a Session: by its ID, or by the name it has while it is unarchived.
- struct `SessionStatus` — A Session on this node with its live execution status, which serializes beside the record's own fields.
- struct `SessionViews` — One Session's views, from the one its Rounds read now to its effective view.
- struct `SettingsError` — A configuration error attributed to the table that owns it.
- enum `Standing` — How the running layer of one plugin stands against its registered layer.
- struct `Status` — Current node and Session execution state.
- enum `StoreError` — A failed local storage operation or commit precondition of this node's store.
- enum `SubmitError` — Why an operation that submits a command to the control plane failed.
- struct `TableDeclaration` — What one owner's tables say beyond their own settings: the invocations they configure, and the nodes their entries name.
- struct `TableOwner` — A host-owned group of tables and its pure declaration function.
- enum `ToolOwner` — Who else exports a conflicting tool name.
- struct `Transcript` — Model-facing projection of immutable Log facts.
- struct `TranscriptItem` — One canonical message and its immutable source.
- enum `Unavailable` — Why the Space's control plane takes no command from this node.
- enum `UnitChange` — One path's accepted change, named at the registration where it happened.
- struct `UnknownNodes` — An entry of the configuration whose `nodes` name nodes that are not members of the Space.
- struct `Unobtained` — Content this node lacks and obtained from no other member: none that answered holds it.
- struct `UnservedUse` — One current configured use that cannot be served by the selected exports.
- struct `Use` — One configured caller and the invocation it requires.
- enum `UseRef` — The configuration entry a use names, without copying its invocation parameters.
- enum `UseTarget` — The configured invocation, preserving the facts its actual interface consumes.
- struct `Variable` — One registered variable as status and a Round's composer are told of it: never a secret's value.
- struct `VariableName` — The name of an environment variable, which every shell can refer to.
- enum `VariableValue` — What a process is given for a registered variable, without a secret's value.
- enum `Verdict` — One completed invocation's verdict, before caller-specific result handling.
- struct `View` — The one published snapshot of routing, registered configuration and standing instructions.
- trait `Channel` — Opens accounts through one loaded, pure protocol mapper.
- trait `ChannelAdapter` — One identified account, using the same mapper code until it is stopped.
- trait `Clock` — Time boundary used for reminders and observation, never Log ordering.
- trait `Composer` — Pure policy boundary: identical inputs must produce identical plans.
- trait `ContextSource` — Supplies the memories offered for a Round; never called in safe mode or without the owner's context.
- trait `Decision` — Typed judgments consumed by host policies, independently of Session completion.
- trait `Embedding` — Embedding boundary consumed by host memory, independently of completion.
- trait `Lifecycle` — Component lifecycle shared by all exported interfaces.
- trait `Provider` — Completion boundary. Implementations own timeouts and per-invocation state.
- trait `Runtime` — Compile and describe component bytes without knowing registry identities or routing.
- trait `Secrets` — A node's secrets store, as the readers of secrets see it.
- trait `Store` — Persistence boundary; only the owning actor may commit its state.
- trait `Tool` — A capability the host implements; plugins' tools reach dispatch through their exports.
- trait `Tools` — A plugin's tools interface, independent of the registry-assigned code identity.
- fn `builtin_tool_specs` — The declarations of the kernel's own tools, for whoever declares every tool of a host.
- fn `described` — Names a plugin's code for the model and the owner, saying which host shipped factory code.
- fn `parse_table` — Parse one owner's table without interpreting other tables.
- fn `plugin_settings` — Parse plugin settings using the same ownership boundary as registration.
- type `ComposerOptions` — A profile's composer options: a JSON object whose shape the composer's schema declares.
- const `CHANNEL_MAX_BACKOFF` — The longest wait between attempts of a channel operation, and how long a socket must stay open before its reconnect skips the wait.
- const `ENDPOINT_TABLE` — Named endpoint entries: `[endpoint.<name>]`.
- const `ENV_TABLE` — One entry per variable: `[env]`. `NAME = "text"` sets the text, and `NAME = { secret = "<name>" }` the value of a secret.
- const `IMAGE_MAX_BYTES` — Maximum original bytes accepted for one image.
- const `PLUGIN_SETTINGS_TABLE` — The registry owns the named settings sections of plugins.
- const `PROFILE_TABLE` — Named profile entries: `[profile.<name>]`.
- const `RECENT_REGISTRATIONS` — The bounded registration history shown with current state.
- const `TRIAL_CALLS` — Successful trial calls required before a generation becomes a rollback target.

## enum `Accepted`

`src/ports/store.rs`

```rust
pub enum Accepted {
    New,
    Duplicate,
    Archived,
    Inactive,
}
```

Whether an Event was newly accepted.

- `New` — Accepted for the first time.
- `Duplicate` — The Event ID was already accepted.
- `Archived` — The target Session is archived and accepts no input.
- `Inactive` — It names a schedule that is not active in the target Session's effective view.

  That is a reminder or an owner's cancel of a schedule that is cancelled, of a one-time
  schedule that has reminded already, or of none the Session created.

  The commands and reminders still in the Inbox count.

Implements:

```rust
impl Clone for Accepted
impl Copy for Accepted
impl Debug for Accepted
impl Eq for Accepted
impl PartialEq for Accepted
```

## struct `AcceptedIntent`

`src/ports/store/registry.rs`

```rust
pub struct AcceptedIntent {
    pub registrations: std::collections::BTreeMap<RegistrationId, RegistrationRecord>,
    pub generations: std::collections::BTreeMap<GenerationId, GenerationRecord>,
    pub configurations: std::collections::BTreeMap<RegistrationId, ConfigGeneration>,
    pub instructions: std::collections::BTreeMap<RegistrationId, InstructionsChanges>,
}
```

Accepted changes and the content they brought; identities derive from registrations, so
every node agrees on them.

- `registrations` — Accepted changes in structural order.
- `generations` — Immutable plugin content, by the registration that brought it.
- `configurations` — Immutable configuration content, by the registration that brought it.
- `instructions` — The standing instructions each registration changed; no entry for one that changed none.

### `AcceptedIntent::record`

```rust
pub fn record(&mut self, registration: Registration)
```

Add an accepted registration with the content it brought.

Implements:

```rust
impl Clone for AcceptedIntent
impl Default for AcceptedIntent
impl FromIterator<Registration> for AcceptedIntent
```

## struct `Activation`

`src/registry/intent.rs`

```rust
pub struct Activation {
    pub reference: PluginActivation,
    pub artifact: ContentHash,
    pub settings: PluginSettings,
    pub origin: Option<Origin>,
    pub health: Option<Health>,
    pub source: CodeSource,
}
```

One reference on this node and where its code came from.

- `reference` — The selected code, a generation or factory code with empty settings, and the
  registration that selected it; factory code no registration chose has none.
- `artifact` — The component bytes it runs: those its generation names, or the factory code.
- `settings` — The settings it runs with; factory code run as itself runs with empty settings.
- `origin` — The code its generation runs with, absent for factory code run as itself.
- `health` — Its standing on this node, absent for factory code, which is never on trial.
- `source` — How its code entered the registry.

Implements:

```rust
impl Clone for Activation
impl Serialize for Activation
```

## struct `ActivationWrite`

`src/ports/store/registry.rs`

```rust
pub struct ActivationWrite {
    pub plugins: Vec<PluginRecord>,
    pub configuration: Option<RegistrationId>,
    pub trials: Vec<GenerationCode>,
    pub failed: Vec<(GenerationCode, Failure)>,
    pub event: Option<Event>,
}
```

Recovery and aligning move this node's references; neither creates new intent.

- `plugins` — Final references for affected identities.
- `configuration` — Configuration to activate, or leave unchanged when absent.
- `trials` — Generations tried here for the first time.

  They are those a moved reference starts on trial, and those aligning found unable to
  run for a plugin about to recover, which are also in `failed`.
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
    pub instructions: Option<Instructions>,
}
```

This node's own registered intent as its Rounds and the processes it starts read it.

- `configuration` — The registration that left the node's configuration as it is; none while the node
  registers no configuration.
- `settings` — The tables of that configuration; empty while the node registers none.
- `instructions` — The node instructions, when the node registers them.

Implements:

```rust
impl Clone for ActiveNode
impl Default for ActiveNode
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
- `Stored` — A retained artifact, or unchanged intent whose bytes need not be loaded.

### `ArtifactSource::hash`

```rust
pub fn hash(&self) -> ContentHash
```

Address the offered code without loading it or changing retention.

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
- `reason` — Why the node did not move to the target through `latest`: it could not be put together
  here, was not admitted, or could not be written.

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
    pub working_dir: WorkingDir,
    pub environment: std::sync::Arc<crate::Environment>,
    pub call: CallId,
    pub cancel: tokio_util::sync::CancellationToken,
    pub result_budget: usize,
}
```

Invocation identity, what the Round pinned for its calls, cooperative cancellation and the
inline result budget.

- `session` — Session which proposed the call, with the name it has as the call starts.
- `working_dir` — Working directory pinned for this Round.
- `environment` — The variables registered when this Round started, for a process the call starts.
- `call` — Host-assigned identity used for durable settlement.
- `cancel` — Child of the Run cancellation token.
- `result_budget` — Maximum inline result size in bytes, including any continuation instructions.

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
    ToolConflict {
        plugin: PluginName,
        tool: String,
        with: ToolOwner,
    },
    UnknownPlugin {
        user: String,
        target: UseRef,
        plugin: PluginName,
    },
    PluginUnavailable {
        user: String,
        target: UseRef,
        plugin: PluginName,
    },
    UseSecret {
        user: String,
        target: UseRef,
        secret: SecretName,
    },
    Use {
        user: String,
        target: UseRef,
        failure: Failure,
    },
    Table(crate::SettingsError),
    NodeTable(crate::SettingsError),
    ProfileInUse {
        profile: ProfileName,
        sessions: Vec<String>,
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
    Referenced {
        name: PluginName,
        by: Vec<Referrer>,
    },
}
```

A failure attributed to the part of the intent it concerns.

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
- `ToolConflict` — An exported tool name is already taken.
  - `plugin` — Plugin exporting the tool.
  - `tool` — Conflicting tool name.
  - `with` — The host or the other plugins exporting it.
- `UnknownPlugin` — A configured invocation names a plugin that does not run.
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
- `NodeTable` — A table of the node's own configuration cannot be interpreted.
- `ProfileInUse` — Removing a profile would strand the Sessions that use it, now or from a coming Round.
  - `profile` — Profile missing from the configuration.
  - `sessions` — Names of the Sessions that use it, or whose commands not yet consumed select it.
- `InstructionsWithoutProfile` — Instructions are registered for a profile that the configuration does not have.
  - `profile` — The profile the instructions file names.
- `SettingsWithoutPlugin` — Settings name a plugin that this registration does not have.
  - `plugin` — Name in the settings table.
- `NameReserved` — The host reserves this name for its factory code.
  - `name` — Reserved name.
- `NameTaken` — Another plugin already has this name.
  - `name` — Taken name.
- `Referenced` — The configuration still refers to the name.
  - `name` — Referenced name.
  - `by` — What refers to it.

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

`src/ports/channel.rs`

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

`src/ports/channel.rs`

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
}
```

A mapper or protocol failure, distinct from failing to record its evidence.

- `Protocol` — The mapper or remote protocol rejected the operation.
- `Store` — Persistence failed; the operation must stop rather than treating this as a protocol refusal.

Implements:

```rust
impl Debug for ChannelCallError
impl Display for ChannelCallError
impl Error for ChannelCallError
impl From<ChannelFault> for ChannelCallError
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

## struct `ChannelContent`

`src/ports/channel.rs`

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

`src/ports/channel.rs`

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

### `ChannelIdentity::key`

```rust
pub fn key(&self) -> String
```

The connection-state key, `<protocol>:<account>`.

Implements:

```rust
impl Clone for ChannelIdentity
```

## struct `ChannelInput`

`src/ports/channel.rs`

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

`src/ports/channel.rs`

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

`src/ports/channel.rs`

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

`src/ports/channel.rs`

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

`src/ports/channel.rs`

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
    pub state: ChannelToolState,
    pub arguments: String,
}
```

One tool call visible in a Run's progress view.

- `name` — The tool's model-visible name, without its arguments.
- `state` — The call's current outcome.
- `arguments` — The values of the call's required arguments in its schema's order, on one line the host
  shortens; empty when it has none.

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
        source: ContentHash,
    },
}
```

How the bytes a plugin runs entered the registry; new settings keep the source of the bytes
they reuse.

- `Factory` — Code shipped with a host, registered or not.
- `Directory` — A registered source directory.
  - `registration` — Registration that registered the directory.
  - `source` — The directory's content, as stored when it was registered.

Implements:

```rust
impl Clone for CodeSource
impl Copy for CodeSource
impl Eq for CodeSource
impl PartialEq for CodeSource
impl Serialize for CodeSource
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

## enum `CommitOutcome`

`src/ports/store/commit.rs`

```rust
pub enum CommitOutcome {
    Committed {
        delivered: Vec<SessionId>,
    },
    Rejected(CommitRejection),
}
```

Result of checking and committing a Session owner's transaction.

- `Committed` — Facts committed, with the actual Inbox recipients to wake after the transaction.
  - `delivered` — Sessions whose Inbox accepted a new input.
- `Rejected` — No changes were written; the owning actor must record the tool's failure instead.

## enum `CommitRejection`

`src/ports/store/commit.rs`

```rust
pub enum CommitRejection {
    Halted,
    Archived(SessionName),
    ProfileMismatch {
        current: ProfileName,
        requested: ProfileName,
    },
    WorkingDirMismatch {
        current: WorkingDir,
        requested: WorkingDir,
    },
    ProfileUnknown(ProfileName),
}
```

A normal tool precondition failure, distinct from a storage failure.

- `Halted` — The sending Session has an unconsumed halt.
- `Archived` — The recipient no longer accepts inputs.
- `ProfileMismatch` — The supplied profile disagrees with the existing child's profile.
  - `current` — Existing profile.
  - `requested` — Supplied profile.
- `WorkingDirMismatch` — Only the owner may change an existing child's working directory.
  - `current` — Existing directory.
  - `requested` — Supplied directory.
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
    pub home: std::path::PathBuf,
    pub now: DateTime<Utc>,
    pub timezone: Tz,
    pub session: SessionRecord,
    pub children: Vec<Child>,
    pub profiles: Vec<DelegableProfile>,
    pub transcript: Transcript,
    pub blob_paths: std::collections::HashMap<ContentHash, std::path::PathBuf>,
    pub factory: std::collections::BTreeMap<PluginId, ContentHash>,
    pub previous_plan: Option<ContextPlan>,
    pub compaction_requested: bool,
    pub owner_context: bool,
    pub node: Option<NodeDescription>,
    pub owner_instructions: Option<String>,
    pub profile_instructions: Option<String>,
    pub node_instructions: Option<String>,
    pub memories: Vec<Memory>,
    pub omitted: Vec<Omission>,
    pub unavailable: Vec<(String, Failure)>,
    pub tools: Vec<(CapabilityId, ToolSpec)>,
    pub lifeline: Vec<CapabilityId>,
    pub safe_mode: Option<SafeMode>,
    pub reply: ReplyTarget,
    pub compaction: Option<CompactionTarget>,
}
```

Fixed Round inputs, with the selected budgets and recorded recovery facts for this composition.

- `round` — Identity used to seed this Round's deterministic runtime.
- `home` — Absolute home location used to describe paths to the Agent.
- `now` — UTC instant sampled once for this Round.
- `timezone` — Owner's time zone, shared with recurring schedules.
- `session` — Session metadata sampled for this Round.
- `children` — Unarchived direct children in creation order.
- `profiles` — Profiles available to new children on this node; empty when delegation is unavailable.
- `transcript` — Canonical history after the latest compaction.
- `blob_paths` — Where the blobs the transcript refers to are stored, by content hash: its images, and the
  attachments and files of its inputs.
- `factory` — This host's factory code, by plugin: what tells factory code the transcript names as this
  host's or another's.
- `previous_plan` — Plan of the latest completed reply request; the composer decides whether to reuse it.
- `compaction_requested` — Whether the owner asked to compact the conversation before this Round's reply.
- `owner_context` — Whether this Session and all its ancestors permit owner instructions, memories and the
  description of the node.
- `node` — The node running this Round; absent without the owner's context.
- `owner_instructions` — The registered owner instructions; absent when none are registered, in safe mode or
  without the owner's context.
- `profile_instructions` — The registered instructions of the Session's profile; absent when none are registered
  or in safe mode.
- `node_instructions` — The registered instructions of the node running the Round; absent when the node
  registers none, in safe mode or without the owner's context.
- `memories` — Pinned memories first, then those recalled for the latest input, most relevant first;
  empty in safe mode or without the owner's context.
- `omitted` — Content the host could not supply, recorded with the plan whatever the composer returns.
- `unavailable` — Published plugins excluded from the Round's capabilities and their current reasons.
- `tools` — All capabilities which may be disclosed this Round.
- `lifeline` — Capabilities that every reply plan of this Session must disclose.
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

## enum `CompositionItem`

`src/ports/composer.rs`

```rust
pub enum CompositionItem {
    Message {
        role: Role,
        text: String,
        sources: Vec<Source>,
    },
    Log {
        pos: LogPos,
        images: bool,
    },
}
```

Text written by a composer, or a reference to a recorded message.

- `Message` — Inline text and the sources it renders.
  - `role` — Speaker of the text.
  - `text` — Text written by this composition.
  - `sources` — Sources used to write it, in rendering order.
- `Log` — An immutable message from the transcript.
  - `pos` — Position of the message.
  - `images` — Whether its images accompany the text.

Implements:

```rust
impl Clone for CompositionItem
impl Debug for CompositionItem
```

## struct `CompositionPlan`

`src/ports/composer.rs`

```rust
pub struct CompositionPlan {
    pub items: Vec<CompositionItem>,
    pub tools: Vec<CapabilityId>,
    pub max_output_tokens: u32,
    pub omitted: Vec<Omission>,
}
```

Composer output before the kernel freezes the Round's tool definitions with it.

- `items` — Messages in request order.
- `tools` — Capabilities selected from this Round.
- `max_output_tokens` — The most tokens the reply may use; the kernel checks it against the target's budget.
- `omitted` — Content this policy left out, with its reasons.

Implements:

```rust
impl Clone for CompositionPlan
impl Debug for CompositionPlan
```

## struct `ConfigStatus`

`src/registry/status.rs`

```rust
pub struct ConfigStatus {
    pub running: RegistrationId,
    pub registered: RegistrationId,
    pub invalid: Vec<crate::SettingsError>,
    pub unavailable_uses: Vec<UnservedUse>,
    pub unknown_nodes: Vec<UnknownNodes>,
}
```

Configuration is one intent document; a rollback changes only its active reference.

- `running` — Registration of the running configuration.
- `registered` — Registration of the configuration the latest registrations selected.
- `invalid` — Host tables which the current host cannot interpret.
- `unavailable_uses` — Uses which cannot currently be served.
- `unknown_nodes` — Entries of the registered configuration that name nodes which are not members of the
  Space; none when this host cannot interpret that configuration.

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

## struct `ConfigurationSource`

`src/registry/request.rs`

```rust
pub struct ConfigurationSource {
    pub document: serde_json::Value,
    pub source: ContentHash,
}
```

Parsed configuration paired with the exact input retained by the host.

- `document` — Complete configuration content for validation.
- `source` — Content address of the original configuration file.

## struct `ConnectionWrite`

`src/ports/store.rs`

```rust
pub struct ConnectionWrite {
    pub key: String,
    pub state: serde_json::Value,
    pub update: Option<String>,
    pub settlement: Option<DeliverySettlement>,
}
```

State returned to the connection owner for atomic acceptance.

- `key` — The connection-state key, `<protocol>:<account>`.
- `state` — Complete state snapshot owned by this connection.
- `update` — Protocol update accepted with this state, absent for outbound or cursor-only progress.
- `settlement` — Final settlement of a Log-derived delivery, if any.

Implements:

```rust
impl Clone for ConnectionWrite
```

## struct `ConsumedMessage`

`src/ports/store.rs`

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

## enum `ContentKind`

`src/ports/store.rs`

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
    pub service_limit: Option<u64>,
}
```

How much context a Session's current conversation uses, as recorded.

- `last_request` — The latest completed reply request in the conversation, if any.
- `compaction_requested` — Whether a compaction request waits for the next Run.
- `service_limit` — The input limit the first reply model's service gave when it last turned a request away, a
  reply or a summary.

  Present only when that limit and the output budget fall short of the configured window, so
  the conversation is turned away each time it grows past the limit, and no later answered
  request carried more input than the limit allows.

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
    LeaderTookNothing {
        leader: NodeName,
        cause: NotTaken,
    },
    DecisionUnknown {
        command: CommandId,
        reason: String,
    },
}
```

Why this node has no decision of the control plane on a command, while its own store is whole.

- `Unavailable` — The control plane takes no command from this node now: nothing happened.
- `LeaderTookNothing` — The member that leads the control plane was handed the command and took nothing, so
  nothing happened. The failure is that member's: this node's store is whole.
  - `leader` — The member that leads.
  - `cause` — Why it took nothing.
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
    pub applied: u64,
    pub registration: Option<RegistrationId>,
    pub members: Vec<Member>,
    pub removed: Vec<RemovedNode>,
}
```

The Space's control plane as this node has applied it.

Members that have applied as far hold the same one.

- `space` — The Space's version; a host opens only a Space of the version it speaks.
- `applied` — Index of the last log entry this node applied.

  It also advances at every restart of the leader: it writes an empty entry when it leads
  again.
- `registration` — The latest registration accepted; none before the first.
- `members` — The Space's members, in node-identity order.
- `removed` — The nodes that were removed from the Space, in node-identity order.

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
    pub connection: String,
    pub conversation: String,
    pub replaces: Option<SessionId>,
    pub name: SessionName,
    pub profile: ProfileName,
}
```

A channel conversation that needs a root of its own.

- `connection` — The key of the connection the conversation is on.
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

## struct `DeliveryStatus`

`src/kernel.rs`

```rust
pub struct DeliveryStatus {
    pub settlement: DeliverySettlement,
    pub session: SessionRef,
}
```

A delivery failure with the Session name resolved before presentation.

- `settlement` — Original delivery and settlement facts.
- `session` — The Session that produced the delivery.

Implements:

```rust
impl Serialize for DeliveryStatus
```

## enum `Difference`

`src/registry/status.rs`

```rust
pub enum Difference {
    Name {
        running: PluginName,
    },
    Code,
    Settings,
}
```

One layer in which a registered plugin runs otherwise than registered.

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

## struct `EndpointFailure`

`src/ports/composer.rs`

```rust
pub struct EndpointFailure {
    pub endpoint: String,
    pub failure: Failure,
}
```

A candidate and the reason the kernel passed it over.

- `endpoint` — Configured name, for diagnostics rather than combination identity.
- `failure` — Current unavailability or the last recorded failure of this combination.

Implements:

```rust
impl Clone for EndpointFailure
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

`src/ports/store.rs`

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

`src/ports/channel.rs`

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

## struct `FirstStart`

`src/registry/startup.rs`

```rust
pub struct FirstStart<'a> {
    /* private fields */
}
```

The first registrations of a home, prepared before either is committed.

The host prepares the Space's first registration through it, and may first have a change
to the node's own intent admitted. Nothing is in effect before the Space's first
registration, so the node's own cannot stand by itself here: it is committed only once the
Space's is admitted too, and right before it.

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

### `FirstStart::admit_node_intent`

```rust
pub fn admit_node_intent(&mut self, request: NodeRegistrationRequest) -> Result<(), RegistryError>
```

Admit the change to the node's own intent, to be committed with the Space's first
registration; nothing is written.

### `FirstStart::node_settings`

```rust
pub fn node_settings(&self) -> Result<NodeSettings, RegistryError>
```

The settings the node's own configuration holds once what was admitted stands.

## struct `FollowWrite`

`src/ports/store/registry.rs`

```rust
pub struct FollowWrite {
    pub through: RegistrationId,
    pub plugins: Vec<PluginRecord>,
    pub trials: Vec<GenerationCode>,
    pub configuration: Option<RegistrationId>,
    pub replaced: Replaced,
}
```

What one follow writes on this node: its references move to what the registrations through
`through` leave registered, and the node records what they replaced.

A follow may pass several registrations at once. Those between are not run here, so nothing
is written of them: neither a trial nor what they would have replaced.

- `through` — The registration followed through: an accepted one after the last this node followed
  through.
- `plugins` — Final references for each plugin whose reference it moves.
- `trials` — The generations this node runs from now on and has not run before, each of which starts
  on trial here.
- `configuration` — The registration whose configuration runs from now on, when the follow changes it.
- `replaced` — What these writes replaced here.

Implements:

```rust
impl Clone for FollowWrite
impl Debug for FollowWrite
impl Eq for FollowWrite
impl PartialEq for FollowWrite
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
}
```

A halted subtree, as far as its actors could take the halt.

- `sessions` — The Sessions halted, the top of the subtree first.
- `halt_pending` — Those of `sessions` whose actor ended before taking the halt, after a failure or as the
  host shut down.

  The halt stays in the Session's Inbox, and is taken when the host next starts.

Implements:

```rust
impl Clone for Halted
impl Debug for Halted
impl Serialize for Halted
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

## struct `Holder`

`src/ports/store/lookup.rs`

```rust
pub struct Holder {
    pub name: NodeName,
    pub removed: bool,
}
```

The other node that holds a root.

- `name` — The node's name in the Space, or the one it had.
- `removed` — Whether the node was removed from the Space: then no member runs the root.

Implements:

```rust
impl Clone for Holder
impl Debug for Holder
impl Display for Holder
impl Eq for Holder
impl PartialEq for Holder
impl Serialize for Holder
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

## enum `InstructionsChangeKind`

`src/registry/changes.rs`

```rust
pub enum InstructionsChangeKind {
    Text,
    Removed,
}
```

What a registration did to one file of standing instructions.

- `Text` — It registered a text for the file, the first or in place of another.
- `Removed` — It removed the file's registered text.

Implements:

```rust
impl Clone for InstructionsChangeKind
impl Copy for InstructionsChangeKind
impl Debug for InstructionsChangeKind
impl Eq for InstructionsChangeKind
impl PartialEq for InstructionsChangeKind
impl Serialize for InstructionsChangeKind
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
    Name {
        name: PluginName,
    },
    References {
        name: PluginName,
    },
    Use {
        user: String,
        target: UseRef,
    },
    Table {
        table: String,
    },
    NodeTable {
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
- `Name` — A requested plugin name.
  - `name` — The name that cannot be used.
- `References` — Configuration that still refers to a plugin name.
  - `name` — The referenced name.
- `Use` — A configured invocation as one caller needs it.
  - `user` — Configured consumer, such as `profile default.reply`.
  - `target` — Configuration entry named by that consumer.
- `Table` — A top-level configuration table, including a name for named entries.
  - `table` — Table such as `memory` or `endpoint.chat`.
- `NodeTable` — A table of the node's own configuration, `node/config.toml`.
  - `table` — Table such as `env.PATH`.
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

## struct `InvalidVariableName`

`src/environment.rs`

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

Persist input before waking its owner; duplicate IDs remain harmless.

### `Kernel::backtrack`

`src/kernel/input.rs`

```rust
pub async fn backtrack(&self, session: SessionId, event_id: EventId, to: Option<LogPos>) -> Result<Accepted, KernelError>
```

Take the conversation back to a recorded position, or its start when `to` is absent.

Like `submit`, a repeated event ID is accepted once.

### `Kernel::set_working_dir`

`src/kernel/input.rs`

```rust
pub async fn set_working_dir(&self, session: SessionId, path: std::path::PathBuf) -> Result<WorkingDir, KernelError>
```

Point the Session at `path` on this node from its next Round, without checking it.

It is a command into its Inbox, consumed at the next Round boundary, at once while the
Session is idle, and once it runs again if it has stopped.

### `Kernel::set_profile`

`src/kernel/input.rs`

```rust
pub async fn set_profile(&self, session: SessionId, profile: &ProfileName) -> Result<(), KernelError>
```

Select a profile from the Session's next Round: a command into its Inbox, accepted only
while the configuration defines the profile.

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
pub async fn cancel_schedule(&self, schedule: ScheduleId) -> Result<bool, KernelError>
```

Stop an active schedule: a command into the Inbox of the Session it belongs to.

No reminder is written once the command is accepted; the Session records the cancel at
its next Round boundary, at once while idle, and once it runs again if it has stopped.
Returns false when no unarchived Session has the schedule active when the command would be
written.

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

Accept inputs and connection progress before waking the affected Session owners.

An input to an archived Session is not written and its result says so; the connection
progress commits all the same. A Session whose actor stopped takes only the commands
acting on itself, and fails anything else with `SessionStopped`. A backtrack must point at
a recorded position other than a command. A Run going now is cancelled soon after a
backtrack or a halt is accepted, and stops at its next boundary.

### `Kernel::can_request_compaction`

`src/kernel/input.rs`

```rust
pub async fn can_request_compaction(&self, session: SessionId) -> Result<bool, KernelError>
```

Whether `session` can accept a compaction request now: it is running, or its current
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

Find the Session on this node that has the ID `selector`, archived ones included, or that
is unarchived and has the name `selector`.

A root another node holds is the lookup error that names its holder.

### `Kernel::open_session`

`src/kernel/lifecycle.rs`

```rust
pub async fn open_session(&self, selector: &str) -> Result<SessionRecord, KernelError>
```

Find the unarchived Session on this node that `selector` names, and create it when it is a
root's name that no root holds.

One that exists is only read: the control plane is needed to create a root, not to open it.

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

### `Kernel::halt`

`src/kernel/lifecycle.rs`

```rust
pub async fn halt(&self, session: SessionId, source: EventSource) -> Result<Halted, KernelError>
```

Halt an unarchived subtree, and wait until each of its Sessions has taken the halt or its
actor has ended.

Fails with `Archived` when `session` is archived.

### `Kernel::archive`

`src/kernel/lifecycle.rs`

```rust
pub async fn archive(&self, selector: &str) -> Result<Located<Halted>, KernelError>
```

Archive the Session `selector` names with its subtree, wherever it is.

Of a Session here, this waits until the actors of its subtree have ended. Of a root another
node holds, it returns once the archive is recorded: the holder halts the Sessions when it
applies the record, which may be later. A holder that was removed from the Space applies no
record, and stops as it learns of its removal.

Fails with `Archived` when the Session is archived already.

### `Kernel::session_overview`

`src/kernel/overview.rs`

```rust
pub async fn session_overview(&self, id: SessionId) -> Result<SessionOverview, KernelError>
```

The owner's view of one Session.

### `Kernel::start`

```rust
pub async fn start(deps: KernelDeps) -> Result<Self, KernelError>
```

Bind capabilities and start unarchived Sessions, plus archived ones a halt still waits for.

### `Kernel::connection_update_seen`

```rust
pub async fn connection_update_seen(&self, key: &str, update: &str) -> Result<bool, KernelError>
```

Check protocol update acceptance before preparing its content or routes.

### `Kernel::connection`

```rust
pub async fn connection(&self, key: &str) -> Result<Option<serde_json::Value>, KernelError>
```

Read a connection's last accepted state.

### `Kernel::delivery_failures`

```rust
pub async fn delivery_failures(&self, key: &str) -> Result<Vec<DeliveryStatus>, KernelError>
```

Read recent final failures, retaining their original Session and Log references.

### `Kernel::consumed_message`

```rust
pub async fn consumed_message(&self, protocol: &str, account: &str, conversation: &str, message: &str) -> Result<Option<ConsumedMessage>, KernelError>
```

Find where a channel message with this protocol ID became a Session's input.

Commands recorded as inputs, such as backtracks, never match.

### `Kernel::delivered_message`

```rust
pub async fn delivered_message(&self, key: &str, target: &str, message: &str) -> Result<Option<Delivery>, KernelError>
```

Find the connection's delivery to `target` that sent the protocol message `message`.

### `Kernel::subscribe`

```rust
pub async fn subscribe(&self, session: SessionId) -> Result<broadcast::Receiver<Entry>, KernelError>
```

Subscribe to a Session's newly committed facts; the Log remains the durable source.

The subscription ends once the Session is archived and has stopped, so for such a Session
it ends at once. One with something left to do gets its actor here if it has none yet, such
as a child whose parent's commit is still waking it; once the kernel is shutting down it
gets none, and the subscription ends at once too.

### `Kernel::cancel`

```rust
pub fn cancel(&self, session: SessionId) -> Result<bool, KernelError>
```

Signal the Run a Session is executing now, whose actor settles its work before it ends;
returns whether there was one.

Fails with `SessionStopped` when a failure stopped the Session.

### `Kernel::set_safe_mode`

```rust
pub async fn set_safe_mode(&self, enabled: bool) -> Result<(), KernelError>
```

Change the policy observed at the next Round boundary.

### `Kernel::sessions`

```rust
pub async fn sessions(&self) -> Result<Vec<Located<SessionStatus>>, KernelError>
```

Every Session this node knows, in name order: those it holds, archived ones included, and
the unarchived roots other nodes hold.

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
    pub home: std::path::PathBuf,
    pub memories: std::sync::Arc<dyn ContextSource>,
    pub tools: Vec<std::sync::Arc<dyn Tool>>,
    pub clock: std::sync::Arc<dyn Clock>,
}
```

Ports assembled once by the application; no service locator is involved.

- `store` — Durable authority.
- `registry` — Sole owner of plugin generations and published exports.
- `home` — Absolute home location supplied to context policies.
- `memories` — The memories offered once per Round.
- `tools` — Host capabilities exposed through the ordinary Tool port.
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
    Lookup(SessionLookupError),
    UnknownProfile(ProfileName),
    InvalidWorkingDir(InvalidWorkingDir),
    Backtrack {
        session: SessionId,
        to: LogPos,
        reason: &'static str,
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
- `Lookup` — A name or ID did not resolve to a Session to act on.
- `UnknownProfile` — The requested profile is absent from the node configuration.
- `InvalidWorkingDir` — The requested working directory is not an absolute UTF-8 path.
- `Backtrack` — A backtrack must point at a position that this Session's conversation has recorded.
  - `session` — The Session the owner addressed.
  - `to` — The position the owner pointed at.
  - `reason` — Why the position cannot be a target.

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
- `max_rounds_per_run` — Maximum number of Rounds in one Run.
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
    pub scope: enco_core::SecretScope,
    pub version: u64,
    pub members: std::collections::BTreeSet<enco_core::NodeName>,
    pub standing: SecretStanding,
}
```

One record that holds a value, as a node's owner sees it: never the value.

- `name` — The secret's name.
- `scope` — Where it is kept.
- `version` — How often the name was set or removed there.
- `members` — The members that can open it, in name order.
- `standing` — How it stands on this node.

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

## enum `Located`

`src/ports/store/lookup.rs`

```rust
pub enum Located<T> {
    Here(T),
    Elsewhere(RootElsewhere),
}
```

Where a Session is, as this node knows it: here, or a root that another node holds.

It serializes as what it contains; only a root another node holds has a `holder`.

- `Here` — This node holds the Session; what was asked about it.
- `Elsewhere` — Another node holds it; what the root directory says of it.

### `Located::name`

`src/kernel.rs`

```rust
pub fn name(&self) -> &SessionName
```

The Session's name.

### `Located::archived`

`src/kernel.rs`

```rust
pub fn archived(&self) -> bool
```

Whether the Session is archived; a root another node holds is listed until it is.

### `Located::here`

```rust
pub fn here(self) -> Option<T>
```

What is here; none for a root another node holds.

### `Located::map`

```rust
pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Located<U>
```

The same place, with `f` applied to what is here.

Implements:

```rust
impl<T: Clone> Clone for Located<T>
impl<T: Debug> Debug for Located<T>
impl<T: Eq> Eq for Located<T>
impl<T: PartialEq> PartialEq for Located<T>
impl<T> Serialize for Located<T> where T: Serialize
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

## enum `NodeConfigurationChange`

`src/registry/node.rs`

```rust
pub enum NodeConfigurationChange {
    Sections(Vec<String>),
    Removed,
}
```

What a registration did to `node/config.toml`.

- `Sections` — It registered a configuration in which these sections differ from the one before.
- `Removed` — It removed the node's registered configuration.

Implements:

```rust
impl Clone for NodeConfigurationChange
impl Debug for NodeConfigurationChange
impl Eq for NodeConfigurationChange
impl PartialEq for NodeConfigurationChange
impl Serialize for NodeConfigurationChange
```

## struct `NodeDescription`

`src/ports/composer.rs`

```rust
pub struct NodeDescription {
    pub name: NodeName,
    pub environment: Vec<crate::Variable>,
}
```

The node running a Round, as a Session with the owner's context is told of it.

- `name` — The node's name in the Space.
- `environment` — The variables registered for the processes Enco starts, each as a process started on
  this node was given it when the Round began, in name order.

Implements:

```rust
impl Clone for NodeDescription
```

## struct `NodeIntent`

`src/ports/store/registry.rs`

```rust
pub struct NodeIntent {
    pub registrations: std::collections::BTreeMap<NodeRegistrationId, NodeRegistration>,
}
```

The registrations of one node's own intent, in the order the node counted them.

- `registrations` — Each registration by its identity.

Implements:

```rust
impl Clone for NodeIntent
impl Default for NodeIntent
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
    pub configuration: NodeChange<NodeConfiguration>,
    pub instructions: NodeChange<Instructions>,
}
```

One intentional change to this node's own intent; its parts are accepted or rejected
together.

- `initiator` — Caller responsible for this change.
- `base` — The node's latest own registration when the request was prepared; none before its first.
- `configuration` — What to do to `node/config.toml`.
- `instructions` — What to do to `node/AGENTS.md`.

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

## enum `NotTaken`

`src/ports/store/error.rs`

```rust
pub enum NotTaken {
    Stopped {
        reason: String,
    },
    Failed {
        reason: String,
    },
    Lacking,
}
```

Why the member that leads the control plane took nothing of a command handed to it.

Its text speaks of that member, so whoever shows it names the member first.

- `Stopped` — Its replica of the control plane stopped after a failure; it takes nothing until its
  host restarts.
  - `reason` — Why it stopped.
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
rows is `SecretStanding::Open`.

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

## enum `PluginChange`

`src/registry/request.rs`

```rust
pub enum PluginChange {
    Factory,
    Code {
        source: ContentHash,
        sdk: ContentHash,
        artifact: ArtifactSource,
    },
    Remove,
    Rename(PluginName),
}
```

One plugin's contribution to an atomic registration.

- `Factory` — Current embedded code for a factory plugin without a source directory.
- `Code` — A component built from source intent.
  - `source` — Source tree already persisted by the host.
  - `sdk` — Content address of the SDK the source was built with.
  - `artifact` — Compiled component offered for validation.
- `Remove` — Remove the identity associated with the registered source name.
- `Rename` — Change a registered name without changing code or settings.

## enum `PluginChangeKind`

`src/registry/changes.rs`

```rust
pub enum PluginChangeKind {
    Created,
    Renamed {
        from: PluginName,
    },
    Removed,
    Code {
        selected: Box<SelectedCode>,
    },
    Factory {
        selected: Box<SelectedCode>,
    },
    Settings {
        selected: Box<SelectedCode>,
    },
}
```

Accepted changes to one plugin; each variant carries only its own facts.

- `Created` — A previously unnamed plugin acquired a name.
- `Renamed` — The accepted name changed while retaining the plugin.
  - `from` — Name before this registration.
- `Removed` — The accepted name was removed.
- `Code` — Source selected new code.
  - `selected` — Selected code and how it stands now.
- `Factory` — The host's factory code was selected.
  - `selected` — Selected code and how it stands now.
- `Settings` — New settings were paired with the plugin's registered code.
  - `selected` — Selected code and how it stands now.

### `PluginChangeKind::selected`

```rust
pub fn selected(&self) -> Option<&SelectedCode>
```

Code selected by this change, including factory code it followed.

Implements:

```rust
impl Clone for PluginChangeKind
impl Debug for PluginChangeKind
impl Serialize for PluginChangeKind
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
    pub standing: Standing,
}
```

What runs for one plugin, and how that differs from its registered intent.

- `id` — Immutable plugin identity.
- `name` — Its registered name, or the name it runs under after a registration removed it.
- `running` — What runs now.
- `rollback_target` — Retained code to roll back to, before this host's factory code.
- `summary` — Summary of the selected component.
- `users` — Configured users of the running name.
- `standing` — How what runs stands against the registered intent.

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
- `owner_context` — Whether composition receives the owner instructions and memories.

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

## enum `Referrer`

`src/registry/cause.rs`

```rust
pub enum Referrer {
    User {
        user: String,
    },
    Settings,
}
```

What in the configuration refers to a plugin name.

- `User` — A configured caller naming the plugin.
  - `user` — The user, such as `profile default.reply`.
- `Settings` — The plugin's own `[plugin.<name>]` table.

Implements:

```rust
impl Clone for Referrer
impl Debug for Referrer
impl Display for Referrer
impl Eq for Referrer
impl PartialEq for Referrer
impl Serialize for Referrer
```

## struct `Registered`

`src/registry/request.rs`

```rust
pub struct Registered {
    pub registration: RegistrationRecord,
    pub changes: Vec<UnitChange>,
    pub generations: Vec<GenerationRecord>,
    pub configuration: Option<ConfigGeneration>,
    pub probes: Vec<Probe>,
    pub users: Vec<String>,
    pub unfollowed: Option<RegistryError>,
    pub warnings: Vec<String>,
}
```

The result of one accepted registration, with the evidence gathered before acceptance.

- `registration` — The accepted registration.
- `changes` — The same named, typed description returned by registration history.
- `generations` — Newly registered plugin content.
- `configuration` — Newly registered configuration, when present.
- `probes` — Calls which verified new endpoint uses.
- `users` — Configured users affected by this registration.
- `unfollowed` — Why this node does not run the registration yet, when it could not follow through it;
  in JSON, its message.

  The registration stands. `Registry::catch_up` says when the node tries again.
- `warnings` — Post-commit cleanup errors; the registration has already been accepted.

Implements:

```rust
impl Serialize for Registered
```

## struct `RegisteredInstructions`

`src/registry/instructions.rs`

```rust
pub struct RegisteredInstructions {
    pub registration: RegistrationId,
    pub text: Instructions,
}
```

One registered file of standing instructions.

- `registration` — The registration that last changed the file.
- `text` — The file's text.

Implements:

```rust
impl Clone for RegisteredInstructions
impl Debug for RegisteredInstructions
impl Eq for RegisteredInstructions
impl PartialEq for RegisteredInstructions
```

## struct `RegisteredIntent`

`src/registry/intent.rs`

```rust
pub struct RegisteredIntent<N = NodeName> {
    pub base: Option<RegistrationBase>,
    pub plugins: std::collections::BTreeMap<PluginName, RegisteredPlugin>,
    pub instructions: std::collections::BTreeMap<InstructionsFile, RegisteredInstructions>,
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
pub fn configuration(&self) -> Option<&ConfigGeneration>
```

The accepted configuration, absent only during bootstrap preparation.

### `RegisteredIntent::accepted`

```rust
pub fn accepted(&self) -> Result<&RegistrationBase, RegistryError>
```

Require an accepted view for inspection or restoration.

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

### `RegisteredIntent::rewind_scope`

`src/registry/rewind.rs`

```rust
pub fn rewind_scope(&self, target: &Self) -> RewindScope
```

Names are not rewound: each plugin keeps the directory of its latest name.

Implements:

```rust
impl<N: Clone> Clone for RegisteredIntent<N>
```

## struct `RegisteredNodeIntent`

`src/registry/node.rs`

```rust
pub struct RegisteredNodeIntent {
    pub registration: Option<NodeRegistrationRef>,
    pub configuration: Option<RegisteredNodeUnit<NodeConfiguration>>,
    pub instructions: Option<RegisteredNodeUnit<Instructions>>,
}
```

What this node's own registrations leave registered at one point of their history.

- `registration` — The latest of the node's own registrations included; none before its first.
- `configuration` — `node/config.toml`, when the node registers one.
- `instructions` — `node/AGENTS.md`, when the node registers one.

### `RegisteredNodeIntent::rewind_units`

`src/registry/rewind.rs`

```rust
pub fn rewind_units(&self, target: &Self, paths: Option<&[IntentPath]>) -> Result<BTreeSet<NodeUnit>, ScopeError>
```

The units a rewind from this state, the latest registered, to `target` writes: those
`paths` name, or without paths every unit whose registered content differs.

A path names a unit while either state registers it.

Implements:

```rust
impl Clone for RegisteredNodeIntent
impl Debug for RegisteredNodeIntent
impl Default for RegisteredNodeIntent
impl PartialEq for RegisteredNodeIntent
```

## struct `RegisteredNodeUnit`

`src/registry/node.rs`

```rust
pub struct RegisteredNodeUnit<T> {
    pub registration: NodeRegistrationRef,
    pub content: T,
}
```

One unit of this node's own intent as registered: its content, and the registration that
left it so.

- `registration` — The registration that last changed the unit.
- `content` — What the unit holds.

Implements:

```rust
impl<T: Clone> Clone for RegisteredNodeUnit<T>
impl<T: Debug> Debug for RegisteredNodeUnit<T>
impl<T: PartialEq> PartialEq for RegisteredNodeUnit<T>
```

## struct `RegisteredPlugin`

`src/registry/intent.rs`

```rust
pub struct RegisteredPlugin {
    pub id: PluginId,
    pub named_by: Option<RegistrationId>,
    pub code: Option<RegisteredSource>,
    pub selected: Option<Selection>,
    pub factory: Option<FactoryStatus>,
}
```

An accepted name, plus the code choice and current host implementation available to it.

- `id` — Immutable plugin identity.
- `named_by` — Registration that supplied this name; absent for a newly supplied factory name.
- `code` — What the latest registration that chose code for it chose; absent for a factory name
  that none has given code.
- `selected` — Code selected by the latest registration that gave the plugin code; absent for a name
  this host reserves that no registration has given code.
- `factory` — Host-owned code, when the name is reserved.

### `RegisteredPlugin::source`

```rust
pub fn source(&self) -> Option<ContentHash>
```

Address of the accepted source directory, absent when following factory code.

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

## enum `RegisteredSource`

`src/registry/intent.rs`

```rust
pub enum RegisteredSource {
    Directory {
        registration: RegistrationId,
        source: ContentHash,
        sdk: ContentHash,
        artifact: ContentHash,
    },
    Factory {
        registration: RegistrationId,
    },
}
```

The code a registration chose for a plugin by intent, independent of mechanical recovery.

- `Directory` — A source directory in the home.
  - `registration` — The registration that registered the directory.
  - `source` — Content-addressed source tree owned by the store.
  - `sdk` — Content address of the SDK the directory was built with.
  - `artifact` — The component bytes the directory was built into.
- `Factory` — The host's factory code, which names no bytes: each node runs its own host's.
  - `registration` — The registration that chose to follow the host.

### `RegisteredSource::registration`

```rust
pub fn registration(&self) -> RegistrationId
```

The registration that made the choice.

### `RegisteredSource::source`

```rust
pub fn source(&self) -> Option<ContentHash>
```

Address of the selected source directory, absent for factory code.

### `RegisteredSource::artifact`

```rust
pub fn artifact(&self) -> Option<ContentHash>
```

The component bytes the selected source directory was built into, absent for factory
code.

### `RegisteredSource::matches_source_artifact`

```rust
pub fn matches_source_artifact(&self, artifact: ContentHash) -> bool
```

A source build matches only a registered directory choice, even when factory bytes coincide.

Implements:

```rust
impl Clone for RegisteredSource
impl Copy for RegisteredSource
impl Debug for RegisteredSource
impl Eq for RegisteredSource
impl PartialEq for RegisteredSource
impl Serialize for RegisteredSource
```

## struct `RegistrationBase`

`src/registry/intent.rs`

```rust
pub struct RegistrationBase {
    pub id: RegistrationId,
    pub configuration: ConfigGeneration,
}
```

An accepted history position always has a complete configuration.

- `id` — Latest registration included in this view.
- `configuration` — Configuration selected by the latest configuration registration in the view.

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

`src/registry/history.rs`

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
- `changes` — Typed changes derived from the accepted rows.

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
    pub configuration: Option<ConfigurationSource>,
    pub plugins: std::collections::BTreeMap<PluginName, PluginChange>,
    pub instructions: InstructionsChanges,
}
```

One intentional change. All supplied parts are accepted or rejected together.

- `initiator` — Caller responsible for this change.
- `base` — Last accepted registration used to prepare the request; absent only on first boot.
- `configuration` — A changed configuration document, or the initial document at startup.
- `plugins` — Code, removal and name changes keyed by their user-facing names.
- `instructions` — The standing instructions that changed: each file's new text, or none to remove it.

## struct `Registry`

`src/registry.rs`

```rust
pub struct Registry {
    /* private fields */
}
```

Routing is published only after the durable mutation commits, and again whenever this
node's open secrets change.

### `Registry::rollback`

`src/registry/activation.rs`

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

The target's code is obtained and loaded and its new uses are probed outside the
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

### `Registry::report`

`src/registry/health.rs`

```rust
pub async fn report(&self, code: &CodeRef, verdict: Verdict, session: Option<SessionId>) -> Result<(), RegistryError>
```

Only the current trial's attributable failures change health; late reports, and reports
about factory code, which is never on trial, are harmless.

### `Registry::history`

`src/registry/history.rs`

```rust
pub async fn history(&self, before: Option<&RegistrationRef>, limit: usize) -> Result<Vec<RegistrationDetails>, RegistryError>
```

Read the accepted changes of both scopes newest first, stopping before the supplied
cursor.

### `Registry::registration`

`src/registry/history.rs`

```rust
pub async fn registration(&self, id: &RegistrationRef) -> Result<RegistrationDetails, RegistryError>
```

Read one accepted registration of either scope.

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

### `Registry::check_rename`

`src/registry/registration.rs`

```rust
pub async fn check_rename(&self, name: &PluginName, to: &PluginName) -> Result<(), RegistryError>
```

Check the same rename candidate before the host moves its source directory.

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
pub async fn open<E>(deps: RegistryDeps, first: impl AsyncFnOnce(&mut FirstStart<'_>) -> Result<RegistrationRequest, E>, registry_error: impl Fn(RegistryError) -> E) -> Result<Arc<Self>, E>
```

Restore registered behavior; only a registry without a Space registration consumes
initial intent, which `first` prepares.

`first` gives the Space's first registration, and may have a change to the node's own
intent admitted before it prepares that. Both are checked before either is committed.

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
    NoRegistrations,
    Intent(String),
    Store(crate::StoreError),
    Control(crate::ControlError),
    Unobtained(crate::Unobtained),
    FactoryIdentity(PluginName),
    UnknownPlugin(PluginName),
    Rejected(Vec<Cause>),
    EmptyRequest,
    NotFactory(PluginName),
    FactoryRemoval(PluginName),
    FactoryNotShipped(PluginName),
    UnknownGeneration(GenerationId),
    UnknownRegistration {
        registration: RegistrationId,
        latest: RegistrationId,
    },
    OtherNode {
        registration: NodeRegistrationRef,
        node: NodeName,
    },
    UnknownNodeRegistration {
        registration: NodeRegistrationRef,
        latest: Option<NodeRegistrationRef>,
    },
    Config(crate::SettingsError),
    NodeConfig(crate::SettingsError),
    Bootstrap(String),
    TableOwner(String),
    NoRollbackTarget,
    Conflict(String),
    Stopped,
}
```

An explicit registry operation could not complete.

- `NoRegistrations` — No registration exists yet; only bootstrap preparation may use an empty baseline.
- `Intent` — Recorded facts cannot form a complete accepted view.
- `Store` — A durable operation failed.
- `Control` — This node has no decision of the control plane on a registration.
- `Unobtained` — Component bytes this node lacks were obtained from no other member.
- `FactoryIdentity` — A stored factory identity differs from the host's reserved identity.
- `UnknownPlugin` — No registered plugin matches this name.
- `Rejected` — The intent is rejected; each cause names the part it concerns.
- `EmptyRequest` — A registration request supplied no change.
- `NotFactory` — Factory intent was requested for a name the host does not reserve.
- `FactoryRemoval` — Removal was requested for a host-reserved name; factory intent replaces source instead.
- `FactoryNotShipped` — A registration gives a plugin this host's factory code, and this host ships none for it.
- `UnknownGeneration` — No generation has this identity.
- `UnknownRegistration` — No accepted change has this structural position.
  - `registration` — Requested position.
  - `latest` — Latest accepted position.
- `OtherNode` — The registration is of another node's own intent, which only that node holds.
  - `registration` — The registration asked for.
  - `node` — This node's name.
- `UnknownNodeRegistration` — This node has no registration of its own with this number.
  - `registration` — The registration asked for.
  - `latest` — The latest of this node's own registrations; none before its first.
- `Config` — Registered kernel settings cannot be interpreted by this host.
- `NodeConfig` — This node's own registered configuration cannot be interpreted by this host.
- `Bootstrap` — No initial document is available for the first configuration registration.
- `TableOwner` — The host composition assigns a table to more than one owner.
- `NoRollbackTarget` — No accepted change remains to roll back.
- `Conflict` — The active code or target health changed while the target was prepared.
- `Stopped` — The operation was told to stop, and stopped before it wrote anything.

### `RegistryError::decision_unknown`

```rust
pub fn decision_unknown(&self) -> bool
```

Whether the failure is a registration the control plane took, or may have taken, whose
decision is not known here.

### `RegistryError::is_space_failure`

```rust
pub fn is_space_failure(&self) -> bool
```

Whether the failure happened across the Space while this node's own store is whole.

Implements:

```rust
impl Clone for RegistryError
impl Debug for RegistryError
impl Display for RegistryError
impl Error for RegistryError
impl From<ControlError> for RegistryError
impl From<FetchError> for RegistryError
impl From<StoreError> for RegistryError
impl From<SubmitError> for RegistryError
impl From<Unobtained> for RegistryError
impl Serialize for RegistryError
```

## struct `RegistryState`

`src/ports/store/registry.rs`

```rust
pub struct RegistryState {
    pub intent: AcceptedIntent,
    pub node: NodeState,
    pub node_intent: NodeIntent,
}
```

Durable facts; compiled code and admission are projections of them.

- `intent` — The registrations the control plane has accepted, as far as this node has applied it; a
  member that applied as far holds the same.
- `node` — What runs on this node and how it fared.
- `node_intent` — The registrations of this node's own intent, which no other node holds.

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
}
```

The first reply model of a profile that is in effect on this node, where a Session's next
request goes unless that model fails.

- `endpoint` — The endpoint's configured name.
- `model` — The model the endpoint runs.
- `window` — The endpoint's context window in tokens.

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
    pub skipped: Vec<EndpointFailure>,
    pub previous_usage: Option<Usage>,
    pub overflowed: Option<Overflowed>,
}
```

The reply model the kernel selected, and why earlier candidates were passed over.

- `budget` — Limits of the selected model.
- `accepts` — Non-text inputs accepted by the selected reply endpoint.
- `skipped` — Candidates before it that are unavailable or exhausted in this Run, in configured order.
- `previous_usage` — Token usage reported for `previous_plan`, present only when this target's combination
  served it: another model counts tokens differently.
- `overflowed` — The latest plan this target's combination turned away as too large in this Round that the
  transcript still holds every Log item of, a reply or a summary.

Implements:

```rust
impl Clone for ReplyTarget
```

## struct `RewindScope`

`src/registry/rewind.rs`

```rust
pub struct RewindScope {
    /* private fields */
}
```

The paths a rewind between two accepted states can address, decided once for every caller.

### `RewindScope::changed`

```rust
pub fn changed(&self) -> Result<RewindSelection, ScopeError>
```

Every path whose registered value differs.

### `RewindScope::select`

```rust
pub fn select(&self, paths: &[IntentPath]) -> Result<RewindSelection, ScopeError>
```

Exactly the listed paths, each addressed by its name.

### `RewindScope::registers`

```rust
pub fn registers(&self, path: &IntentPath) -> bool
```

Whether either state registers a unit at `path`, so that an explicit path addresses it.

`config.toml` is always registered, and a unit of a node's own intent is none of the
Space's.

### `RewindScope::addressable`

```rust
pub fn addressable(&self, id: PluginId) -> Option<&PluginName>
```

The directory of an identity when an explicit path addresses exactly that identity.

### `RewindScope::collisions`

```rust
pub fn collisions(&self, ids: impl IntoIterator<Item = PluginId>) -> BTreeSet<PluginName>
```

Directories that several of these identities would be written to.

## struct `RewindSelection`

`src/registry/rewind.rs`

```rust
pub struct RewindSelection {
    pub configuration: bool,
    pub plugins: std::collections::BTreeMap<PluginId, PluginName>,
    pub instructions: std::collections::BTreeSet<InstructionsFile>,
}
```

The configuration file, plugin directories and instruction files one rewind writes.

- `configuration` — Whether `config.toml` is written.
- `plugins` — Each selected identity and the directory it is written to.
- `instructions` — The files of standing instructions it writes, or removes where the target has none.

Implements:

```rust
impl Default for RewindSelection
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

## struct `RootElsewhere`

`src/ports/store/lookup.rs`

```rust
pub struct RootElsewhere {
    pub id: SessionId,
    pub name: SessionName,
    pub created_at: DateTime<Utc>,
    pub holder: Holder,
}
```

A root another node holds, as the root directory lists it while it is unarchived: this node has
neither a row nor a Log for it.

- `id` — The root's identity.
- `name` — The root's name.
- `created_at` — When it was created.
- `holder` — The node that holds it.

Implements:

```rust
impl Clone for RootElsewhere
impl Debug for RootElsewhere
impl Eq for RootElsewhere
impl PartialEq for RootElsewhere
impl Serialize for RootElsewhere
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

## enum `ScopeError`

`src/registry/rewind.rs`

```rust
pub enum ScopeError {
    Unknown(IntentPath),
    Collision(PluginName),
    OtherScope(IntentPath),
}
```

A requested rewind that the scope cannot address.

- `Unknown` — Neither state registers anything at the path.
- `Collision` — Two selected identities would be written to the same directory.
- `OtherScope` — The path is a unit of the other scope than the registration rewound to.

  The Space's registrations hold no unit of a node's own intent, and a node's own hold no
  other.

Implements:

```rust
impl Debug for ScopeError
```

## enum `SecretStanding`

`src/ports/secrets.rs`

```rust
pub enum SecretStanding {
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
impl Clone for SecretStanding
impl Debug for SecretStanding
impl Eq for SecretStanding
impl PartialEq for SecretStanding
impl Serialize for SecretStanding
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
    pub scope: enco_core::SecretScope,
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

## struct `SelectedCode`

`src/registry/changes.rs`

```rust
pub struct SelectedCode {
    pub health: Option<Health>,
    pub active: bool,
}
```

Code a registration selected, as it stands now on this node.

It stands as the reference the registration wrote while its plugin runs it, else as
following it writes on this host.

- `health` — Its standing on this node, absent for factory code, which is never on trial.
- `active` — Whether its plugin still runs it; a trial generation that does not was never promoted.

Implements:

```rust
impl Clone for SelectedCode
impl Debug for SelectedCode
impl Serialize for SelectedCode
```

## struct `Selection`

`src/registry/intent.rs`

```rust
pub struct Selection {
    pub registration: RegistrationId,
    pub settings: PluginSettings,
    pub origin: Option<Origin>,
    pub source: CodeSource,
    pub here: Option<PluginActivation>,
    pub health: Option<Health>,
}
```

The code the registered intent selects for a plugin, and how it stands on this node.

The selection is intent, the same on every node: code that follows the host names no bytes.

- `registration` — The registration that selected it.
- `settings` — The settings it runs with; factory code run as itself runs with empty settings.
- `origin` — The code the generation it brought runs with, absent for factory code run as itself.
- `source` — How its code entered the registry.
- `here` — The reference following it writes on this node.

  It runs this host's factory code when it follows the host, and is absent when it does
  and this host ships none for the plugin.
- `health` — The standing of `here` on this node; absent when it was never tried here, and for
  factory code run as itself, which is never on trial.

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

The answer to whoever acts on an archived Session: it takes no input and no command, and only its
history is left.

- `name` — The name it had.
- `ids` — The archived Sessions meant whose history this node has: several when a name was given that
  each of them had.

  Empty when the history is on another node, or when there is none.

### `SessionArchived::here`

```rust
pub fn here(session: SessionRef) -> Self
```

The answer about `session`, which this node holds.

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

## enum `SessionLookupError`

`src/ports/store/lookup.rs`

```rust
pub enum SessionLookupError {
    InvalidName(InvalidSessionName),
    Unknown(SessionSelector),
    Archived(SessionArchived),
    ChildNotFound(SessionName),
    HeldElsewhere(RootElsewhere),
}
```

Why a name or an ID given by the owner leads to no Session to act on.

- `InvalidName` — The name breaks the rule for name segments.
- `Unknown` — This node knows of no Session that has this ID, or that has or had this name.
- `Archived` — Only archived Sessions answer to the name or the ID.
- `ChildNotFound` — A child Session that does not exist yet; only its parent creates it.
- `HeldElsewhere` — Another node holds the root, so this node has neither the Session nor its children.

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
    pub reply: Result<ReplyModel, NoReplyModel>,
    pub children: usize,
    pub running_children: usize,
    pub run: RunState,
    pub context: ContextUsage,
}
```

One Session as its owner reads it, from its actor, its Log and the running configuration.

- `session` — Durable Session metadata.
- `reply` — Where its next reply request goes on this node, or why it has nowhere to go.
- `children` — Number of its unarchived direct children.
- `running_children` — Number of those children running a Run now.
- `run` — Where it stands between and within Runs.
- `context` — How much context its current conversation uses.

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
    pub running: bool,
    pub waiting: Option<usize>,
    pub stopped: Option<String>,
}
```

A Session on this node with its live execution status, which serializes beside the record's own
fields.

- `session` — Durable Session metadata.
- `running` — Whether a Run is currently executing.
- `waiting` — FIFO position while awaiting a child Run slot, starting at one.
- `stopped` — Storage failure that stopped this actor, if any.

Implements:

```rust
impl Serialize for SessionStatus
```

## struct `SessionViews`

`src/ports/store.rs`

```rust
pub struct SessionViews {
    pub committed: SessionRecord,
    pub ahead: Vec<SessionRecord>,
}
```

One Session's views, from the one its Rounds read now to its effective view.

- `committed` — The row its own Log and recorded facts give, which its Rounds and its descendants' Rounds
  read.
- `ahead` — The committed row after each pending Event in Inbox order, the last being the effective
  view; empty when nothing is pending.

  The actor consumes the commands acting on the Session in Inbox order, a prefix at a time,
  so any of these may become its committed view.

Implements:

```rust
impl Clone for SessionViews
impl Debug for SessionViews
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

## enum `Standing`

`src/registry/status.rs`

```rust
pub enum Standing {
    Registered {
        differences: Vec<Difference>,
    },
    Removed {
        by: RegistrationId,
    },
}
```

How the running layer of one plugin stands against its registered layer.

- `Registered` — No difference is listed when what runs agrees, or when nothing runs.
  - `differences` — The layers that differ.
- `Removed` — A registration removed the plugin, and mechanical recovery still runs it.
  - `by` — Registration that removed it.

Implements:

```rust
impl Clone for Standing
impl Debug for Standing
impl Eq for Standing
impl PartialEq for Standing
impl Serialize for Standing
```

## struct `Status`

`src/kernel.rs`

```rust
pub struct Status {
    pub timezone: Tz,
    pub node: NodeId,
    pub safe_mode: bool,
    pub profiles: Vec<ProfileName>,
    pub sessions: Vec<Located<SessionStatus>>,
    pub scheduler_stopped: Option<String>,
    pub control_plane: ControlPlane,
}
```

Current node and Session execution state.

- `timezone` — Owner's timezone from the selected configuration.
- `node` — Persistent node identity.
- `safe_mode` — Policy observed at the next Round boundary.
- `profiles` — Available profile names; endpoint credentials are never exposed.
- `sessions` — Every Session this node knows, as `Kernel::sessions` lists them.
- `scheduler_stopped` — Failure that stopped the Scheduler, if any.
- `control_plane` — The Space's control plane as this node has applied it.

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
- `Fenced` — The caller does not own this Session generation.
  - `session` — Session being committed.
  - `binding` — Current execution owner.
  - `epoch` — Generation supplied by the writer.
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

## enum `ToolOwner`

`src/registry/admission.rs`

```rust
pub enum ToolOwner {
    Host,
    Plugins(Vec<PluginName>),
}
```

Who else exports a conflicting tool name.

- `Host` — A tool provided by the host.
- `Plugins` — Other plugins exporting the same name.

Implements:

```rust
impl Clone for ToolOwner
impl Debug for ToolOwner
impl Display for ToolOwner
impl Eq for ToolOwner
impl PartialEq for ToolOwner
impl Serialize for ToolOwner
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

## struct `TranscriptItem`

`src/ports/composer.rs`

```rust
pub struct TranscriptItem {
    pub pos: LogPos,
    pub message: Message,
    pub provider: Option<CodeRef>,
    pub event: Option<Event>,
}
```

One canonical message and its immutable source.

- `pos` — Position of the originating fact.
- `message` — Canonical message used when resolving a plan reference.
- `provider` — Provider code of the producing Attempt, present only for Assistant messages.
- `event` — Consumed Inbox Event, present only for inputs; the composer narrates its circumstances.

Implements:

```rust
impl Clone for TranscriptItem
impl Debug for TranscriptItem
```

## enum `Unavailable`

`src/ports/store/control.rs`

```rust
pub enum Unavailable {
    Stopped {
        reason: String,
    },
    Unreached {
        leader: NodeName,
    },
    SpaceVersion {
        leader: NodeName,
        ours: u32,
        theirs: u32,
    },
}
```

Why the Space's control plane takes no command from this node.

Meanwhile the Sessions this node holds run on, delegating and archiving their children as
before, and registrations of this node's own intent and its local secrets are written.
Creating or archiving a root, registering the shared intent, setting a Space secret, having a
node join and removing a member fail with the reason this names.

- `Stopped` — This node's replica of the control plane stopped after a failure; it takes and applies
  nothing until the host restarts.
  - `reason` — Why it stopped.
- `Unreached` — This node does not lead the control plane and is not connected with the member that
  does.
  - `leader` — The member that leads.
- `SpaceVersion` — The member that leads speaks another Space version, and nodes of different versions do
  not connect.
  - `leader` — The member that leads.
  - `ours` — The version this node speaks.
  - `theirs` — The version the leader speaks.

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
    Configuration {
        sections: Vec<String>,
    },
    Instructions {
        file: InstructionsFile,
        change: InstructionsChangeKind,
    },
    NodeConfiguration {
        change: NodeConfigurationChange,
    },
    NodeInstructions {
        change: InstructionsChangeKind,
    },
}
```

One path's accepted change, named at the registration where it happened.

- `Plugin` — An accepted plugin change under its name at this registration.
  - `name` — Name at the time of the change.
  - `change` — What changed for this plugin.
- `Configuration` — Configuration sections changed under their declared ownership; the registration that
  changes them is the configuration's identity.
  - `sections` — Changed sections at the granularity declared by their owners.
- `Instructions` — A file of standing instructions was given a text, or removed.
  - `file` — Which file changed: the owner's, or a profile's.
  - `change` — What the registration did to it.
- `NodeConfiguration` — The node's own configuration, `node/config.toml`, was registered or removed.
  - `change` — What the registration did to it.
- `NodeInstructions` — The node instructions, `node/AGENTS.md`, were given a text, or removed.
  - `change` — What the registration did to them.

### `UnitChange::path`

```rust
pub fn path(&self) -> IntentPath
```

The public path used by history, status and rewind.

Implements:

```rust
impl Clone for UnitChange
impl Debug for UnitChange
impl Serialize for UnitChange
```

## struct `UnknownNodes`

`src/registry/status.rs`

```rust
pub struct UnknownNodes {
    pub table: String,
    pub nodes: Vec<NodeName>,
}
```

An entry of the configuration whose `nodes` name nodes that are not members of the Space.

They were members when the configuration was registered, and were removed since.

- `table` — The entry's table, such as `endpoint.local` or `channel.telegram`.
- `nodes` — The names that are no member's, in the entry's order.

Implements:

```rust
impl Clone for UnknownNodes
impl Debug for UnknownNodes
impl Eq for UnknownNodes
impl PartialEq for UnknownNodes
impl Serialize for UnknownNodes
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
    pub target: UseRef,
    pub causes: Vec<Cause>,
}
```

One current configured use that cannot be served by the selected exports.

- `user` — Configured consumer, such as `memory.embedding`.
- `target` — Configuration entry named by that consumer.
- `causes` — Why the selected exports cannot serve it.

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

## enum `UseRef`

`src/registry.rs`

```rust
pub enum UseRef {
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

The configuration entry a use names, without copying its invocation parameters.

- `Channel` — A named channel connection.
  - `name` — Name in the channel table.
- `Endpoint` — A named model service.
  - `endpoint` — Name in the endpoint table.
- `Composer` — A profile's composer selection and options.
  - `profile` — Name in the profile table.

Implements:

```rust
impl Clone for UseRef
impl Debug for UseRef
impl Display for UseRef
impl Eq for UseRef
impl PartialEq for UseRef
impl Serialize for UseRef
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

## struct `Variable`

`src/environment.rs`

```rust
pub struct Variable {
    pub name: VariableName,
    pub value: VariableValue,
    pub origin: enco_core::Scope,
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
impl Eq for Variable
impl PartialEq for Variable
impl Serialize for Variable
```

## struct `VariableName`

`src/environment.rs`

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

`src/environment.rs`

```rust
pub enum VariableValue {
    Text(String),
    Secret(enco_core::SecretName),
    Unset(enco_core::SecretName),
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
impl Eq for VariableValue
impl PartialEq for VariableValue
impl Serialize for VariableValue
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
    pub instructions: std::collections::BTreeMap<InstructionsFile, RegisteredInstructions>,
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

## trait `Channel`

`src/ports/channel.rs`

```rust
pub trait Channel: Send + Sync
```

Opens accounts through one loaded, pure protocol mapper.

### `Channel::open`

```rust
async fn open(&self, settings: &ChannelSettings, code: CodeRef, store: Arc<dyn Store>) -> Result<Arc<dyn ChannelAdapter>, ChannelCallError>
```

Bind transport settings and identify the account, recording this mapper code for all calls.

## trait `ChannelAdapter`

`src/ports/channel.rs`

```rust
pub trait ChannelAdapter: Send + Sync
```

One identified account, using the same mapper code until it is stopped.

### `ChannelAdapter::identity`

```rust
fn identity(&self) -> ChannelIdentity
```

The stable account reached by this connection.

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
async fn activity(&self, target: &str, replies_here: bool, shown: Option<&str>, update: &ChannelActivityUpdate) -> Result<Option<ChannelSent>, ChannelCallError>
```

Create, refresh, rewrite or remove a Run's view; returns the recorded response, if any.

### `ChannelAdapter::presence`

```rust
async fn presence(&self, target: &str, view: &ChannelActivity) -> Result<(), ChannelCallError>
```

Show in `target` that the Agent is working on `view`, when the protocol can; nothing is
kept.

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

### `Store::sessions`

```rust
async fn sessions(&self) -> Result<Vec<Located<SessionRecord>>, StoreError>
```

Every Session this node knows, read in one transaction: those it holds, archived ones
included, and the unarchived roots other nodes hold.

Those it holds are in their effective view. A root is held by the node it was created to run
on, also once that node was removed from the Space.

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

### `Store::unarchived_views`

```rust
async fn unarchived_views(&self) -> Result<Vec<SessionViews>, StoreError>
```

Every unarchived Session with each view its Rounds may read from now on, read in one
transaction.

### `Store::look_up`

```rust
async fn look_up(&self, selector: &SessionSelector) -> Result<Result<Located<SessionRecord>, SessionLookupError>, StoreError>
```

Find the one of `Store::sessions` that `selector` names, or why there is none, read in
one transaction.

A name finds an unarchived Session, and an ID one that is archived too. A name under a root
that another node holds is for that node to find, and fails with `HeldElsewhere`.

A name that only archived Sessions had fails with `Archived`, and so does the ID of an
archived root that has no row here. The root directory records a root's archive, so every
node says this of a root, whichever held it. Anything else is `Unknown`.

### `Store::session_by_name`

```rust
async fn session_by_name(&self, name: &str) -> Result<Option<SessionRecord>, StoreError>
```

The unarchived Session this node holds under `name`, in its effective view.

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

### `Store::create_root`

```rust
async fn create_root(&self, command: CommandId, root: NewRoot, if_taken: IfTaken) -> Result<SessionId, SubmitError>
```

Have the control plane give a root name a Session, and read which root the request was given.

When an unarchived root holds the name, `if_taken` says whether that root is the one
given or `root` is listed under a numbered name. A listed root starts on this node at
epoch one, in this node's default working directory, and has its row when this returns.

`command` identifies the request. Sent again, it changes nothing and reads the root the
first decision gave. That root may be one another node holds, or archived by now:
`Store::look_up` says.

### `Store::halt_subtree`

```rust
async fn halt_subtree(&self, top: SessionId, source: EventSource, by: Option<SessionRef>, at: DateTime<Utc>) -> Result<Result<Vec<SessionRef>, SessionArchived>, StoreError>
```

Atomically halt the unarchived subtree under `top`; returns it top first, or that `top` is
archived.

`top` receives the halt from `source`, a descendant from its parent; each says that `by`
halted it, or the owner when there is none.

### `Store::archive`

```rust
async fn archive(&self, top: SessionId, by: Option<SessionRef>, at: DateTime<Utc>) -> Result<Result<Vec<SessionRef>, SessionArchived>, SubmitError>
```

Archive a Session with its unarchived subtree; returns those of them on this node, `top`
first, or that `top` was archived already.

The control plane archives a root, on whichever node it runs, and this node a child. Each
Session returned is archived, its name is free, and a halt from the archive waits in its
Inbox: a root's comes from the control plane, any other's from its parent, whoever asked for
the archive, and each says that `by` did, or the owner when there is none. Only the owner
archives a root.

There are none on this node of a root another node holds: that member halts and archives
them when it applies the archive. A root this node knows to be archived is answered without
the control plane.

### `Store::halt_waits`

```rust
async fn halt_waits(&self, session: SessionId) -> Result<bool, StoreError>
```

Whether a halt waits in the Session's Inbox.

It waits from the transaction that wrote it until the Session's actor consumes it, which it
does only between Runs: once none waits, every Run a halt stopped has ended.

### `Store::archived_to_halt`

```rust
async fn archived_to_halt(&self) -> Result<Vec<SessionId>, StoreError>
```

The archived Sessions on this node that have not taken the halt of their archive.

The control plane archives a root's Sessions as this node applies the record, whichever
node asked for it.

### `Store::log`

```rust
async fn log(&self, session: SessionId, after: Option<LogPos>) -> Result<Vec<Entry>, StoreError>
```

Read immutable facts in structural order after an optional position.

### `Store::log_before`

```rust
async fn log_before(&self, session: SessionId, before: Option<LogPos>, limit: usize) -> Result<Vec<Entry>, StoreError>
```

Read at most `limit` entries immediately before `before`, or before the end without it, in
structural order; fewer means the read reached the start of the Log.

### `Store::log_entry`

```rust
async fn log_entry(&self, session: SessionId, pos: LogPos) -> Result<Option<Entry>, StoreError>
```

Read the entry at `pos`, if the Log has one there.

### `Store::child_state`

```rust
async fn child_state(&self, child: SessionId) -> Result<ChildState, StoreError>
```

Fold a child's unconsumed inputs, then its Log, newest first through `ChildStateFold`,
reading only as far back as the fold needs.

### `Store::commit`

```rust
async fn commit(&self, session: SessionId, commit: Commit) -> Result<CommitOutcome, StoreError>
```

Atomically append facts and consume their Inbox inputs after checking ownership and positions.

A halt still waiting once the inputs are consumed rejects, as `Halted`, a commit that creates
a child or sends a message or delegation, and drops its boundaries. Otherwise a child a fact
creates gets its row from that creation record before any delivery, so a delegation's
message reaches it in the same commit.

### `Store::plan`

```rust
async fn plan(&self, hash: &ContentHash) -> Result<ContextPlan, StoreError>
```

Restore a recorded request plan and verify its complete content address.

### `Store::consumed_message`

```rust
async fn consumed_message(&self, protocol: &str, account: &str, conversation: &str, message: &str) -> Result<Option<ConsumedMessage>, StoreError>
```

Find where a channel message with this protocol ID was consumed.

Commands recorded as inputs, such as backtracks, never match.

### `Store::accept`

```rust
async fn accept(&self, events: &[Event], connection: Option<&ConnectionWrite>) -> Result<Vec<Accepted>, StoreError>
```

Atomically accept Events with a connection's state, and with it the protocol update and a
delivery outcome, if any.

Returns how each Event was accepted, in input order. Accepting an update key twice is an
error: the connection checks it before preparing.

### `Store::connection_update_seen`

```rust
async fn connection_update_seen(&self, key: &str, update: &str) -> Result<bool, StoreError>
```

Check durable update acceptance before preparing attachments or creating Sessions.

### `Store::connection`

```rust
async fn connection(&self, key: &str) -> Result<Option<serde_json::Value>, StoreError>
```

Read the state owned by one channel connection.

### `Store::delivery_failures`

```rust
async fn delivery_failures(&self, key: &str) -> Result<Vec<DeliverySettlement>, StoreError>
```

Read recent failed or uncertain deliveries in reverse commit order.

### `Store::delivered_message`

```rust
async fn delivered_message(&self, key: &str, target: &str, message: &str) -> Result<Option<Delivery>, StoreError>
```

Find the connection's delivery to `target` whose confirmed parts include the protocol
message `message`.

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

Local path of a blob, which the Agent reads with its tools; the file holds the bytes as
written.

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

### `Tool::call`

```rust
async fn call(&self, ctx: CallContext, args: serde_json::Map<String, serde_json::Value>) -> Outcome
```

Execute a call whose disclosure and arguments dispatch has already checked.

The arguments fit the tool's schema, with optional properties given as null removed.
Respond to cancellation and wait until started work is quiescent before returning.
Pageable results should fit `ctx.result_budget` and explain how to continue.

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
