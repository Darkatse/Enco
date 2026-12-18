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
    fn bounds(self) -> Result<Bounds, StoreError> {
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
    let initiator = InitiatorColumns::of(&record.initiator);
    connection
        .execute(
            "INSERT INTO registrations(id,node,initiator,session,session_name,call,reason,
                 created_at)
             VALUES (?,?,?,?,?,?,?,?)",
            params![
                number,
                record.node.to_string(),
                initiator.initiator,
                initiator.session,
                initiator.session_name,
                initiator.call,
                initiator.reason,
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
        let factory = matches!(code, RegisteredCode::Factory);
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
    for (file, text) in registration.instructions() {
        connection
            .execute(
                "INSERT INTO registration_instructions(registration,file,text) VALUES (?,?,?)",
                params![
                    number,
                    file.to_string(),
                    text.as_ref().map(Instructions::as_str)
                ],
            )
            .map_err(backend)?;
    }
    Ok(())
}

fn write_generation(connection: &Connection, record: &GenerationRecord) -> Result<(), StoreError> {
    let (origin, source, based_on) = match &record.origin {
        Origin::Directory { source, .. } => ("directory", Some(source.to_string()), None),
        Origin::Factory => ("factory", None, None),
        Origin::Settings { based_on, .. } => ("settings", None, Some(signed(based_on.0)?)),
        Origin::FactorySettings => ("factory_settings", None, None),
    };
    connection
        .execute(
            "INSERT INTO plugin_generations(registration,plugin_id,settings,origin,artifact,source,
                 based_on)
             VALUES (?,?,?,?,?,?,?)",
            params![
                signed(record.id.registration.0)?,
                record.id.plugin.to_string(),
                encode(&record.settings)?,
                origin,
                record.artifact().map(|artifact| artifact.to_string()),
                source,
                based_on
            ],
        )
        .map_err(backend)?;
    Ok(())
}

/// The registrations `numbers` selects, in order, each with the content it brought.
pub(in crate::store) fn read(
    connection: &Connection,
    numbers: Numbers,
) -> Result<Vec<Registration>, StoreError> {
    let bounds = numbers.bounds()?;
    let mut generations = generations(connection, bounds)?;
    let mut configurations = configurations(connection, bounds)?;
    let mut instructions = instructions(connection, bounds)?;
    records(connection, bounds)?
        .into_values()
        .map(|record| {
            let id = record.id;
            Registration::new(
                record,
                generations.remove(&id).unwrap_or_default(),
                configurations.remove(&id),
                instructions.remove(&id).unwrap_or_default(),
            )
            .map_err(backend)
        })
        .collect()
}

type Bounds = (i64, i64);

/// Each registration's record, with the names and the code it wrote.
fn records(
    connection: &Connection,
    bounds: Bounds,
) -> Result<BTreeMap<RegistrationId, RegistrationRecord>, StoreError> {
    let mut records: BTreeMap<RegistrationId, RegistrationRecord> = query(
        connection,
        "SELECT id,node,initiator,session,session_name,call,reason,created_at FROM registrations
         WHERE id BETWEEN ?1 AND ?2",
        bounds,
        |row| {
            let id = RegistrationId(unsigned(row, 0)?);
            Ok((
                id,
                RegistrationRecord {
                    id,
                    node: text(row, 1)?,
                    initiator: initiator(row, 2)?,
                    names: BTreeMap::new(),
                    code: BTreeMap::new(),
                    created_at: text(row, 7)?,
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
                if row.get::<_, bool>(2)? {
                    RegisteredCode::Factory
                } else {
                    RegisteredCode::Generation
                },
            ))
        },
    )?;
    for (id, plugin, activated) in activated {
        record(&mut records, id)?.code.insert(plugin, activated);
    }
    Ok(records)
}

/// The generations each registration brought.
fn generations(
    connection: &Connection,
    bounds: Bounds,
) -> Result<BTreeMap<RegistrationId, Vec<GenerationRecord>>, StoreError> {
    let mut generations: BTreeMap<RegistrationId, Vec<GenerationRecord>> = BTreeMap::new();
    for generation in query::<_, Vec<_>>(
        connection,
        "SELECT registration,plugin_id,settings,origin,artifact,source,based_on
         FROM plugin_generations WHERE registration BETWEEN ?1 AND ?2",
        bounds,
        generation,
    )? {
        generations
            .entry(generation.id.registration)
            .or_default()
            .push(generation);
    }
    Ok(generations)
}

/// The configuration each registration brought.
fn configurations(
    connection: &Connection,
    bounds: Bounds,
) -> Result<BTreeMap<RegistrationId, ConfigGeneration>, StoreError> {
    query(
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
    )
}

/// The standing instructions each registration changed.
fn instructions(
    connection: &Connection,
    bounds: Bounds,
) -> Result<BTreeMap<RegistrationId, InstructionsChanges>, StoreError> {
    let changed: Vec<(RegistrationId, InstructionsFile, Option<Instructions>)> = query(
        connection,
        "SELECT registration,file,text FROM registration_instructions
         WHERE registration BETWEEN ?1 AND ?2",
        bounds,
        |row| {
            Ok((
                RegistrationId(unsigned(row, 0)?),
                text(row, 1)?,
                optional_text(row, 2)?,
            ))
        },
    )?;
    let mut instructions: BTreeMap<RegistrationId, InstructionsChanges> = BTreeMap::new();
    for (id, file, text) in changed {
        instructions.entry(id).or_default().insert(file, text);
    }
    Ok(instructions)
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
        settings: document(row, 2)?,
        origin: match row.get::<_, String>(3)?.as_str() {
            "directory" => Origin::Directory {
                source: text(row, 5)?,
                artifact: text(row, 4)?,
            },
            "factory" => Origin::Factory,
            "settings" => Origin::Settings {
                based_on: RegistrationId(unsigned(row, 6)?),
                artifact: text(row, 4)?,
            },
            "factory_settings" => Origin::FactorySettings,
            kind => return Err(invalid_kind(3, kind)),
        },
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
        kind => return Err(invalid_kind(first, kind)),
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
    (first, last): Bounds,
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
             DELETE FROM registration_instructions; DELETE FROM registrations;",
        )
        .map_err(backend)
}
