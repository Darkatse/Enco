//! What the members of a Space ask one another over the link, and the one reader that answers
//! what arrives at this node.
//!
//! A request starts with a byte that says its kind: the control plane's own requests, a put of
//! content, or a get of content by address. Content travels as raw bytes after a short header,
//! never inside JSON, and whoever takes it checks it against its address. The format is part of
//! what a Space version covers.
use super::{
    StoreError,
    consensus::{Answerer, DECISION_DEADLINE, RESEND_PAUSE},
    content::{CONTENT_MAX_BYTES, Content, ContentKind, Contents},
};
use crate::link::{Link, MESSAGE_MAX_BYTES, Unreached};
use enco_core::{CommandId, ContentHash, Member, NodeId};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::sync::Arc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// The first byte of a request of the control plane, which JSON follows.
const CONTROL: u8 = 0;
/// The first byte of a put: the content's kind, the command's identity, then the content.
const PUT: u8 = 1;
/// The first byte of a get: the content's kind, then its address.
const GET: u8 = 2;

/// The byte that says a put or a get is of an artifact.
const ARTIFACT: u8 = 0;
/// The byte that says a put or a get is of a blob.
const BLOB: u8 = 1;

/// The answer to a put: the content is stored under its address.
const STORED: u8 = 0;
/// The first byte of an answer to a get that the content follows.
const HELD: u8 = 0;
/// The answer to a get: this node holds no such content.
const NOT_HELD: u8 = 1;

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
    /// A request of the control plane, whose own reader decodes the rest.
    Control(&'a [u8]),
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
}

/// The request `request` holds; fails when it is not one.
pub(super) fn decode(request: &[u8]) -> Result<Request<'_>, String> {
    let (&kind, body) = request.split_first().ok_or("the request is empty")?;
    match kind {
        CONTROL => Ok(Request::Control(body)),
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
        other => Err(format!("no request is of kind {other}")),
    }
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

/// The request of the control plane `message` as the bytes the link carries.
pub(super) fn control(message: &impl serde::Serialize) -> Result<Vec<u8>, StoreError> {
    let mut request = vec![CONTROL];
    serde_json::to_writer(&mut request, message).map_err(super::backend)?;
    Ok(request)
}

/// Bring `member` the `bytes` of content of `kind` for `command`, over `link`.
///
/// An answer this node does not read counts as none.
pub(super) async fn put(
    link: &dyn Link,
    member: NodeId,
    command: CommandId,
    kind: ContentKind,
    bytes: &[u8],
) -> Result<(), Unreached> {
    let mut request = Vec::with_capacity(PUT_HEADER_BYTES + bytes.len());
    request.extend([PUT, kind_byte(kind)]);
    request.extend(command.to_string().as_bytes());
    request.extend(bytes);
    let answer = link.request(member, request).await?;
    if answer != [STORED] {
        return Err(unread("put"));
    }
    Ok(())
}

/// The bytes of `content` as `member` holds them, over `link`; none when it holds none.
///
/// The bytes are the member's word: whoever asked checks them against the address. An answer
/// this node does not read counts as none.
async fn get(
    link: &dyn Link,
    member: NodeId,
    content: Content,
) -> Result<Option<Vec<u8>>, Unreached> {
    let mut request = vec![GET, kind_byte(content.kind)];
    request.extend(content.hash.to_string().as_bytes());
    let mut answer = link.request(member, request).await?;
    match answer.first() {
        Some(&HELD) => {
            answer.remove(0);
            Ok(Some(answer))
        }
        Some(&NOT_HELD) if answer.len() == 1 => Ok(None),
        _ => Err(unread("get")),
    }
}

/// The failure of a request whose answer this node does not read.
fn unread(request: &str) -> Unreached {
    Unreached::Unanswered {
        reason: format!("the answer to a {request} is not one this node reads"),
    }
}

/// Answer what the other members ask this node, until `stop` or until the link takes no more.
///
/// The control plane's requests are answered as `voter` answers them, the others from
/// `contents`, one at a time in the order they arrived. A request that does not decode, or that
/// this node fails to answer, is let go unanswered: its sender finds no answer.
pub(super) async fn answer(
    link: Arc<dyn Link>,
    voter: Answerer,
    contents: Arc<Contents>,
    stop: CancellationToken,
) {
    let answering = async {
        while let Some(incoming) = link.incoming().await {
            if let Some(answer) = respond(&voter, &contents, incoming.request()).await {
                incoming.answer(answer);
            }
        }
    };
    stop.run_until_cancelled(answering).await;
}

/// The answer to `request`; none when it goes unanswered.
async fn respond(voter: &Answerer, contents: &Contents, request: &[u8]) -> Option<Vec<u8>> {
    let request = match decode(request) {
        Ok(request) => request,
        Err(error) => {
            tracing::error!(%error, "a request from another member is not one this node reads");
            return None;
        }
    };
    match request {
        Request::Control(request) => voter.answer(request).await,
        Request::Put {
            command,
            kind,
            bytes,
        } => match contents.receive(command, kind, bytes).await {
            Ok(_) => Some(vec![STORED]),
            Err(error) => {
                tracing::error!(%error, %command, "content another member brought was not stored");
                None
            }
        },
        Request::Get(content) => match contents.read(content).await {
            Ok(Some(mut bytes)) => {
                bytes.insert(0, HELD);
                Some(bytes)
            }
            Ok(None) => Some(vec![NOT_HELD]),
            Err(error) => {
                tracing::error!(%error, hash = %content.hash, "content another member asked for was not read");
                None
            }
        },
    }
}

/// Have `contents` hold each of `artifacts`, asking `others` over `link` for one it lacks.
///
/// The other members are all asked at once, so one that does not answer keeps none of the
/// others from giving the bytes. Bytes are written only once they match their address; a member
/// that gives other bytes is passed over. While some member is not reached, they are all asked
/// again after each pause, until the deadline from the start, which also ends a request a
/// member has not answered by then. Fails with [`StoreError::ArtifactUnobtained`] for the first
/// artifact no member gave.
pub(super) async fn fetch_artifacts(
    link: &dyn Link,
    others: &[Member],
    contents: &Contents,
    artifacts: &[ContentHash],
) -> Result<(), StoreError> {
    let deadline = Instant::now() + DECISION_DEADLINE;
    for &artifact in artifacts {
        if contents.read(Content::artifact(artifact)).await?.is_none() {
            fetch(link, others, contents, artifact, deadline).await?;
        }
    }
    Ok(())
}

/// Have `contents` hold `artifact`, asking `others` over `link` until `deadline`.
async fn fetch(
    link: &dyn Link,
    others: &[Member],
    contents: &Contents,
    artifact: ContentHash,
    deadline: Instant,
) -> Result<(), StoreError> {
    let content = Content::artifact(artifact);
    loop {
        // The members that have not answered what they hold: all of them until they do.
        let mut unreached: Vec<&Member> = others.iter().collect();
        let found = {
            let mut asked: FuturesUnordered<_> = others
                .iter()
                .map(|member| async move { (member, get(link, member.node, content).await) })
                .collect();
            let answers = async {
                while let Some((member, answer)) = asked.next().await {
                    match answer {
                        Ok(Some(bytes)) if ContentHash::of(&bytes) == artifact => {
                            return Some(bytes);
                        }
                        Ok(Some(_)) => tracing::warn!(
                            member = %member.name,
                            %artifact,
                            "a member gave other bytes than the artifact's address names"
                        ),
                        Ok(None) => {}
                        Err(_) => continue,
                    }
                    unreached.retain(|other| other.node != member.node);
                }
                None
            };
            tokio::time::timeout_at(deadline, answers)
                .await
                .ok()
                .flatten()
        };
        if let Some(bytes) = found {
            contents.put(content.kind, &bytes).await?;
            return Ok(());
        }
        if unreached.is_empty() || Instant::now() >= deadline {
            return Err(StoreError::ArtifactUnobtained {
                artifact,
                unreached: unreached
                    .into_iter()
                    .map(|member| member.name.clone())
                    .collect(),
            });
        }
        tokio::time::sleep_until((Instant::now() + RESEND_PAUSE).min(deadline)).await;
    }
}
