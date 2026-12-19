//! The store's content-addressed files: blobs, which are kept, and artifacts, which are removed
//! once nothing retains them.
//!
//! Content is written under the address of its bytes and read back only while the bytes still
//! match it, whether this node or another member wrote or asks for it. Artifacts another member
//! brought for a command are kept until the command is rejected, or this node has followed
//! through the registration it became. What is kept is held in memory: a command its member
//! never hands again keeps its artifacts until the store closes, and a store that reopens
//! asks for them anew, as for any content it lacks.
use super::{Database, StorePaths, backend, control, manifest, registry};
use crate::sqlite::Ordered;
use enco_core::{CommandId, ContentHash, NodeName, Origin, Registration};
use enco_kernel::StoreError;
use enco_space::{Command, CommandBody, Decision};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    path::{Path, PathBuf},
};
use tokio::{io::AsyncWriteExt, sync::Mutex};

/// The most bytes one piece of registered content may have: a source file, a configuration
/// original or a built artifact.
///
/// It is the most a command to the control plane may take, so content crosses to another member
/// in one message as a command does. Whoever prepares a registration checks it.
pub const CONTENT_MAX_BYTES: usize = super::consensus::COMMAND_MAX_BYTES;

/// Address a blob without opening the store.
pub fn blob_path(blobs: &Path, hash: &ContentHash) -> PathBuf {
    let address = hash.to_string();
    blobs.join(&address[..2]).join(address)
}

/// Which of the store's two kinds of content an address is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ContentKind {
    /// Component bytes, removed once nothing retains them.
    Artifact,
    /// Bytes that are kept, such as a source file or a configuration original.
    Blob,
}

/// Content by address: its kind, and the address of its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct Content {
    pub(super) kind: ContentKind,
    pub(super) hash: ContentHash,
}

impl Content {
    pub(super) fn artifact(hash: ContentHash) -> Self {
        Self {
            kind: ContentKind::Artifact,
            hash,
        }
    }

    pub(super) fn blob(hash: ContentHash) -> Self {
        Self {
            kind: ContentKind::Blob,
            hash,
        }
    }

    /// The failure of a node that was to hold this content and does not.
    pub(super) fn missing(self) -> StoreError {
        match self.kind {
            ContentKind::Artifact => StoreError::Artifact(self.hash),
            ContentKind::Blob => StoreError::Blob(self.hash),
        }
    }

    /// The failure of a node that lacks this content and that no other member gave it;
    /// `unreached` are the members that could not be asked or did not answer.
    pub(super) fn unobtained(self, unreached: Vec<NodeName>) -> StoreError {
        match self.kind {
            ContentKind::Artifact => StoreError::ArtifactUnobtained {
                artifact: self.hash,
                unreached,
            },
            ContentKind::Blob => StoreError::BlobUnobtained {
                blob: self.hash,
                unreached,
            },
        }
    }
}

/// The content a command names that this node does not hold; at least one item.
#[derive(Debug)]
pub(super) struct Lacking(Vec<Content>);

impl Lacking {
    /// The failure of this node for lacking it: the first item is missing.
    pub(super) fn missing(&self) -> StoreError {
        self.0[0].missing()
    }

    pub(super) fn into_content(self) -> Vec<Content> {
        self.0
    }
}

/// The store's content-addressed files.
pub(super) struct Contents {
    blobs: PathBuf,
    artifacts: PathBuf,
    /// The artifacts another member brought for each command that is not settled here, since
    /// this store opened.
    ///
    /// Every write of an artifact holds it as well, so a cleanup never removes one being written.
    kept: Mutex<BTreeMap<CommandId, BTreeSet<ContentHash>>>,
}

impl Contents {
    /// The content in the directories `paths` names.
    pub(super) fn new(paths: &StorePaths) -> Self {
        Self {
            blobs: paths.blobs.clone(),
            artifacts: paths.artifacts.clone(),
            kept: Mutex::default(),
        }
    }

    /// Where the blob `hash` lives.
    pub(super) fn blob_path(&self, hash: &ContentHash) -> PathBuf {
        blob_path(&self.blobs, hash)
    }

    fn path(&self, content: Content) -> PathBuf {
        match content.kind {
            ContentKind::Artifact => self.artifacts.join(artifact_file(&content.hash)),
            ContentKind::Blob => self.blob_path(&content.hash),
        }
    }

    /// Write `bytes` as content of `kind`, under their address; the address.
    pub(super) async fn put(
        &self,
        kind: ContentKind,
        bytes: &[u8],
    ) -> Result<ContentHash, StoreError> {
        match kind {
            ContentKind::Artifact => {
                let _writing = self.kept.lock().await;
                self.write(kind, bytes).await
            }
            ContentKind::Blob => self.write(kind, bytes).await,
        }
    }

    /// Write `bytes` that another member brought for `command`, as content of `kind`; the
    /// address.
    ///
    /// An artifact is kept from cleanup until the command is settled here.
    pub(super) async fn receive(
        &self,
        command: CommandId,
        kind: ContentKind,
        bytes: &[u8],
    ) -> Result<ContentHash, StoreError> {
        let mut kept = self.kept.lock().await;
        let hash = self.write(kind, bytes).await?;
        if kind == ContentKind::Artifact {
            kept.entry(command).or_default().insert(hash);
        }
        Ok(hash)
    }

    async fn write(&self, kind: ContentKind, bytes: &[u8]) -> Result<ContentHash, StoreError> {
        let hash = ContentHash::of(bytes);
        write(&self.path(Content { kind, hash }), bytes).await?;
        Ok(hash)
    }

    /// The bytes of `content`; none when this node does not hold them, or holds other bytes
    /// under the address.
    pub(super) async fn read(&self, content: Content) -> Result<Option<Vec<u8>>, StoreError> {
        let path = self.path(content);
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(backend(format!("reading {}: {error}", path.display()))),
        };
        Ok((ContentHash::of(&bytes) == content.hash).then_some(bytes))
    }

    /// The bytes of `content`; fails with [`Content::missing`] when this node does not hold
    /// them.
    pub(super) async fn get(&self, content: Content) -> Result<Vec<u8>, StoreError> {
        self.read(content).await?.ok_or_else(|| content.missing())
    }

    /// What of the content `command` names this node does not hold; none when it holds all of
    /// it.
    ///
    /// Only a registration names content, and only what its own value carries: its configuration
    /// original, and for each source directory it chooses the artifact, the source manifest and
    /// every file the manifest lists. The files of a tree whose manifest this node lacks are
    /// not known here, so that tree is listed as its manifest alone.
    pub(super) async fn lacking(&self, command: &Command) -> Result<Option<Lacking>, StoreError> {
        let Some(registration) = registration_of(command) else {
            return Ok(None);
        };
        let mut lacking = BTreeSet::new();
        // A manifest is read once, which lists its files; the rest is read to see it is held.
        let mut rest: BTreeSet<Content> = registration
            .configuration()
            .map(|configuration| Content::blob(configuration.source))
            .into_iter()
            .collect();
        for SourceDirectory { tree, artifact } in source_directories(registration) {
            rest.insert(artifact);
            match self.tree_files(tree).await? {
                Some(files) => rest.extend(files),
                None => {
                    lacking.insert(tree);
                }
            }
        }
        for content in rest {
            if self.read(content).await?.is_none() {
                lacking.insert(content);
            }
        }
        Ok((!lacking.is_empty()).then(|| Lacking(lacking.into_iter().collect())))
    }

    /// What to bring a leader that lacks `lacking` of the content `command` names: each item
    /// listed, and with a source manifest every file it lists.
    ///
    /// The leader lists a tree it holds no manifest of as the manifest alone, so the files go
    /// with it and the leader has nothing left to ask for. Fails with [`Content::missing`] for
    /// a manifest among them that this node does not hold.
    pub(super) async fn to_bring(
        &self,
        command: &Command,
        lacking: &[Content],
    ) -> Result<BTreeSet<Content>, StoreError> {
        let mut content: BTreeSet<Content> = lacking.iter().copied().collect();
        let trees = registration_of(command)
            .into_iter()
            .flat_map(source_directories);
        for SourceDirectory { tree, .. } in trees {
            if content.contains(&tree) {
                let files = self.tree_files(tree).await?;
                content.extend(files.ok_or_else(|| tree.missing())?);
            }
        }
        Ok(content)
    }

    /// The files the source manifest `tree` lists; none when this node does not hold the
    /// manifest.
    async fn tree_files(&self, tree: Content) -> Result<Option<Vec<Content>>, StoreError> {
        let Some(bytes) = self.read(tree).await? else {
            return Ok(None);
        };
        let manifest = manifest::Manifest::decode(&bytes)
            .map_err(|error| backend(format!("source tree {}: {error}", tree.hash)))?;
        Ok(Some(manifest.addresses().map(Content::blob).collect()))
    }

    /// Remove every artifact but `retained` and those kept for a command that is not settled
    /// here.
    ///
    /// A command is settled once `database` holds that it was rejected, or that this node has
    /// followed through the registration it was accepted as: from then on whoever gives
    /// `retained` knows the registration, so what is kept for the command is let go first.
    pub(super) async fn retain_artifacts(
        &self,
        database: &Ordered<Database>,
        retained: &HashSet<ContentHash>,
    ) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().await;
        let commands: Vec<CommandId> = kept.keys().copied().collect();
        let settled = database
            .run(move |database| {
                let connection = &database.connection;
                let followed = registry::followed(connection)?;
                let mut settled = Vec::new();
                for command in commands {
                    let over = match control::decided(connection, command)? {
                        None => false,
                        Some(Decision::Registered { registration }) => {
                            followed >= Some(registration)
                        }
                        Some(_) => true,
                    };
                    if over {
                        settled.push(command);
                    }
                }
                Ok::<_, StoreError>(settled)
            })
            .await
            .map_err(backend)??;
        for command in settled {
            kept.remove(&command);
        }
        let keeping: BTreeSet<String> = retained
            .iter()
            .chain(kept.values().flatten())
            .map(artifact_file)
            .collect();
        let mut files = tokio::fs::read_dir(&self.artifacts)
            .await
            .map_err(backend)?;
        while let Some(file) = files.next_entry().await.map_err(backend)? {
            if !file
                .file_name()
                .to_str()
                .is_some_and(|name| keeping.contains(name))
            {
                tokio::fs::remove_file(file.path()).await.map_err(backend)?;
            }
        }
        Ok(())
    }
}

/// The registration whose content `command` names; a command of any other kind names none.
fn registration_of(command: &Command) -> Option<&Registration> {
    match &command.body {
        CommandBody::Register(registration) => Some(registration),
        _ => None,
    }
}

/// A source directory a registration chooses, as the content its origin names.
struct SourceDirectory {
    /// The manifest of its source tree.
    tree: Content,
    /// The component bytes built from it.
    artifact: Content,
}

/// The source directories `registration` chooses.
///
/// A generation of any other origin brings no content of its own: it runs the host's factory
/// code, or bytes an earlier registration brought.
fn source_directories(registration: &Registration) -> impl Iterator<Item = SourceDirectory> + '_ {
    registration
        .generations()
        .iter()
        .filter_map(|generation| match generation.origin {
            Origin::Directory {
                source, artifact, ..
            } => Some(SourceDirectory {
                tree: Content::blob(source),
                artifact: Content::artifact(artifact),
            }),
            Origin::Factory | Origin::Settings { .. } | Origin::FactorySettings => None,
        })
}

/// The name of the file the artifact `hash` lives in.
fn artifact_file(hash: &ContentHash) -> String {
    format!("{hash}.wasm")
}

/// Write `bytes` to `path`, which addresses them, unless it holds them already.
async fn write(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    match tokio::fs::read(path).await {
        Ok(existing) if existing == bytes => return Ok(()),
        Ok(_) => {
            tracing::warn!(path = %path.display(), "replacing mismatched content-addressed file")
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(backend(format!("reading {}: {error}", path.display()))),
    }
    let parent = path
        .parent()
        .ok_or_else(|| backend("content path has no parent"))?;
    tokio::fs::create_dir_all(parent).await.map_err(backend)?;
    let temp = path.with_extension(format!("tmp.{}", ulid::Ulid::generate()));
    let mut file = tokio::fs::File::create(&temp).await.map_err(backend)?;
    file.write_all(bytes).await.map_err(backend)?;
    file.sync_all().await.map_err(backend)?;
    tokio::fs::rename(temp, path).await.map_err(backend)
}
