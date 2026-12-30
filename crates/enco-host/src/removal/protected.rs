//! The directories that a removal must leave in place, and what it would lose of them.
//!
//! The list is short on purpose. Hardly any ordinary removal leads to one of them, so there is no
//! need for a way to approve one that does.
use enco_core::Home;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    fmt,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

/// The directories of this node that a removal must leave in place.
///
/// They are the three here, Enco's store, `/` and each directory in it, and every directory that
/// holds one of them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ProtectedDirectories {
    /// The home directory of the user Enco runs as, which is what `~` stands for.
    pub user_home: Option<PathBuf>,
    /// The Enco home, which has the store in it.
    pub enco_home: Home,
    /// The Session's working directory.
    pub working_dir: PathBuf,
}

/// The protected directories, looked up on the disk.
///
/// They are told apart as directories, not by their paths, so one is recognized through a link, a
/// `..` or another spelling as well.
pub(super) struct OnDisk {
    user_home: Option<PathBuf>,
    /// Those whose contents are protected as well: all but the directories in `/`, which are
    /// recognized by where they are.
    with_contents: BTreeMap<DirectoryId, ProtectedDirectory>,
    /// Each directory that holds one of those, with its path and the one it holds.
    holding: BTreeMap<DirectoryId, (PathBuf, ProtectedDirectory)>,
}

/// A directory that a removal must leave in place, by what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProtectedDirectory {
    /// The top of the file system, `/`.
    Root,
    /// A directory in `/`.
    System(PathBuf),
    /// The home directory of the user Enco runs as.
    UserHome(PathBuf),
    /// The Enco home, which holds the files that the owner and the Agent write for Enco.
    EncoHome(PathBuf),
    /// The directory in the Enco home that holds Enco's store.
    Store(PathBuf),
    /// The Session's working directory.
    WorkingDir(PathBuf),
}

/// What a removal would lose of the protected directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Loss {
    /// One of them.
    Directory(ProtectedDirectory),
    /// The directory at this path, and with it a protected one that it holds.
    Holding(PathBuf, ProtectedDirectory),
    /// Everything in one of them, which stays itself.
    Contents(ProtectedDirectory),
}

/// Which directory it is, whatever path leads to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct DirectoryId {
    device: u64,
    inode: u64,
}

impl DirectoryId {
    /// The directory `path` leads to; none when it leads to nothing here.
    fn of(path: &Path) -> Option<Self> {
        let metadata = path.metadata().ok()?;
        Some(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }
}

impl ProtectedDirectories {
    /// Look them up. One that is not there now is left out: there is nothing to lose.
    pub(super) fn on_disk(&self) -> OnDisk {
        let mut protected = OnDisk {
            user_home: self.user_home.clone(),
            with_contents: BTreeMap::new(),
            holding: BTreeMap::new(),
        };
        let directories = [
            Some(ProtectedDirectory::Root),
            self.user_home.clone().map(ProtectedDirectory::UserHome),
            Some(ProtectedDirectory::EncoHome(self.enco_home.to_path_buf())),
            Some(ProtectedDirectory::Store(self.enco_home.data())),
            Some(ProtectedDirectory::WorkingDir(self.working_dir.clone())),
        ];
        for directory in directories.into_iter().flatten() {
            let Ok(path) = directory.path().canonicalize() else {
                continue;
            };
            for holder in path.ancestors().skip(1) {
                if let Some(id) = DirectoryId::of(holder) {
                    let held = || (holder.to_owned(), directory.clone());
                    protected.holding.entry(id).or_insert_with(held);
                }
            }
            if let Some(id) = DirectoryId::of(&path) {
                protected.with_contents.entry(id).or_insert(directory);
            }
        }
        protected
    }
}

impl OnDisk {
    /// The directory that `~` stands for.
    pub fn user_home(&self) -> Option<&Path> {
        self.user_home.as_deref()
    }

    /// What removing all of `paths` would lose; none when every protected directory stays.
    ///
    /// Together they may be all there is in a directory when no single one is. A link is removed
    /// itself, not what it leads to, unless a slash follows it.
    pub fn loss(&self, paths: &[PathBuf]) -> Option<Loss> {
        self.loss_of_contents(paths)
            .or_else(|| paths.iter().find_map(|path| self.loss_with(path)))
    }

    /// What removing `path` alone would lose.
    fn loss_with(&self, path: &Path) -> Option<Loss> {
        // With a slash behind it a link is followed, here as when it is removed.
        if !path.is_symlink()
            && let Some(id) = DirectoryId::of(path)
        {
            if let Some(directory) = self.with_contents.get(&id) {
                return Some(Loss::Directory(directory.clone()));
            }
            if let Some((holder, held)) = self.holding.get(&id) {
                return Some(Loss::Holding(holder.clone(), held.clone()));
            }
        }
        // A link in `/`, such as `/bin` or `/tmp`, is missed as much as a directory there.
        let root = Path::new("/");
        let name = path.file_name()?;
        let in_root = path.is_dir() && DirectoryId::of(parent(path)) == DirectoryId::of(root);
        in_root.then(|| Loss::Directory(ProtectedDirectory::System(root.join(name))))
    }

    /// What is lost when `paths` name everything in a directory that is not hidden, or everything
    /// that is.
    ///
    /// A single file or directory does not count: it may well be the one that is meant.
    fn loss_of_contents(&self, paths: &[PathBuf]) -> Option<Loss> {
        let mut named: BTreeMap<DirectoryId, BTreeSet<&OsStr>> = BTreeMap::new();
        for path in paths {
            if let Some(name) = path.file_name()
                && let Some(id) = DirectoryId::of(parent(path))
            {
                named.entry(id).or_default().insert(name);
            }
        }
        self.with_contents.iter().find_map(|(id, directory)| {
            // With one name alone there is no need to read what is there.
            let named = named.get(id).filter(|named| named.len() > 1)?;
            let there = names_in(directory.path()).into_iter();
            let (hidden, others): (Vec<_>, Vec<_>) = there.partition(|name| is_hidden(name));
            let all_named = |names: &[OsString]| {
                names.len() > 1 && names.iter().all(|name| named.contains(&**name))
            };
            (all_named(&others) || all_named(&hidden)).then(|| Loss::Contents(directory.clone()))
        })
    }
}

impl Loss {
    /// What to do when this is what is meant to go.
    pub fn if_meant(&self) -> &'static str {
        match self {
            // Clearing out where it works can be the Agent's work.
            Self::Contents(ProtectedDirectory::WorkingDir(_)) => {
                "If you mean these files, remove them one at a time."
            }
            _ => "If the owner wants this gone, ask them to remove it.",
        }
    }
}

impl ProtectedDirectory {
    fn path(&self) -> &Path {
        match self {
            Self::Root => Path::new("/"),
            Self::System(path)
            | Self::UserHome(path)
            | Self::EncoHome(path)
            | Self::Store(path)
            | Self::WorkingDir(path) => path,
        }
    }
}

impl fmt::Display for ProtectedDirectory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path().display();
        match self {
            Self::Root => write!(f, "`/`"),
            Self::System(_) => write!(f, "`{path}`, a directory of the system"),
            Self::UserHome(_) => write!(f, "the user's home directory `{path}`"),
            Self::EncoHome(_) => write!(f, "the Enco home `{path}`"),
            Self::Store(_) => write!(f, "Enco's store `{path}`"),
            Self::WorkingDir(_) => write!(f, "the working directory `{path}`"),
        }
    }
}

impl fmt::Display for Loss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Directory(directory) => write!(f, "{directory}"),
            Self::Holding(holder, held) => write!(f, "`{}`, which holds {held}", holder.display()),
            Self::Contents(directory) => write!(f, "everything in {directory}"),
        }
    }
}

/// The directory `path` is in, which for a bare name is the current one.
fn parent(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// The names in `directory`; none when it cannot be read.
pub(super) fn names_in(directory: &Path) -> Vec<OsString> {
    let entries = directory.read_dir().into_iter().flatten();
    entries.flatten().map(|entry| entry.file_name()).collect()
}

/// Whether the shell hides `name`: `*` does not find it, and `.*` finds no other.
pub(super) fn is_hidden(name: &OsStr) -> bool {
    name.as_bytes().starts_with(b".")
}
