//! How a request between members is laid out: one byte for its kind, then its body.
//!
//! The kinds are a log append, a handed command, a put and a get of content, and a request for
//! the node's report. Puts and gets are laid out here, content as raw bytes after a short
//! header, never inside JSON; every other body is laid out by whoever answers it. The layout is
//! part of what a Space version covers.
use crate::{
    link::MESSAGE_MAX_BYTES,
    store::content::{CONTENT_MAX_BYTES, Content},
};
use enco_core::CommandId;
use enco_kernel::ContentKind;

/// The first byte of a log append from the leader, which the replica's own body follows.
pub(super) const APPEND: u8 = 0;
/// The first byte of a command handed to the leader, which the replica's own body follows.
pub(super) const SUBMIT: u8 = 1;
/// The first byte of a put: the content's kind, the command's identity, then the content.
pub(super) const PUT: u8 = 2;
/// The first byte of a get: the content's kind, then its address.
pub(super) const GET: u8 = 3;
/// The one byte of a request for the node's report.
pub(super) const REPORT: u8 = 4;

/// The most bytes the body of a request takes: a message holds its kind byte and its body.
pub(in crate::store) const BODY_MAX_BYTES: usize = MESSAGE_MAX_BYTES - 1;

/// The byte that says a put or a get is of an artifact.
const ARTIFACT: u8 = 0;
/// The byte that says a put or a get is of a blob.
const BLOB: u8 = 1;

/// The answer to a put: the content is stored under its address.
pub(super) const STORED: u8 = 0;
/// The first byte of an answer to a get that the content follows.
pub(super) const HELD: u8 = 0;
/// The answer to a get: this node holds no such content.
pub(super) const NOT_HELD: u8 = 1;

/// How many bytes a command's identity takes in a put, as the text of a ULID.
const COMMAND_BYTES: usize = 26;
/// How many bytes an address takes in a get, as lowercase hexadecimal.
const ADDRESS_BYTES: usize = 64;
/// How many bytes a put carries before its content.
const PUT_HEADER_BYTES: usize = 2 + COMMAND_BYTES;

// The most content there is crosses in one message: a put of it, and an answer to a get, which
// is one byte before the content.
const _: () = assert!(CONTENT_MAX_BYTES + PUT_HEADER_BYTES <= MESSAGE_MAX_BYTES);
const _: () = assert!(CONTENT_MAX_BYTES < MESSAGE_MAX_BYTES);

/// A request a member sent, decoded; borrowed from its bytes.
#[derive(Debug)]
pub(super) enum Request<'a> {
    /// Log entries from the leader, whose body this node's replica reads.
    Append(&'a [u8]),
    /// A command handed to this node to be decided, whose body this node's replica reads.
    Submit(&'a [u8]),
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
    Get(Content),
    /// A request for what this node says of itself, which the host answers.
    Report,
}

/// The log append `body` as the bytes the link carries.
pub(super) fn encode_append(body: &[u8]) -> Vec<u8> {
    request(APPEND, body)
}

/// The handed command `body` as the bytes the link carries.
pub(super) fn encode_submit(body: &[u8]) -> Vec<u8> {
    request(SUBMIT, body)
}

/// A put of the `bytes` of content of `kind` for `command`, as the bytes the link carries.
pub(super) fn encode_put(command: CommandId, kind: ContentKind, bytes: &[u8]) -> Vec<u8> {
    let mut request = Vec::with_capacity(PUT_HEADER_BYTES + bytes.len());
    request.extend([PUT, kind_byte(kind)]);
    request.extend(command.to_string().as_bytes());
    request.extend(bytes);
    request
}

/// A get of `content`, as the bytes the link carries.
pub(super) fn encode_get(content: Content) -> Vec<u8> {
    let mut request = Vec::with_capacity(2 + ADDRESS_BYTES);
    request.extend([GET, kind_byte(content.kind)]);
    request.extend(content.hash.to_string().as_bytes());
    request
}

/// A request for a member's report, as the bytes the link carries.
pub(super) fn encode_report() -> Vec<u8> {
    vec![REPORT]
}

/// The request `request` holds; fails when it is not one.
pub(super) fn decode(request: &[u8]) -> Result<Request<'_>, String> {
    let (&kind, body) = request.split_first().ok_or("the request is empty")?;
    match kind {
        APPEND => Ok(Request::Append(body)),
        SUBMIT => Ok(Request::Submit(body)),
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
            let (&kind, address) = body.split_first().ok_or("the get has no kind")?;
            if address.len() != ADDRESS_BYTES {
                return Err(format!("the get's address takes {} bytes", address.len()));
            }
            Ok(Request::Get(Content {
                kind: content_kind(kind)?,
                hash: text(address)?,
            }))
        }
        REPORT if body.is_empty() => Ok(Request::Report),
        REPORT => Err(format!(
            "the request for a report carries {} more bytes",
            body.len()
        )),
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
