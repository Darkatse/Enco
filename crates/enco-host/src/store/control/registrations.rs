//! The registrations the control plane accepted, each written and read whole.
//!
//! A registration is written once, when it is applied or a snapshot that holds it is installed,
//! and never changed. What a node runs of them is its own record, kept elsewhere.
use crate::sqlite::{
    document, optional_text, optional_unsigned, text, timestamp, unknown, unsigned,
};
use crate::store::{BackendResult, encode, signed};
use enco_core::*;
use enco_kernel::StoreError;
use rusqlite::{Connection, Row, params};
use std::collections::BTreeMap;

/// Which registrations to read, by number.
#[derive(Clone, Copy)]
pub(in crate::store) enum Numbers {
    /// Every registration.
    All,
    /// Those after this one; every registration when there is no such one.
    After(Option<RegistrationId>),
}

impl Numbers {
    /// The first and last number read, as the database compares them.
    fn bounds(self) -> Result<Bounds, StoreError> {
        let number = |id: Option<RegistrationId>| id.map_or(Ok(0), |id| signed(id.0));
        Ok(match self {
            Self::All => (1, i64::MAX),
            Self::After(last) => (number(last)?.saturating_add(1), i64::MAX),
        })
    }
}

/// The number of the latest registration; none before the first.
pub(in crate::store) fn latest(
    connection: &Connection,
) -> Result<Option<RegistrationId>, StoreError> {
    connection
        .query_row("SELECT MAX(id) FROM registrations", [], |row| {
            optional_unsigned(row, 0)
        })
        .map(|latest| latest.map(RegistrationId))
        .backend()
}

/// Record an accepted registration.
pub(in crate::store) fn write(
    connection: &Connection,
    registration: &Registration,
) -> Result<(), StoreError> {
    let number = signed(registration.id.0)?;
    let initiator = InitiatorColumns::of(&registration.initiator);
    connection
        .execute(
            "INSERT INTO registrations(id,node,initiator,session,session_name,call,reason,
                 created_at)
             VALUES (?,?,?,?,?,?,?,?)",
            params![
                number,
                registration.node.to_string(),
                initiator.initiator,
                initiator.session,
                initiator.session_name,
                initiator.call,
                initiator.reason,
                timestamp(registration.created_at)
            ],
        )
        .backend()?;
    for (plugin, change) in &registration.plugins {
        write_plugin(connection, number, *plugin, change)?;
    }
    if let Some(configuration) = &registration.configuration {
        connection
            .execute(
                "INSERT INTO registration_configurations(registration,document,source)
                 VALUES (?,?,?)",
                params![
                    number,
                    encode(&configuration.document)?,
                    configuration.source.to_string()
                ],
            )
            .backend()?;
    }
    for (file, change) in &registration.instructions {
        connection
            .execute(
                "INSERT INTO registration_instructions(registration,file,text) VALUES (?,?,?)",
                params![
                    number,
                    file.to_string(),
                    change.content().map(RegisteredText::as_str)
                ],
            )
            .backend()?;
    }
    Ok(())
}

/// Record what the registration `number` did to `plugin`.
fn write_plugin(
    connection: &Connection,
    number: i64,
    plugin: PluginId,
    change: &PluginChange,
) -> Result<(), StoreError> {
    let kind = match change {
        PluginChange::Created { .. } => "created",
        PluginChange::Code { .. } => "code",
        PluginChange::Settings { .. } => "settings",
        PluginChange::Renamed { .. } => "renamed",
        PluginChange::Removed => "removed",
    };
    let (code, directory) = match change.code() {
        Some(CodeChoice::Directory(directory)) => (Some("directory"), Some(directory)),
        Some(CodeChoice::Factory) => (Some("factory"), None),
        None => (None, None),
    };
    connection
        .execute(
            "INSERT INTO registration_plugins(registration,plugin_id,kind,name,settings,code,
                 tree,sdk,artifact)
             VALUES (?,?,?,?,?,?,?,?,?)",
            params![
                number,
                plugin.to_string(),
                kind,
                change.name().flatten().map(PluginName::as_str),
                change.settings().map(encode).transpose()?,
                code,
                directory.map(|directory| directory.tree.to_string()),
                directory.map(|directory| directory.sdk.to_string()),
                directory.map(|directory| directory.artifact.to_string())
            ],
        )
        .backend()?;
    Ok(())
}

/// The registrations `numbers` selects, in order.
pub(in crate::store) fn read(
    connection: &Connection,
    numbers: Numbers,
) -> Result<Vec<Registration>, StoreError> {
    let bounds = numbers.bounds()?;
    let mut plugins: BTreeMap<_, BTreeMap<_, _>> = grouped(query(
        connection,
        "SELECT registration,plugin_id,kind,name,settings,code,tree,sdk,artifact
         FROM registration_plugins WHERE registration BETWEEN ?1 AND ?2",
        bounds,
        |row| {
            Ok((
                RegistrationId(unsigned(row, 0)?),
                text(row, 1)?,
                plugin_change(row)?,
            ))
        },
    )?);
    let mut configurations: BTreeMap<_, _> = query(
        connection,
        "SELECT registration,document,source FROM registration_configurations
         WHERE registration BETWEEN ?1 AND ?2",
        bounds,
        |row| {
            let configuration = Configuration {
                document: document(row, 1)?,
                source: text(row, 2)?,
            };
            Ok((RegistrationId(unsigned(row, 0)?), configuration))
        },
    )?;
    let mut instructions: BTreeMap<_, InstructionsChanges> = grouped(query(
        connection,
        "SELECT registration,file,text FROM registration_instructions
         WHERE registration BETWEEN ?1 AND ?2",
        bounds,
        |row| {
            let change = FileChange::leaving(optional_text(row, 2)?);
            Ok((RegistrationId(unsigned(row, 0)?), text(row, 1)?, change))
        },
    )?);
    query(
        connection,
        "SELECT id,node,initiator,session,session_name,call,reason,created_at FROM registrations
         WHERE id BETWEEN ?1 AND ?2 ORDER BY id",
        bounds,
        |row| {
            let id = RegistrationId(unsigned(row, 0)?);
            Ok(Registration {
                id,
                node: text(row, 1)?,
                initiator: initiator(row, 2)?,
                plugins: plugins.remove(&id).unwrap_or_default(),
                configuration: configurations.remove(&id),
                instructions: instructions.remove(&id).unwrap_or_default(),
                created_at: text(row, 7)?,
            })
        },
    )
}

type Bounds = (i64, i64);

/// The map each registration holds, from `rows` that each give one entry of it.
fn grouped<K: Ord, V>(
    rows: Vec<(RegistrationId, K, V)>,
) -> BTreeMap<RegistrationId, BTreeMap<K, V>> {
    let mut grouped: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
    for (registration, key, value) in rows {
        grouped.entry(registration).or_default().insert(key, value);
    }
    grouped
}

/// What a row of `registration_plugins` records, its columns selected in the table's order.
fn plugin_change(row: &Row<'_>) -> rusqlite::Result<PluginChange> {
    Ok(match row.get::<_, String>(2)?.as_str() {
        "created" => PluginChange::Created {
            name: text(row, 3)?,
            code: code_choice(row)?,
            settings: document(row, 4)?,
        },
        "code" => PluginChange::Code {
            code: code_choice(row)?,
            settings: document(row, 4)?,
        },
        "settings" => PluginChange::Settings {
            settings: document(row, 4)?,
        },
        "renamed" => PluginChange::Renamed {
            name: text(row, 3)?,
        },
        "removed" => PluginChange::Removed,
        kind => return Err(unknown(2, "change", kind)),
    })
}

/// The code a row [`plugin_change`] reads chose.
fn code_choice(row: &Row<'_>) -> rusqlite::Result<CodeChoice> {
    Ok(match row.get::<_, String>(5)?.as_str() {
        "directory" => CodeChoice::Directory(SourceDirectory {
            tree: text(row, 6)?,
            sdk: text(row, 7)?,
            artifact: text(row, 8)?,
        }),
        "factory" => CodeChoice::Factory,
        kind => return Err(unknown(5, "code", kind)),
    })
}

/// An initiator as the five columns a registration's row holds it in, named as the columns
/// are: `initiator`, `session`, `session_name`, `call` and `reason`.
pub(in crate::store) struct InitiatorColumns<'a> {
    pub initiator: &'static str,
    pub session: Option<String>,
    pub session_name: Option<&'a str>,
    pub call: Option<String>,
    pub reason: Option<&'a str>,
}

impl<'a> InitiatorColumns<'a> {
    pub(in crate::store) fn of(initiator: &'a Initiator) -> Self {
        let (kind, session, call) = match initiator {
            Initiator::Owner { .. } => ("owner", None, None),
            Initiator::Host => ("host", None, None),
            Initiator::Agent { session, call, .. } => ("agent", Some(session), Some(call)),
        };
        Self {
            initiator: kind,
            session: session.map(|session| session.id.to_string()),
            session_name: session.map(|session| session.name.as_str()),
            call: call.map(ToString::to_string),
            reason: initiator.reason().map(Reason::as_str),
        }
    }
}

/// The initiator a row holds in the five columns of [`InitiatorColumns`], selected in that
/// order with `first` as the index of the first.
pub(in crate::store) fn initiator(row: &Row<'_>, first: usize) -> rusqlite::Result<Initiator> {
    let [session, session_name, call, reason] = [1, 2, 3, 4].map(|offset| first + offset);
    Ok(match row.get::<_, String>(first)?.as_str() {
        "owner" => Initiator::Owner {
            reason: optional_text(row, reason)?,
        },
        "host" => Initiator::Host,
        "agent" => Initiator::Agent {
            session: SessionRef {
                id: text(row, session)?,
                name: text(row, session_name)?,
            },
            call: text(row, call)?,
            reason: text(row, reason)?,
        },
        kind => return Err(unknown(first, "initiator", kind)),
    })
}

fn query<T, C: FromIterator<T>>(
    connection: &Connection,
    sql: &str,
    (first, last): Bounds,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<C, StoreError> {
    connection
        .prepare(sql)
        .backend()?
        .query_map([first, last], map)
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// Remove every registration, before a snapshot's are written in their place.
pub(in crate::store) fn clear(connection: &Connection) -> Result<(), StoreError> {
    connection
        .execute_batch(
            "DELETE FROM registration_plugins; DELETE FROM registration_configurations;
             DELETE FROM registration_instructions; DELETE FROM registrations;",
        )
        .backend()
}
