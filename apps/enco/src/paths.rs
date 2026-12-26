use anyhow::{Context, Result};
use enco_core::Home;
use std::path::PathBuf;

#[derive(Clone)]
pub(crate) struct Paths {
    pub home: Home,
}

impl Paths {
    pub fn from_env() -> Result<Self> {
        let path = std::env::var_os(Home::VARIABLE)
            .map(PathBuf::from)
            .or_else(|| dirs::home_dir().map(|p| p.join(".enco")))
            .context("cannot determine home directory; set ENCO_HOME")?;
        Ok(Self {
            home: Home::new(std::path::absolute(path)?)?,
        })
    }

    pub fn config(&self) -> PathBuf {
        enco_core::IntentPath::Configuration.locate(&self.home)
    }

    pub fn workspace(&self) -> PathBuf {
        self.home.join("workspace")
    }

    pub fn profiles(&self) -> PathBuf {
        self.home.join(enco_core::PROFILES_DIRECTORY)
    }

    pub fn node(&self) -> PathBuf {
        self.home.join(enco_core::NODE_DIRECTORY)
    }

    pub fn data(&self) -> PathBuf {
        self.home.join(".data")
    }
    /// The files of the node's store.
    pub fn store(&self) -> enco_host::StorePaths {
        enco_host::StorePaths {
            home: self.home.clone(),
            db: self.data().join("enco.db"),
            blobs: self.blobs(),
            artifacts: self.data().join("artifacts"),
        }
    }
    pub fn blobs(&self) -> PathBuf {
        self.data().join("blobs")
    }
    /// The private half of the key pair this node receives secrets with.
    pub fn secrets_key(&self) -> PathBuf {
        self.keys().join("secrets.key")
    }
    /// The private halves of the keys this node's link to the other members uses.
    pub fn link_keys(&self) -> enco_link::KeyFiles {
        enco_link::KeyFiles {
            identity: self.keys().join("identity.key"),
            endpoint: self.keys().join("endpoint.key"),
            relay: self.keys().join("relay.key"),
        }
    }
    fn keys(&self) -> PathBuf {
        self.data().join("keys")
    }
    pub fn memory_db(&self) -> PathBuf {
        self.data().join("memory.db")
    }
    pub fn memory_index(&self) -> PathBuf {
        self.data().join("memory-index")
    }

    pub fn socket(&self) -> PathBuf {
        self.data().join("enco.sock")
    }

    pub fn lock(&self) -> PathBuf {
        self.data().join("enco.lock")
    }
}
