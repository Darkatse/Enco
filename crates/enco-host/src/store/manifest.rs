//! A source tree as the store keeps it: a manifest blob that names each file's blob by its path.
//!
//! Every member reads manifests that others wrote, and the registered address of a tree is the
//! address of its manifest, so the bytes are fixed here once: a compact JSON object with one key
//! per file in byte order, each mapping to the address of the file's bytes. What a path may be is
//! for the tree's reader to check.
use enco_core::ContentHash;
use std::collections::BTreeMap;

/// The manifest of a tree whose files are `files`, each a path with the address of its bytes.
///
/// A path given twice keeps the address given last.
pub(crate) fn encode<'a>(files: impl IntoIterator<Item = (&'a str, ContentHash)>) -> Vec<u8> {
    let files: BTreeMap<&str, ContentHash> = files.into_iter().collect();
    let object = files
        .into_iter()
        .map(|(path, hash)| (path.to_owned(), serde_json::Value::String(hash.to_string())))
        .collect();
    serde_json::Value::Object(object).to_string().into_bytes()
}

/// Each file `manifest` names, by path, with the address of its bytes.
///
/// Fails when the bytes are not a manifest.
pub(crate) fn decode(manifest: &[u8]) -> Result<BTreeMap<String, ContentHash>, serde_json::Error> {
    serde_json::from_slice(manifest)
}
