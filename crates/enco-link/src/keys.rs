//! This node's keys for the link: the private halves in key files, the public halves in the
//! node's member record.
use crate::{endpoint, identity::IdentityPair};
use enco_core::{EndpointId, IdentityKey, Member, NodeId};
use enco_host::key_file::{self, KeyError};
use iroh::SecretKey;
use std::path::PathBuf;

/// Where a node keeps the private halves of its keys for the link.
#[derive(Debug, Clone)]
pub struct KeyFiles {
    /// The key file of the pair the node proves itself with to other members.
    pub identity: PathBuf,
    /// The key file of the pair the node's end of a connection is addressed by.
    pub endpoint: PathBuf,
    /// The key file of the relay the node runs, whose certificate its record declares; created
    /// the first time the node declares a relay.
    pub relay: PathBuf,
}

/// The public halves of a node's keys for the link, as its member record carries them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKeys {
    /// What the node proves itself with to other members.
    pub identity_key: IdentityKey,
    /// What other members address the node's end of a connection by.
    pub endpoint: EndpointId,
}

/// A member's keys for the link, read from its node's key files.
#[derive(Debug)]
pub struct Keys {
    /// The member whose record names the keys.
    pub(crate) node: NodeId,
    pub(crate) identity: IdentityPair,
    pub(crate) endpoint: SecretKey,
    /// Where the key of the relay the node runs is kept, or is to be.
    pub(crate) relay_file: PathBuf,
}

impl Keys {
    /// The public halves of the keys kept in `files`, creating each key whose file is not there.
    ///
    /// The files are created as [`key_file::ensure`] creates one: a file already there is used
    /// as it is and never replaced, so this can run again after a crash. The relay's key is not
    /// among them: it is created when the node first declares a relay.
    pub fn ensure(files: &KeyFiles) -> Result<PublicKeys, KeyError> {
        let identity =
            key_file::ensure(&files.identity, IdentityPair::generate, IdentityPair::parse)?;
        let generate = || Ok(endpoint::generate());
        let endpoint = key_file::ensure(&files.endpoint, generate, endpoint::parse_secret)?;
        Ok(public(&identity, &endpoint))
    }

    /// The keys kept in `files`, which must be the ones the record `member` names.
    ///
    /// The relay's key is read when the relay starts, not here: a relay this node cannot serve
    /// keeps only that relay from serving, and the node starts all the same.
    pub fn open(files: &KeyFiles, member: &Member) -> Result<Self, KeyError> {
        let identity = key_file::open(&files.identity, IdentityPair::parse)?;
        let endpoint = key_file::open(&files.endpoint, endpoint::parse_secret)?;
        let public = public(&identity, &endpoint);
        let mismatch = |path: &PathBuf| KeyError::Mismatch { path: path.clone() };
        if public.identity_key != member.identity_key {
            return Err(mismatch(&files.identity));
        }
        if public.endpoint != member.endpoint {
            return Err(mismatch(&files.endpoint));
        }
        Ok(Self {
            node: member.node,
            identity,
            endpoint,
            relay_file: files.relay.clone(),
        })
    }
}

fn public(identity: &IdentityPair, endpoint: &SecretKey) -> PublicKeys {
    PublicKeys {
        identity_key: identity.public(),
        endpoint: endpoint::id(endpoint),
    }
}
