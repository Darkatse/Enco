//! How a request between members is laid out: one byte for its kind, then its body.
//!
//! The kinds are a log append, a question to the replica, a put and a get of content, a request for
//! the node's report or for the newest records it has seen of the Space's nodes, and a question
//! about Sessions. Puts and gets are laid out here, content as raw bytes after a short header,
//! never inside JSON; every other body is laid out by whoever answers it. The layout is part of
//! what a Space version covers.
use crate::{
    link::MESSAGE_MAX_BYTES,
    store::content::{CONTENT_MAX_BYTES, Content},
};
use enco_core::CommandId;
use enco_kernel::ContentKind;

/// The first byte of a log append, which the replica's own body follows.
pub(super) const APPEND: u8 = 0;
/// The first byte of a question to the replica, which the replica's own body follows.
pub(super) const REPLICA: u8 = 1;
/// The first byte of a put: the content's kind, the command's identity, then the content.
pub(super) const PUT: u8 = 2;
/// The first byte of a get: the content's kind, its address, then where to start in it.
pub(super) const GET: u8 = 3;
/// The one byte of a request for the node's report.
pub(super) const REPORT: u8 = 4;
/// The first byte of a question about Sessions, which the body of whoever takes those follows.
pub(super) const SESSIONS: u8 = 5;
/// The one byte of a request for the records of the Space's nodes.
pub(super) const NODES: u8 = 6;

/// The most bytes the body of a request takes: a message holds its kind byte and its body.
pub(in crate::store) const BODY_MAX_BYTES: usize = MESSAGE_MAX_BYTES - 1;

/// The byte that says a put or a get is of an artifact.
const ARTIFACT: u8 = 0;
/// The byte that says a put or a get is of a blob.
const BLOB: u8 = 1;

/// The answer to a put: the content is stored under its address.
pub(super) const STORED: u8 = 0;
/// The first byte of an answer to a get: how long the content is, then what it holds from where
/// the get starts, as much as a message takes.
const HELD: u8 = 0;
/// The answer to a get: this node holds no such content.
const NOT_HELD: u8 = 1;
/// The first byte of an answer to a get: this node could not read the content, for the reason that
/// follows as text.
const UNREADABLE: u8 = 2;

/// How many bytes a command's identity takes in a put, as the text of a ULID.
const COMMAND_BYTES: usize = 26;
/// How many bytes an address takes in a get, as lowercase hexadecimal.
const ADDRESS_BYTES: usize = 64;
/// How many bytes a place in content or its length takes, as a big-endian number.
const LENGTH_BYTES: usize = 8;
/// How many bytes a put carries before its content.
const PUT_HEADER_BYTES: usize = 2 + COMMAND_BYTES;
/// The most bytes of content one answer to a get carries.
const SEGMENT_MAX_BYTES: usize = MESSAGE_MAX_BYTES - 1 - LENGTH_BYTES;

// Registered content crosses in one message, a put of it as well as an answer to a get.
const _: () = assert!(CONTENT_MAX_BYTES + PUT_HEADER_BYTES <= MESSAGE_MAX_BYTES);
const _: () = assert!(CONTENT_MAX_BYTES <= SEGMENT_MAX_BYTES);

/// A request a member sent, decoded; borrowed from its bytes.
#[derive(Debug)]
pub(super) enum Request<'a> {
    /// Log entries, whose body this node's replica reads.
    Append(&'a [u8]),
    /// A question to this node's replica, whose body it reads.
    Replica(&'a [u8]),
    /// Content brought for a command, to be stored under its address.
    Put {
        /// The command that names the content.
        command: CommandId,
        /// Which kind of content it is.
        kind: ContentKind,
        /// The content itself.
        bytes: &'a [u8],
    },
    /// A request for the bytes of content.
    Get {
        /// Which bytes the member asks for, by kind and address.
        content: Content,
        /// Where in it the answer is to start.
        from: u64,
    },
    /// A request for what this node says of itself.
    Report,
    /// A question about Sessions, whose body whoever takes those reads.
    Sessions(&'a [u8]),
    /// A request for the newest records this node has seen of the Space's nodes.
    Nodes,
}

/// What a member answers to a get, with `T` for what it gives of the content.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::store) enum GetAnswer<T> {
    /// It holds the content.
    Held(T),
    /// It holds no such content.
    NotHeld,
    /// It could not read the content, for this reason.
    Unreadable(String),
}

/// The part of content that an answer to a get carries; borrowed from its bytes.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Segment<'a> {
    /// How long the content is.
    pub(super) length: u64,
    /// The bytes from where the get starts.
    pub(super) bytes: &'a [u8],
}

/// The log append `body` as the bytes the link carries.
pub(super) fn encode_append(body: &[u8]) -> Vec<u8> {
    request(APPEND, body)
}

/// The question `body` to a replica as the bytes the link carries.
pub(super) fn encode_replica(body: &[u8]) -> Vec<u8> {
    request(REPLICA, body)
}

/// A put of the `bytes` of content of `kind` for `command`, as the bytes the link carries.
pub(super) fn encode_put(command: CommandId, kind: ContentKind, bytes: &[u8]) -> Vec<u8> {
    let mut request = Vec::with_capacity(PUT_HEADER_BYTES + bytes.len());
    request.extend([PUT, kind_byte(kind)]);
    request.extend(command.to_string().as_bytes());
    request.extend(bytes);
    request
}

/// A get of `content` starting at `from`, as the bytes the link carries.
pub(super) fn encode_get(content: Content, from: u64) -> Vec<u8> {
    let mut request = Vec::with_capacity(2 + ADDRESS_BYTES + LENGTH_BYTES);
    request.extend([GET, kind_byte(content.kind)]);
    request.extend(content.hash.to_string().as_bytes());
    request.extend(from.to_be_bytes());
    request
}

/// The answer `answer` to a get that starts at `from`, as the bytes the link carries: of content
/// the node holds, as much from there as a message takes.
pub(in crate::store) fn encode_get_answer(answer: &GetAnswer<&[u8]>, from: u64) -> Vec<u8> {
    let content = match answer {
        GetAnswer::Held(content) => *content,
        GetAnswer::NotHeld => return vec![NOT_HELD],
        GetAnswer::Unreadable(reason) => return request(UNREADABLE, reason.as_bytes()),
    };
    let rest = usize::try_from(from)
        .ok()
        .and_then(|from| content.get(from..));
    let rest = rest.unwrap_or_default();
    let segment = &rest[..rest.len().min(SEGMENT_MAX_BYTES)];
    let mut bytes = Vec::with_capacity(1 + LENGTH_BYTES + segment.len());
    bytes.push(HELD);
    bytes.extend((content.len() as u64).to_be_bytes());
    bytes.extend(segment);
    bytes
}

/// What the answer `answer` to a get says, a segment of the content when the member holds it; fails
/// when it is not one.
pub(super) fn decode_get_answer(answer: &[u8]) -> Result<GetAnswer<Segment<'_>>, String> {
    match answer.split_first() {
        Some((&HELD, rest)) => {
            let (length, bytes) = rest
                .split_first_chunk::<LENGTH_BYTES>()
                .ok_or("the answer does not say how long the content is")?;
            Ok(GetAnswer::Held(Segment {
                length: u64::from_be_bytes(*length),
                bytes,
            }))
        }
        Some((&NOT_HELD, [])) => Ok(GetAnswer::NotHeld),
        Some((&UNREADABLE, reason)) => Ok(GetAnswer::Unreadable(text(reason)?)),
        _ => Err("the answer is not one to a get".into()),
    }
}

/// A request for a member's report, as the bytes the link carries.
pub(super) fn encode_report() -> Vec<u8> {
    vec![REPORT]
}

/// A request for the newest records a member has seen of the Space's nodes, as the bytes the link
/// carries.
pub(super) fn encode_nodes() -> Vec<u8> {
    vec![NODES]
}

/// The question about Sessions `body` as the bytes the link carries.
pub(super) fn encode_sessions(body: &[u8]) -> Vec<u8> {
    request(SESSIONS, body)
}

/// The request `request` holds; fails when it is not one.
pub(super) fn decode(request: &[u8]) -> Result<Request<'_>, String> {
    let (&kind, body) = request.split_first().ok_or("the request is empty")?;
    match kind {
        APPEND => Ok(Request::Append(body)),
        REPLICA => Ok(Request::Replica(body)),
        PUT => {
            let (&kind, body) = body.split_first().ok_or("the put has no kind")?;
            let (command, bytes) = body
                .split_at_checked(COMMAND_BYTES)
                .ok_or("the put has no command")?;
            Ok(Request::Put {
                command: text(command)?,
                kind: content_kind(kind)?,
                bytes,
            })
        }
        GET => {
            let (&kind, body) = body.split_first().ok_or("the get has no kind")?;
            let (address, from) = body
                .split_first_chunk::<ADDRESS_BYTES>()
                .ok_or("the get has no address")?;
            let from = from
                .try_into()
                .map_err(|_| format!("where the get starts takes {} bytes", from.len()))?;
            Ok(Request::Get {
                content: Content {
                    kind: content_kind(kind)?,
                    hash: text(address)?,
                },
                from: u64::from_be_bytes(from),
            })
        }
        REPORT if body.is_empty() => Ok(Request::Report),
        NODES if body.is_empty() => Ok(Request::Nodes),
        REPORT | NODES => Err(format!(
            "a request of kind {kind} carries nothing more, and this one {} bytes",
            body.len()
        )),
        SESSIONS => Ok(Request::Sessions(body)),
        other => Err(format!("no request is of kind {other}")),
    }
}

/// The request of `kind` that carries `body`.
fn request(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut request = Vec::with_capacity(1 + body.len());
    request.push(kind);
    request.extend_from_slice(body);
    request
}

/// The value the ASCII text `bytes` gives.
fn text<T: std::str::FromStr<Err: std::fmt::Display>>(bytes: &[u8]) -> Result<T, String> {
    let text = std::str::from_utf8(bytes).map_err(|error| error.to_string())?;
    text.parse().map_err(|error: T::Err| error.to_string())
}

fn content_kind(byte: u8) -> Result<ContentKind, String> {
    match byte {
        ARTIFACT => Ok(ContentKind::Artifact),
        BLOB => Ok(ContentKind::Blob),
        other => Err(format!("no content is of kind {other}")),
    }
}

fn kind_byte(kind: ContentKind) -> u8 {
    match kind {
        ContentKind::Artifact => ARTIFACT,
        ContentKind::Blob => BLOB,
    }
}
