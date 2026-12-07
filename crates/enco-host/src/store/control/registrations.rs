//! The registrations the control plane accepted, each with the content it brought.
//!
//! A registration is written once, when it is applied or a snapshot that holds it is installed,
//! and never changed. What a node runs of them is its own record, kept elsewhere.
use crate::sqlite::{document, optional_text, optional_unsigned, text, timestamp, unsigned};
use crate::store::{backend, encode, signed};
use enco_core::*;
use enco_kernel::StoreError;
use rusqlite::{Connection, Row, params};
use std::collections::BTreeMap;

/// Which registrations to read, by number.
#[derive(Clone, Copy)]
pub(in crate::store) enum Numbers {
    /// Every registration.
    All,
    /// Those up to and including this one; none when there is no such one.
    Through(Option<RegistrationId>),
    /// Those after this one; every registration when there is no such one.
    After(Option<RegistrationId>),
}

impl Numbers {
    /// The first and last number read, as the database compares them.
    fn bounds(self) -> Result<(i64, i64), StoreError> {
        let number = |id: Option<RegistrationId>| id.map_or(Ok(0), |id| signed(id.0));
        Ok(match self {
            Self::All => (1, i64::MAX),
            Self::Through(last) => (1, number(last)?),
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
        .map_err(backend)
}

/// Record an accepted registration with the content it brought.
pub(in crate::store) fn write(
    connection: &Connection,
    registration: &Registration,
) -> Result<(), StoreError> {
    let record = registration.record();
    let number = signed(record.id.0)?;
    let (initiator, session, call) = match &record.initiator {
        Initiator::Owner { .. } => ("owner", None, None),
        Initiator::Host => ("host", None, None),
        Initiator::Agent { session, call, .. } => {
            ("agent", Some(session.to_string()), Some(call.to_string()))
        }
    };
    connection
        .execute(
            "INSERT INTO registrations(id,initiator,session,call,reason,created_at)
             VALUES (?,?,?,?,?,?)",
            params![
                number,
                initiator,
                session,
                call,
                record.initiator.reason().map(Reason::as_str),
                timestamp(record.created_at)
            ],
        )
        .map_err(backend)?;
    for (plugin, name) in &record.names {
        connection
            .execute(
                "INSERT INTO registration_names(registration,plugin_id,name) VALUES (?,?,?)",
                params![number, plugin.to_string(), name.name.as_deref()],
            )
            .map_err(backend)?;
    }
    for (plugin, code) in &record.code {
        let factory = match code {
            RegisteredCode::Generation => None,
            RegisteredCode::Factory { artifact } => Some(artifact.to_string()),
        };
        connection
            .execute(
                "INSERT INTO registration_code(registration,plugin_id,factory) VALUES (?,?,?)",
                params![number, plugin.to_string(), factory],
            )
            .map_err(backend)?;
    }
    for generation in registration.generations() {
        write_generation(connection, generation)?;
    }
    if let Some(configuration) = registration.configuration() {
        connection
            .execute(
                "INSERT INTO config_generations(registration,document,source) VALUES (?,?,?)",
                params![
                    number,
                    encode(&configuration.document)?,
                    configuration.source.to_string()
                ],
            )
            .map_err(backend)?;
    }
    Ok(())
}

fn write_generation(connection: &Connection, record: &GenerationRecord) -> Result<(), StoreError> {
    let (intent, source, (based_on_generation, based_on_factory)) = match &record.origin {
        Origin::Code {
            intent: CodeIntent::Directory { source },
        } => (Some("directory"), Some(source.to_string()), (None, None)),
        Origin::Code {
            intent: CodeIntent::Factory,
        } => (Some("factory"), None, (None, None)),
        Origin::Settings { based_on } => (None, None, columns(*based_on)?),
    };
    connection
        .execute(
            "INSERT INTO plugin_generations(registration,plugin_id,artifact,settings,intent,source,
                 based_on_generation,based_on_factory)
             VALUES (?,?,?,?,?,?,?,?)",
            params![
                signed(record.id.registration.0)?,
                record.id.plugin.to_string(),
                record.artifact.to_string(),
                encode(&record.settings)?,
                intent,
                source,
                based_on_generation,
                based_on_factory
            ],
        )
        .map_err(backend)?;
    Ok(())
}

/// A plugin's code as two columns: a generation's registration, or factory code's artifact.
fn columns(code: PluginCode) -> Result<(Option<i64>, Option<String>), StoreError> {
    match code {
        PluginCode::Generation { registration } => Ok((Some(signed(registration.0)?), None)),
        PluginCode::Factory { artifact } => Ok((None, Some(artifact.to_string()))),
    }
}

/// The plugin's code two columns name, absent when both are empty.
fn code(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<PluginCode>> {
    let generation = optional_unsigned(row, column)?;
    let factory: Option<ContentHash> = optional_text(row, column + 1)?;
    Ok(match (generation, factory) {
        (Some(registration), _) => Some(PluginCode::Generation {
            registration: RegistrationId(registration),
        }),
        (None, Some(artifact)) => Some(PluginCode::Factory { artifact }),
        (None, None) => None,
    })
}

/// The registrations `numbers` selects, in order, each with the content it brought.
pub(in crate::store) fn read(
    connection: &Connection,
    numbers: Numbers,
) -> Result<Vec<Registration>, StoreError> {
    let bounds = numbers.bounds()?;
    let mut records: BTreeMap<RegistrationId, RegistrationRecord> = query(
        connection,
        "SELECT id,initiator,created_at,session,call,reason FROM registrations
         WHERE id BETWEEN ?1 AND ?2",
        bounds,
        |row| {
            let id = RegistrationId(unsigned(row, 0)?);
            Ok((
                id,
                RegistrationRecord {
                    id,
                    initiator: initiator(row)?,
                    names: BTreeMap::new(),
                    code: BTreeMap::new(),
                    created_at: text(row, 2)?,
                },
            ))
        },
    )?;
    let names: Vec<(RegistrationId, PluginId, RegisteredName)> = query(
        connection,
        "SELECT registration,plugin_id,name FROM registration_names
         WHERE registration BETWEEN ?1 AND ?2",
        bounds,
        |row| {
            Ok((
                RegistrationId(unsigned(row, 0)?),
                text(row, 1)?,
                RegisteredName {
                    name: optional_text(row, 2)?,
                },
            ))
        },
    )?;
    for (id, plugin, name) in names {
        record(&mut records, id)?.names.insert(plugin, name);
    }
    let activated: Vec<(RegistrationId, PluginId, RegisteredCode)> = query(
        connection,
        "SELECT registration,plugin_id,factory FROM registration_code
         WHERE registration BETWEEN ?1 AND ?2",
        bounds,
        |row| {
            Ok((
                RegistrationId(unsigned(row, 0)?),
                text(row, 1)?,
                match optional_text(row, 2)? {
                    None => RegisteredCode::Generation,
                    Some(artifact) => RegisteredCode::Factory { artifact },
                },
            ))
        },
    )?;
    for (id, plugin, activated) in activated {
        record(&mut records, id)?.code.insert(plugin, activated);
    }
    let mut generations: BTreeMap<RegistrationId, Vec<GenerationRecord>> = BTreeMap::new();
    for generation in query::<_, Vec<_>>(
        connection,
        "SELECT registration,plugin_id,artifact,settings,intent,source,
                based_on_generation,based_on_factory
         FROM plugin_generations WHERE registration BETWEEN ?1 AND ?2",
        bounds,
        generation,
    )? {
        generations
            .entry(generation.id.registration)
            .or_default()
            .push(generation);
    }
    let mut configurations: BTreeMap<RegistrationId, ConfigGeneration> = query(
        connection,
        "SELECT registration,document,source FROM config_generations
         WHERE registration BETWEEN ?1 AND ?2",
        bounds,
        |row| {
            let registration = RegistrationId(unsigned(row, 0)?);
            Ok((
                registration,
                ConfigGeneration {
                    registration,
                    document: document(row, 1)?,
                    source: text(row, 2)?,
                },
            ))
        },
    )?;
    records
        .into_values()
        .map(|record| {
            let id = record.id;
            Registration::new(
                record,
                generations.remove(&id).unwrap_or_default(),
                configurations.remove(&id),
            )
            .map_err(backend)
        })
        .collect()
}

fn record(
    records: &mut BTreeMap<RegistrationId, RegistrationRecord>,
    id: RegistrationId,
) -> Result<&mut RegistrationRecord, StoreError> {
    records
        .get_mut(&id)
        .ok_or_else(|| backend(format!("missing registration {id}")))
}

fn generation(row: &Row<'_>) -> rusqlite::Result<GenerationRecord> {
    Ok(GenerationRecord {
        id: GenerationId {
            registration: RegistrationId(unsigned(row, 0)?),
            plugin: text(row, 1)?,
        },
        artifact: text(row, 2)?,
        settings: document(row, 3)?,
        origin: match code(row, 6)? {
            Some(based_on) => Origin::Settings { based_on },
            None => Origin::Code {
                intent: match row.get::<_, String>(4)?.as_str() {
                    "directory" => CodeIntent::Directory {
                        source: text(row, 5)?,
                    },
                    "factory" => CodeIntent::Factory,
                    kind => return Err(invalid_kind(4, kind)),
                },
            },
        },
    })
}

fn initiator(row: &Row<'_>) -> rusqlite::Result<Initiator> {
    Ok(match row.get::<_, String>(1)?.as_str() {
        "owner" => Initiator::Owner {
            reason: optional_text(row, 5)?,
        },
        "host" => Initiator::Host,
        "agent" => Initiator::Agent {
            session: text(row, 3)?,
            call: text(row, 4)?,
            reason: text(row, 5)?,
        },
        kind => return Err(invalid_kind(1, kind)),
    })
}

fn invalid_kind(column: usize, kind: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Text,
        format!("unknown registration kind {kind}").into(),
    )
}

fn query<T, C: FromIterator<T>>(
    connection: &Connection,
    sql: &str,
    (first, last): (i64, i64),
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<C, StoreError> {
    connection
        .prepare(sql)
        .map_err(backend)?
        .query_map([first, last], map)
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}

/// Remove every registration and its content, before a snapshot's are written in their place.
pub(in crate::store) fn clear(connection: &Connection) -> Result<(), StoreError> {
    connection
        .execute_batch(
            "DELETE FROM registration_code; DELETE FROM registration_names;
             DELETE FROM plugin_generations; DELETE FROM config_generations;
             DELETE FROM registrations;",
        )
        .map_err(backend)
}
