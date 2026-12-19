//! What the members of a Space ask one another over the link, and the one reader that answers
//! what arrives at this node.
//!
//! A request starts with a byte that says its kind: the control plane's own requests, a put of
//! content, a get of content by address, or a request for the node's report. Content travels as
//! raw bytes after a short header, never inside JSON, and whoever takes it checks it against
//! its address. A node's report is what it says of itself, which the store does not hold: a
//! request for it goes to the host while the host takes them, and the store does not read the
//! answer. The format is part of what a Space version covers.
use super::{
    SqliteStore, StoreError,
    consensus::{Answerer, DECISION_DEADLINE, RESEND_PAUSE},
    content::{CONTENT_MAX_BYTES, Content, ContentKind, Contents},
};
use crate::link::{Incoming, Link, MESSAGE_MAX_BYTES, Unreached};
use enco_core::{CommandId, ContentHash, Member, NodeId, NodeName};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::sync::{Arc, Mutex, PoisonError};
use tokio::{sync::mpsc, time::Instant};
use tokio_util::sync::CancellationToken;

/// The first byte of a request of the control plane, which JSON follows.
const CONTROL: u8 = 0;
/// The first byte of a put: the content's kind, the command's identity, then the content.
const PUT: u8 = 1;
/// The first byte of a get: the content's kind, then its address.
const GET: u8 = 2;
/// The one byte of a request for the node's report.
const REPORT: u8 = 3;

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
    /// A request for what this node says of itself, which the host answers.
    Report,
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
        REPORT if body.is_empty() => Ok(Request::Report),
        REPORT => Err(format!(
            "the request for a report carries {} more bytes",
            body.len()
        )),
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

/// The request that asks a member for its report, as the bytes the link carries.
///
/// The member's host answers it; the answer is the host's own to write and to read.
pub(crate) fn report_request() -> Vec<u8> {
    vec![REPORT]
}

impl SqliteStore {
    /// Take the members' requests for this node's report from now on, in the order they
    /// arrive, for the host to answer.
    ///
    /// Whoever took them before gets no more. A request that arrives while no one takes them,
    /// or that is never answered, is let go of: its sender finds no answer.
    pub(crate) fn report_requests(&self) -> mpsc::UnboundedReceiver<Incoming> {
        self.consensus.report_requests()
    }
}

/// Where the members' requests for this node's report go: to the host, while it takes them.
///
/// A request that arrives while no one takes them is let go of at once, so the link does not
/// hold it open for an answer that no one is giving.
#[derive(Clone, Default)]
pub(super) struct ReportRequests(Arc<Mutex<Option<mpsc::UnboundedSender<Incoming>>>>);

impl ReportRequests {
    /// Take the requests that arrive from now on; whoever took them before gets no more.
    pub(super) fn take(&self) -> mpsc::UnboundedReceiver<Incoming> {
        let (taker, requests) = mpsc::unbounded_channel();
        *self.taker() = Some(taker);
        requests
    }

    /// Hand `request` to whoever takes the requests, and let go of it when no one does.
    fn hand(&self, request: Incoming) {
        if let Some(taker) = self.taker().as_ref() {
            // The request comes back when the taker is gone, and is let go of here.
            let _ = taker.send(request);
        }
    }

    fn taker(&self) -> std::sync::MutexGuard<'_, Option<mpsc::UnboundedSender<Incoming>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What becomes of a request that arrived at this node.
enum Routed {
    /// The store answers it with these bytes.
    Answered(Vec<u8>),
    /// It asks for the node's report, which the host gives.
    ToHost,
    /// It is let go unanswered: its sender finds no answer.
    LetGo,
}

/// Answer what the other members ask this node, until `stop` or until the link takes no more.
///
/// The control plane's requests are answered as `voter` answers them and those for content
/// from `contents`, one at a time in the order they arrived. A request for the node's report
/// is handed to `reports` and answered from there, so nothing the host does keeps the next
/// request waiting. A request that does not decode, or that this node fails to answer, is let
/// go unanswered: its sender finds no answer.
pub(super) async fn answer(
    link: Arc<dyn Link>,
    voter: Answerer,
    contents: Arc<Contents>,
    reports: ReportRequests,
    stop: CancellationToken,
) {
    let answering = async {
        while let Some(incoming) = link.incoming().await {
            match route(&voter, &contents, incoming.request()).await {
                Routed::Answered(answer) => incoming.answer(answer),
                Routed::ToHost => reports.hand(incoming),
                Routed::LetGo => {}
            }
        }
    };
    stop.run_until_cancelled(answering).await;
}

/// What becomes of `request`: the store's answer to it, or that the host or no one answers it.
async fn route(voter: &Answerer, contents: &Contents, request: &[u8]) -> Routed {
    let request = match decode(request) {
        Ok(request) => request,
        Err(error) => {
            tracing::error!(%error, "a request from another member is not one this node reads");
            return Routed::LetGo;
        }
    };
    let answer = match request {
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
        Request::Report => return Routed::ToHost,
    };
    answer.map_or(Routed::LetGo, Routed::Answered)
}

/// Have `store` hold each of `artifacts`, asking the other members for one it lacks, as
/// [`enco_kernel::Store::fetch_artifacts`] says.
///
/// While some member is not reached, the members are all asked again after each pause, until
/// the deadline from the start: a node asks for what it is to run as soon as it starts, before
/// its links are held.
pub(super) async fn fetch_artifacts(
    store: &SqliteStore,
    artifacts: &[ContentHash],
) -> Result<(), StoreError> {
    let deadline = Instant::now() + DECISION_DEADLINE;
    for content in artifacts.iter().copied().map(Content::artifact) {
        if store.contents.read(content).await?.is_some() {
            continue;
        }
        let bytes = loop {
            match store.ask(content, deadline).await {
                Asked::Given(bytes) => break bytes,
                Asked::NotGiven { unreached } => {
                    if unreached.is_empty() || Instant::now() >= deadline {
                        return Err(content.unobtained(unreached));
                    }
                }
            }
            tokio::time::sleep_until((Instant::now() + RESEND_PAUSE).min(deadline)).await;
        };
        store.contents.put(content.kind, &bytes).await?;
    }
    Ok(())
}

impl SqliteStore {
    /// The bytes of the blob `blob`, asked of the other members when this node lacks it; what
    /// they give is kept, so the node reads it by itself from then on.
    ///
    /// The other members are asked once, as [`Self::ask`] asks them, and a request ends at the
    /// deadline counted from its start. A member that is not reached is not waited for: the
    /// failure names it, and whoever asked may ask again. Fails with
    /// [`StoreError::BlobUnobtained`] when no member gave the blob.
    pub(crate) async fn fetch_blob(&self, blob: ContentHash) -> Result<Vec<u8>, StoreError> {
        let blob = Content::blob(blob);
        if let Some(bytes) = self.contents.read(blob).await? {
            return Ok(bytes);
        }
        let deadline = Instant::now() + DECISION_DEADLINE;
        match self.ask(blob, deadline).await {
            Asked::Given(bytes) => {
                self.contents.put(blob.kind, &bytes).await?;
                Ok(bytes)
            }
            Asked::NotGiven { unreached } => Err(blob.unobtained(unreached)),
        }
    }

    /// Ask each other member for `content` once, until one gives it or `deadline`.
    ///
    /// The members are those published when it asks. They are all asked at once, so one that
    /// does not answer keeps none of the others from giving the bytes. Bytes count only once
    /// they match the content's address; a member that gives other bytes is passed over.
    async fn ask(&self, content: Content, deadline: Instant) -> Asked {
        let members = self.published.members().borrow().clone();
        let others = members
            .iter()
            .filter(|member| member.node != self.member.node);
        // The members that have not answered what they hold: all of them until they do.
        let mut unreached: Vec<&Member> = others.clone().collect();
        let link = self.link.as_ref();
        let mut asked: FuturesUnordered<_> = others
            .map(|member| async move { (member, get(link, member.node, content).await) })
            .collect();
        let answers = async {
            while let Some((member, answer)) = asked.next().await {
                match answer {
                    Ok(Some(bytes)) if ContentHash::of(&bytes) == content.hash => {
                        return Some(bytes);
                    }
                    Ok(Some(_)) => tracing::warn!(
                        member = %member.name,
                        hash = %content.hash,
                        "a member gave other bytes than the content's address names"
                    ),
                    Ok(None) => {}
                    Err(_) => continue,
                }
                unreached.retain(|other| other.node != member.node);
            }
            None
        };
        match tokio::time::timeout_at(deadline, answers).await {
            Ok(Some(bytes)) => Asked::Given(bytes),
            Ok(None) | Err(_) => Asked::NotGiven {
                unreached: unreached
                    .into_iter()
                    .map(|member| member.name.clone())
                    .collect(),
            },
        }
    }
}

/// What asking every other member for content once came to.
enum Asked {
    /// A member gave these bytes, which are the content: they match its address.
    Given(Vec<u8>),
    /// No member gave it.
    NotGiven {
        /// The members that could not be asked or had not answered by the deadline, by name;
        /// the others answered that they hold none, or gave other bytes.
        unreached: Vec<NodeName>,
    },
}
