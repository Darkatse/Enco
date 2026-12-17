//! The Space's secrets: each name's latest record, with the members its value is sealed to.
//!
//! A record is written when a set or a removal is applied, or a snapshot that holds it is
//! installed, and replaces the name's earlier one. A change of the members seals a record's
//! value anew and leaves its version.
use crate::sqlite::{text, unsigned};
use crate::store::{backend, signed};
use enco_core::{NodeId, SecretName};
use enco_kernel::StoreError;
use enco_space::{Sealed, SecretRecord};
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, BTreeSet};

/// Every secret's record, in name order.
pub(in crate::store) fn read(connection: &Connection) -> Result<Vec<SecretRecord>, StoreError> {
    let mut recipients: BTreeMap<SecretName, BTreeSet<NodeId>> = BTreeMap::new();
    let rows = connection
        .prepare("SELECT secret, member FROM secret_recipients")
        .map_err(backend)?
        .query_map([], |row| Ok((text(row, 0)?, text(row, 1)?)))
        .map_err(backend)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(backend)?;
    for (secret, member) in rows {
        recipients.entry(secret).or_default().insert(member);
    }
    connection
        .prepare("SELECT name, version, ciphertext FROM secrets ORDER BY name")
        .map_err(backend)?
        .query_map([], |row| {
            let name: SecretName = text(row, 0)?;
            let ciphertext: Option<String> = row.get(2)?;
            let sealed = ciphertext.map(|ciphertext| Sealed {
                to: recipients.remove(&name).unwrap_or_default(),
                ciphertext,
            });
            Ok(SecretRecord {
                name,
                version: unsigned(row, 1)?,
                sealed,
            })
        })
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}

/// Replace the record of `secret`'s name with it.
pub(in crate::store) fn write(
    connection: &Connection,
    secret: &SecretRecord,
) -> Result<(), StoreError> {
    let name = secret.name.as_str();
    let ciphertext = secret.sealed.as_ref().map(|sealed| &sealed.ciphertext);
    connection
        .execute(
            "INSERT INTO secrets(name, version, ciphertext) VALUES (?, ?, ?)
             ON CONFLICT(name) DO UPDATE SET version = excluded.version, ciphertext = excluded.ciphertext",
            params![name, signed(secret.version)?, ciphertext],
        )
        .map_err(backend)?;
    let to = secret.sealed.iter().flat_map(|sealed| &sealed.to);
    seal_to(connection, &secret.name, to)
}

/// Replace the sealed value of `name`, which holds one, with `sealed`; its version stays.
pub(in crate::store) fn reseal(
    connection: &Connection,
    name: &SecretName,
    sealed: &Sealed,
) -> Result<(), StoreError> {
    let held = connection
        .execute(
            "UPDATE secrets SET ciphertext = ? WHERE name = ? AND ciphertext IS NOT NULL",
            params![sealed.ciphertext, name.as_str()],
        )
        .map_err(backend)?;
    if held == 0 {
        return Err(backend(format!(
            "secret {name} holds no value to seal anew"
        )));
    }
    seal_to(connection, name, &sealed.to)
}

/// Replace the members the value of `name` is sealed to with `members`.
fn seal_to<'a>(
    connection: &Connection,
    name: &SecretName,
    members: impl IntoIterator<Item = &'a NodeId>,
) -> Result<(), StoreError> {
    let name = name.as_str();
    connection
        .execute("DELETE FROM secret_recipients WHERE secret = ?", [name])
        .map_err(backend)?;
    let mut recipient = connection
        .prepare("INSERT INTO secret_recipients(secret, member) VALUES (?, ?)")
        .map_err(backend)?;
    for member in members {
        recipient
            .execute(params![name, member.to_string()])
            .map_err(backend)?;
    }
    Ok(())
}

/// Remove every record, before a snapshot's take their place.
pub(in crate::store) fn clear(connection: &Connection) -> Result<(), StoreError> {
    connection
        .execute_batch("DELETE FROM secret_recipients; DELETE FROM secrets;")
        .map_err(backend)
}
