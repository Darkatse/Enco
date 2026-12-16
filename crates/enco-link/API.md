<!-- Generated from rustdoc by `cargo xtask docs`. Do not edit. -->
# crate `enco_link`

`src/lib.rs`

The link between this node and the other members of its Space: one authenticated connection
with each of them, over iroh.

A connection is held only once its key exchange was the hybrid post-quantum group, both ends
speak one Space version, and each has proven to the other which member it is. The link reads
its keys, the member records and the Space version it is given, and nothing else; what a
connection carries belongs to the host.

- enum `BindError` — Why a link did not bind.
- struct `CloseError` — A task of the link had panicked when the link was closed.
- enum `InvalidRecord` — A member record names a key that is not the text of one.
- struct `IrohLink` — This node's link to the other members of its Space, over iroh.
- struct `KeyFiles` — Where a node keeps the private halves of its keys for the link.
- struct `Keys` — A member's keys for the link, read from its node's key files.
- struct `PublicKeys` — The public halves of a node's keys for the link, as its member record carries them.

## enum `BindError`

`src/link.rs`

```rust
pub enum BindError {
    NotAMember(enco_core::NodeId),
    Record {
        name: enco_core::NodeName,
        reason: crate::record::InvalidRecord,
    },
    Endpoint(String),
}
```

Why a link did not bind.

- `NotAMember` — The member the keys belong to is not among the members the link was given.
- `Record` — A member's record names a key the link cannot read.
  - `name` — The member's name.
  - `reason` — What in its record is unreadable.
- `Endpoint` — The endpoint could not be bound, for example because a declared port is in use.

Implements:

```rust
impl Debug for BindError
impl Display for BindError
impl Error for BindError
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

## enum `InvalidRecord`

`src/record.rs`

```rust
pub enum InvalidRecord {
    IdentityKey(String),
    Endpoint(String),
}
```

A member record names a key that is not the text of one.

- `IdentityKey` — The identity key is not the text of an ML-DSA-87 public key.
- `Endpoint` — The endpoint is not the text of an endpoint's public key.

Implements:

```rust
impl Debug for InvalidRecord
impl Display for InvalidRecord
impl Error for InvalidRecord
```

## struct `IrohLink`

`src/link.rs`

```rust
pub struct IrohLink {
    /* private fields */
}
```

This node's link to the other members of its Space, over iroh.

It keeps one connection with each member it reaches or that reaches it, held only once each
end has proven to the other which member it is. Relays and address lookup are off: a member
is dialed at the addresses its record declares.

### `IrohLink::bind`

```rust
pub async fn bind(keys: Keys, space: SpaceVersion, members: impl IntoIterator<Item = Member>) -> Result<Self, BindError>
```

Bind the link of the member that holds `keys` and speaks Space version `space`, among
`members`, and start dialing the members it reaches.

The endpoint listens on every interface, at the port the member's record declares in
each address family, and at a port the system assigns in a family where it declares
none. Fails when the member is not among `members`, when a record cannot be read, and
when the endpoint does not bind.

### `IrohLink::standings`

```rust
pub fn standings(&self) -> BTreeMap<NodeId, LinkStanding>
```

How this node's link stands with each other member right now.

### `IrohLink::close`

```rust
pub async fn close(&self) -> Result<(), CloseError>
```

Stop dialing and accepting, wait until every task of the link has ended, then close
every connection and the endpoint.

The ports it listened at are free again once this link is then dropped. Fails when a
task had panicked; the endpoint is closed all the same.

## struct `KeyFiles`

`src/keys.rs`

```rust
pub struct KeyFiles {
    pub identity: std::path::PathBuf,
    pub endpoint: std::path::PathBuf,
}
```

Where a node keeps the private halves of its keys for the link.

- `identity` — The key file of the pair the node proves itself with to other members.
- `endpoint` — The key file of the pair the node's end of a connection is addressed by.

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
as it is and never replaced, so this can run again after a crash.

### `Keys::open`

```rust
pub fn open(files: &KeyFiles, member: &Member) -> Result<Self, KeyError>
```

The keys kept in `files`, which must be the ones the record `member` names.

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
