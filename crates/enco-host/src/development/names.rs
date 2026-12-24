//! Renaming plugins in the text of `config.toml`, which is the owner's and changes nowhere else.
//!
//! The text names each plugin as the registration it stands on does, so whatever takes it to
//! another registration makes the renames between the two in it. A name is found by where it
//! stands, not by what this host makes of the tables, so a draft that cannot be registered yet is
//! renamed in too.
use super::{ContentFailure, Development, EntryProblem, stored::StoredError};
use enco_core::{IntentPath, PluginName};
use enco_kernel::{
    ConfigTable, ENDPOINT_TABLE, FetchWait, PLUGIN_SETTINGS_TABLE, PROFILE_TABLE, RegisteredIntent,
};
use std::collections::{BTreeMap, BTreeSet};
use toml_edit::{DocumentMut, Item, Key, TableLike, TomlError, Value};

/// The new name of each renamed plugin, by its old one.
///
/// They change all at once: the new name of one plugin may be the old name of another.
pub(super) type Renames = BTreeMap<PluginName, PluginName>;

/// The plugins that `to` calls otherwise than `from` does; one that only `from` or only `to` has is
/// not among them.
pub(super) fn renames(from: &RegisteredIntent, to: &RegisteredIntent) -> Renames {
    let plugins = from.plugins.iter();
    let renamed = plugins.filter_map(|(name, plugin)| {
        let (other, _) = to.plugin_by_id(plugin.id)?;
        (other != name).then(|| (name.clone(), other.clone()))
    });
    renamed.collect()
}

/// The tables whose entries each name a plugin, and the keys that lead from an entry to the name.
///
/// The table of a plugin's settings is not among them: there the name is the entry's own key. A
/// place missing here would keep the old name, and the registry then refuses the rename.
const PLUGIN_NAME_KEYS: [(ConfigTable, &[&str]); 3] = [
    (ConfigTable::Named("channel"), &["plugin"]),
    (ENDPOINT_TABLE, &["plugin"]),
    (PROFILE_TABLE, &["composer", "plugin"]),
];

impl Development {
    /// The original of `config.toml` that `intent` holds, with `renames` made in it; none when that
    /// changes nothing.
    pub(super) async fn renamed_original(
        &self,
        intent: &RegisteredIntent,
        renames: &Renames,
    ) -> Result<Option<Vec<u8>>, StoredError> {
        let Some(held) = intent.configuration().filter(|_| !renames.is_empty()) else {
            return Ok(None);
        };
        let (by, source) = (held.registration.into(), held.content.source);
        let text = self.stored_original(&by, source, FetchWait::Never).await?;
        renamed(&text, renames).map_err(|problem| {
            let reason = format!("{} {problem}", IntentPath::Configuration);
            StoredError::Content(ContentFailure::Corrupt { reason })
        })
    }
}

/// The `config.toml` that is `text`, with `renames` made in it; none when that changes nothing.
///
/// Every line of it ends with `\n`, however `text` ended its own.
pub(super) fn renamed(text: &[u8], renames: &Renames) -> Result<Option<Vec<u8>>, EntryProblem> {
    let text = std::str::from_utf8(text).map_err(|_| EntryProblem::NotText)?;
    let parsed = text.parse();
    let mut document: DocumentMut =
        parsed.map_err(|error: TomlError| EntryProblem::Toml(error.to_string()))?;
    let mut changed = false;
    if let Some(settings) = entries(&mut document, PLUGIN_SETTINGS_TABLE) {
        changed = rename_keys(settings, renames);
    }
    for (table, keys) in PLUGIN_NAME_KEYS {
        let entries = entries(&mut document, table).into_iter();
        for (_, entry) in entries.flat_map(TableLike::iter_mut) {
            let plugin = keys
                .iter()
                .try_fold(entry, |item, key| item.as_table_like_mut()?.get_mut(key));
            if let Some(plugin) = plugin.and_then(Item::as_value_mut)
                && let Some(to) = plugin.as_str().and_then(|name| renames.get(name))
            {
                let written = std::mem::replace(plugin, Value::from(to.as_str()));
                *plugin.decor_mut() = written.decor().clone();
                changed = true;
            }
        }
    }
    Ok(changed.then(|| document.to_string().into_bytes()))
}

/// The entries of `table`, however it is written; none when `document` does not have it.
fn entries(document: &mut DocumentMut, table: ConfigTable) -> Option<&mut dyn TableLike> {
    document.get_mut(table.name())?.as_table_like_mut()
}

/// Make `renames` in the keys of `table`, each entry staying in its place among the others; returns
/// whether that changed one.
///
/// Where two entries would come to have one name, the owner wrote the new one already, and the
/// table is left as it is.
fn rename_keys(table: &mut dyn TableLike, renames: &Renames) -> bool {
    let keys: Vec<_> = table.iter().map(|(key, _)| key.to_owned()).collect();
    let after = |key: &str| {
        renames
            .get(key)
            .map_or(key.to_owned(), PluginName::to_string)
    };
    let distinct: BTreeSet<_> = keys.iter().map(|key| after(key)).collect();
    if distinct.len() < keys.len() || keys.iter().all(|key| after(key) == *key) {
        return false;
    }
    // The entries are kept in the order they were added, so all are taken out and added again.
    let entries = keys.iter();
    let entries = entries.filter_map(|key| table.key(key).cloned().zip(table.remove(key)));
    let entries: Vec<_> = entries.collect();
    for (written, entry) in entries {
        let key = match renames.get(written.get()) {
            Some(to) => Key::new(to.as_str())
                .with_leaf_decor(written.leaf_decor().clone())
                .with_dotted_decor(written.dotted_decor().clone()),
            None => written,
        };
        table.entry_format(&key).or_insert(entry);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name is found in every form TOML writes it in, and nothing else of the text changes: not
    /// the comments, the layout or the order, nor the same word where it names something else. No
    /// table is lost to one the owner wrote under the new name already.
    #[test]
    fn only_the_name_of_the_plugin_changes() {
        let text = r#"# About search
[plugin.other.config]
search = "search"

# Its own table
[plugin.search.config] # kept
label   = "search"
[plugin.search.secrets]
token = "search"

[endpoint]
inline = { plugin = "search", model = "search" }
[endpoint.search]
plugin   =   'search'   # quoted
[channel."chat"]
"plugin" = "search"
[profile.default.composer]
plugin = "search"
options = {}
[profile.plain]
composer = { plugin = "other" }
"#;
        let expected = r#"# About search
[plugin.other.config]
search = "search"

# Its own table
[plugin.finder.config] # kept
label   = "search"
[plugin.finder.secrets]
token = "search"

[endpoint]
inline = { plugin = "finder", model = "search" }
[endpoint.search]
plugin   =   "finder"   # quoted
[channel."chat"]
"plugin" = "finder"
[profile.default.composer]
plugin = "finder"
options = {}
[profile.plain]
composer = { plugin = "other" }
"#;
        let renames = [("search".parse().unwrap(), "finder".parse().unwrap())].into();
        let after = renamed(text.as_bytes(), &renames).unwrap().unwrap();
        assert_eq!(String::from_utf8(after.clone()).unwrap(), expected);
        assert_eq!(renamed(&after, &renames).unwrap(), None);
        // The settings written in one table keep their order and their comments.
        let inline = "[plugin]\n# First\nsearch.config = { a = 1 }\n# Second\nother.config = {}\n";
        let after = renamed(inline.as_bytes(), &renames).unwrap().unwrap();
        assert_eq!(after, inline.replace("search", "finder").into_bytes());
        let both = b"[plugin.search.config]\nmode = 1\n[plugin.finder.config]\nmode = 2\n";
        assert_eq!(renamed(both, &renames).unwrap(), None);
    }
}
