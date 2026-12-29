//! Who holds each channel account: the latest hold alone.
use crate::sqlite::{optional_unsigned, text};
use crate::store::{BackendResult, rows, signed};
use enco_core::{ChannelAccount, CommitPos, Epoch};
use enco_kernel::StoreError;
use enco_space::{AccountRecord, Released};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::BTreeMap;

/// The columns of an account's row, in the order [`record`] reads them.
const COLUMNS: &str = "account, node, epoch, released, end_epoch, end_number";

fn record(row: &Row<'_>) -> rusqlite::Result<AccountRecord> {
    let end = optional_unsigned(row, 4)?.zip(optional_unsigned(row, 5)?);
    let end = end.map(|(epoch, number)| CommitPos {
        epoch: Epoch(epoch),
        number,
    });
    let is_released: bool = row.get(3)?;
    Ok(AccountRecord {
        account: text(row, 0)?,
        hold: rows::binding(row, 1, 2)?,
        released: is_released.then_some(Released { end }),
    })
}

/// Who holds `account`; none when no node ever did.
pub(in crate::store) fn of(
    connection: &Connection,
    account: &ChannelAccount,
) -> Result<Option<AccountRecord>, StoreError> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM channel_accounts WHERE account = ?"),
            [account.as_str()],
            record,
        )
        .optional()
        .backend()
}

/// Who holds each account that a node ever held, by the account.
pub(in crate::store) fn read(
    connection: &Connection,
) -> Result<BTreeMap<ChannelAccount, AccountRecord>, StoreError> {
    connection
        .prepare(&format!("SELECT {COLUMNS} FROM channel_accounts"))
        .backend()?
        .query_map([], record)
        .backend()?
        .map(|record| record.map(|record| (record.account.clone(), record)))
        .collect::<Result<_, _>>()
        .backend()
}

/// Replace the record of `record`'s account with it.
pub(super) fn write(connection: &Connection, record: &AccountRecord) -> Result<(), StoreError> {
    let end = record.released.and_then(|released| released.end);
    connection
        .execute(
            &format!("INSERT OR REPLACE INTO channel_accounts({COLUMNS}) VALUES (?,?,?,?,?,?)"),
            params![
                record.account.as_str(),
                record.hold.node.to_string(),
                signed(record.hold.epoch.0)?,
                record.released.is_some(),
                end.map(|end| signed(end.epoch.0)).transpose()?,
                end.map(|end| signed(end.number)).transpose()?,
            ],
        )
        .backend()?;
    Ok(())
}

/// Delete every record, before a snapshot's take their place.
pub(super) fn clear(connection: &Connection) -> Result<(), StoreError> {
    connection
        .execute("DELETE FROM channel_accounts", [])
        .backend()?;
    Ok(())
}
