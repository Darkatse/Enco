//! The Enco home of a node, how the paths in it are written for the Agent, and how the paths the
//! Agent writes are read.
use serde::{Deserialize, Serialize};
use std::{
    ops::Deref,
    path::{Path, PathBuf},
};

/// The Enco home of a node: an absolute UTF-8 directory path.
///
/// Every node has its home in a place of its own. A path in the home that is written into a
/// conversation therefore starts with `$ENCO_HOME`, which each node reads as its own home, so it
/// still leads to the file after the conversation has moved to another node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PathBuf")]
pub struct Home(String);

/// An Enco home that is not an absolute UTF-8 path.
#[derive(Debug, thiserror::Error)]
#[error("the Enco home must be an absolute UTF-8 path: {}", .0.display())]
pub struct InvalidHome(PathBuf);

impl TryFrom<PathBuf> for Home {
    type Error = InvalidHome;

    fn try_from(path: PathBuf) -> Result<Self, Self::Error> {
        Self::new(path)
    }
}

impl Home {
    /// The environment variable that names the home: to Enco when it starts, and to every process
    /// it starts for the Agent.
    pub const VARIABLE: &str = "ENCO_HOME";

    /// What a path in the home starts with in text: the variable as a shell expands it.
    const PREFIX: &str = "$ENCO_HOME";

    /// The home at `path`, without checking the file system.
    pub fn new(path: PathBuf) -> Result<Self, InvalidHome> {
        if !path.is_absolute() {
            return Err(InvalidHome(path));
        }
        let path = path.into_os_string().into_string();
        path.map(Self).map_err(|path| InvalidHome(path.into()))
    }

    /// The absolute path of the home on its node.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The directory in the home that Enco keeps for itself: its store, its keys and what it builds.
    pub fn data(&self) -> PathBuf {
        self.join(".data")
    }

    /// `path` as text that every node reads as its own copy of the file.
    ///
    /// A path in the home starts with `$ENCO_HOME`; any other names a place on this node alone and
    /// is written in full.
    pub fn portable(&self, path: &Path) -> String {
        match path.strip_prefix(self) {
            Ok(inside) => within(Path::new(Self::PREFIX), inside)
                .display()
                .to_string(),
            Err(_) => path.display().to_string(),
        }
    }

    /// The path that `text`, an argument the Agent gave, stands for.
    ///
    /// As in a shell, one that starts with `$ENCO_HOME` is in this home, and one that starts with
    /// `~` is in the home directory of the user Enco runs as. Any other is as it is written: a
    /// relative one stays relative.
    pub fn expand(&self, text: &str) -> PathBuf {
        let path = Path::new(text);
        if let Ok(inside) = path.strip_prefix(Self::PREFIX) {
            return within(self, inside);
        }
        if let Ok(inside) = path.strip_prefix("~")
            && let Some(user) = std::env::home_dir()
        {
            return within(&user, inside);
        }
        path.into()
    }
}

/// The path `inside` in `directory`; `directory` itself when `inside` is empty.
fn within(directory: &Path, inside: &Path) -> PathBuf {
    directory.components().chain(inside.components()).collect()
}

impl Deref for Home {
    type Target = Path;

    fn deref(&self) -> &Path {
        Path::new(&self.0)
    }
}

impl AsRef<Path> for Home {
    fn as_ref(&self) -> &Path {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::Home;
    use std::path::Path;

    #[test]
    fn a_path_in_the_home_written_on_one_node_leads_into_the_home_of_another() {
        let home = |path: &str| Home::new(path.into()).unwrap();
        let (here, there) = (home("/Users/owner/.enco"), home("/home/enco"));
        let written = here.portable(&here.join(".data/blobs/ab"));
        assert_eq!(written, "$ENCO_HOME/.data/blobs/ab");
        assert_eq!(there.expand(&written), there.join(".data/blobs/ab"));
        assert_eq!(here.portable(&here), "$ENCO_HOME");
        assert_eq!(there.expand("$ENCO_HOME").to_str(), Some("/home/enco"));
        // Only the home's own paths change: not a neighbour that starts with the same letters.
        for elsewhere in [
            "/Users/owner/.enco-old/a",
            "notes.md",
            "$ENCO_HOMES/a",
            "~notes/a",
            "a/~",
        ] {
            assert_eq!(here.portable(Path::new(elsewhere)), elsewhere);
            assert_eq!(here.expand(elsewhere), Path::new(elsewhere));
        }
    }

    #[test]
    fn a_home_is_absolute() {
        assert!(Home::new("enco".into()).is_err());
    }
}
