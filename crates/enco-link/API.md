<!-- Generated from rustdoc by `cargo xtask docs`. Do not edit. -->
# crate `enco_link`

`src/lib.rs`

The link between this node and the other members of its Space: authenticated connections with
each of them, over iroh.

A connection is held only once its key exchange was the hybrid post-quantum group, both ends
speak one Space version, and each has proven to the other which member it is. The link reads
its keys, the member records and the Space version it is given, and nothing else. It carries
the host's requests between members as bytes; what they say belongs to the host.

Members reach one another at the addresses their records declare, and through the relays
their records declare: a member that declares one serves it from its own process, and the
others trust only the certificate its record names.

The link also hears nodes that ask to join the Space with a ticket: they prove their record's
keys on the connection, present the secret once the member proved itself, and are handed to
the host as applicants.

- enum `BindError` — Why a link did not bind.
- struct `CloseError` — A task of the link had panicked when the link was closed.
- struct `IrohLink` — This node's link to the other members of its Space, over iroh.
- enum `JoinFailure` — Why a join failed: at the joining node, before or in the exchange; at the member, in the exchange.
- struct `KeyFiles` — Where a node keeps the private halves of its keys for the link.
- struct `Keys` — A member's keys for the link, read from its node's key files.
- struct `PublicKeys` — The public halves of a node's keys for the link, as its member record carries them.
- fn `install_crypto_provider` — Install aws-lc-rs as the process's default TLS implementation, unless one is installed.

## enum `BindError`

`src/binding.rs`

```rust
pub enum BindError {
    NotAMember(enco_core::NodeId),
    Endpoint(String),
}
```

Why a link did not bind.

- `NotAMember` — The member the keys belong to is not among the members the link was given.
- `Endpoint` — The endpoint could not be bound, for example because a declared port is in use.

Implements:

```rust
impl Debug for BindError
impl Display for BindError
impl Error for BindError
impl From<BindError> for JoinFailure
```

## struct `CloseError`

`src/link.rs`

```rust
pub struct CloseError(/* private field */);
```

A task of the link had panicked when the link was closed.

Implements:

```rust
impl Debug for CloseError
impl Display for CloseError
impl Error for CloseError
```

## struct `IrohLink`

`src/link.rs`

```rust
pub struct IrohLink {
    /* private fields */
}
```

This node's link to the other members of its Space, over iroh.

It keeps connected with each member it reaches or that reaches it. A connection is held only
once each end has proven to the other which member it is, and carries requests both ways; when
both ends dialed at once the two hold one from each. A member is dialed at the addresses its
record declares and through the relays the members' records declare; public relays and address
lookup are off.

### `IrohLink::join`

`src/joining.rs`

```rust
pub async fn join(files: &KeyFiles, space: SpaceVersion, ticket: &Ticket, own: &Member) -> Result<Self, JoinFailure>
```

Have the node whose record is `own` join the Space of the member that issued `ticket`,
and bind its link to the members that member answers with.

The keys in `files` must be the ones `own` names. The node dials the member at the
addresses the ticket carries and through the relays it names; it presents the ticket's
secret once the member proved itself on the connection, and is refused or answered with
the Space's members. The link is bound over the endpoint the exchange ran on; it meets no
member beyond those given, since the node's store gives its members once it serves. The
link presents the ticket's pass to every relay, as the exchange did: a relay lets the
node through by it until the relay knows the node as a member or the pass expires. Fails
when the keys do not open or do not match `own`, when the endpoint does not bind, when no
exchange with the member is completed, when the member speaks another Space version or
does not prove itself, and when the member did not have the node join; a failed join
closes the endpoint.

### `IrohLink::bind`

```rust
pub async fn bind(keys: Keys, space: SpaceVersion, nodes: watch::Receiver<Arc<KnownNodes>>) -> Result<Self, BindError>
```

Bind the link of the member that holds `keys` and speaks Space version `space`, and
start dialing the members it knows a way to among `nodes`.

The endpoint listens on every interface, at the port the member's record declares in
each address family, and at a port the system assigns in a family where it declares
none. Fails when the member is not among those of `nodes` now, and when the endpoint does
not bind.

The link goes on following `nodes`: a member that joins later is linked as `nodes` comes
to hold it, a change of where a member is reached is taken up as it comes, and a member
that is removed is parted with. A member whose record the link cannot read is not linked;
`IrohLink::states` says why in place of how the link stands with it.

### `IrohLink::close`

```rust
pub async fn close(&self) -> Result<(), CloseError>
```

Stop dialing and accepting, close every connection and the endpoint, then stop serving
this node's relay, and wait until every task of the link has ended.

The relay goes last: a member that reached this node through it is told over it that the
connection closes.

The link keeps the ports it listened at until it is dropped, and the system has them back
a moment after that: a caller that binds them again in the same process must wait for it.
Fails when a task had panicked; the endpoint is closed all the same.

Implements:

```rust
impl Link for IrohLink
```

## enum `JoinFailure`

`src/joining.rs`

```rust
pub enum JoinFailure {
    Keys(enco_host::key_file::KeyError),
    Bind(crate::binding::BindError),
    NoConnection {
        reason: String,
    },
    SpaceVersion {
        ours: enco_space::SpaceVersion,
        theirs: enco_space::SpaceVersion,
    },
    Unproven,
    Refused(enco_host::membership::Refusal),
}
```

Why a join failed: at the joining node, before or in the exchange; at the member, in the
exchange.

- `Keys` — The node's key files could not be opened, or do not hold the keys its record names.
- `Bind` — The endpoint could not be bound, for example because a declared port is in use.
- `NoConnection` — No connection came to be or the exchange on it did not complete.
  - `reason` — What went wrong.
- `SpaceVersion` — The two ends do not speak one Space version.
  - `ours` — The version this node speaks.
  - `theirs` — The version the other end speaks.
- `Unproven` — The other end did not prove the keys it claims.
- `Refused` — The member did not have the node join.

Implements:

```rust
impl Debug for JoinFailure
impl Display for JoinFailure
impl Error for JoinFailure
impl From<BindError> for JoinFailure
impl From<KeyError> for JoinFailure
impl From<Refusal> for JoinFailure
```

## struct `KeyFiles`

`src/keys.rs`

```rust
pub struct KeyFiles {
    pub identity: std::path::PathBuf,
    pub endpoint: std::path::PathBuf,
    pub relay: std::path::PathBuf,
}
```

Where a node keeps the private halves of its keys for the link.

- `identity` — The key file of the pair the node proves itself with to other members.
- `endpoint` — The key file of the pair the node's end of a connection is addressed by.
- `relay` — The key file of the relay the node runs, whose certificate its record declares; created
  the first time the node declares a relay.

Implements:

```rust
impl Clone for KeyFiles
impl Debug for KeyFiles
```

## struct `Keys`

`src/keys.rs`

```rust
pub struct Keys {
    /* private fields */
}
```

A member's keys for the link, read from its node's key files.

### `Keys::ensure`

```rust
pub fn ensure(files: &KeyFiles) -> Result<PublicKeys, KeyError>
```

The public halves of the keys kept in `files`, creating each key whose file is not there.

The files are created as `key_file::ensure` creates one: a file already there is used
as it is and never replaced, so this can run again after a crash. The relay's key is not
among them: it is created when the node first declares a relay.

### `Keys::open`

```rust
pub fn open(files: &KeyFiles, member: &Member) -> Result<Self, KeyError>
```

The keys kept in `files`, which must be the ones the record `member` names.

The relay's key is read when the relay starts, not here: a relay this node cannot serve
keeps only that relay from serving, and the node starts all the same.

Implements:

```rust
impl Debug for Keys
```

## struct `PublicKeys`

`src/keys.rs`

```rust
pub struct PublicKeys {
    pub identity_key: enco_core::IdentityKey,
    pub endpoint: enco_core::EndpointId,
}
```

The public halves of a node's keys for the link, as its member record carries them.

- `identity_key` — What the node proves itself with to other members.
- `endpoint` — What other members address the node's end of a connection by.

Implements:

```rust
impl Clone for PublicKeys
impl Debug for PublicKeys
impl Eq for PublicKeys
impl PartialEq for PublicKeys
```

## fn `install_crypto_provider`

`src/key_exchange.rs`

```rust
pub fn install_crypto_provider()
```

Install aws-lc-rs as the process's default TLS implementation, unless one is installed.

The relay's server brings ring into the build beside aws-lc-rs, and with two to choose from
rustls picks no default by itself: whatever builds a TLS configuration without naming one,
such as a channel's `wss://` connection, would fail. So the application calls this once, as
it starts, before anything builds one.
