//! A length-prefixed message on a stream: its length in four big-endian bytes, then the bytes.
//!
//! An end that lets go of a stream ends it as if it had said everything, so only the length
//! tells a whole message from one cut short.
use crate::exchange;
use iroh::endpoint::{RecvStream, SendStream};

/// Send `bytes` as one message, which may be at most `max` bytes long.
pub(crate) async fn write(stream: &mut SendStream, bytes: &[u8], max: usize) -> Result<(), String> {
    let length = u32::try_from(bytes.len())
        .ok()
        .filter(|_| bytes.len() <= max)
        .ok_or_else(|| too_long(bytes.len(), max))?;
    exchange::write(stream, &length.to_be_bytes())
        .await
        .map_err(account)?;
    exchange::write(stream, bytes).await.map_err(account)
}

/// Read one message, which may be at most `max` bytes long.
pub(crate) async fn read(stream: &mut RecvStream, max: usize) -> Result<Vec<u8>, String> {
    let mut length = [0; 4];
    exchange::read(stream, &mut length).await.map_err(account)?;
    let length = usize::try_from(u32::from_be_bytes(length))
        .ok()
        .filter(|length| *length <= max)
        .ok_or_else(|| "the other end sends a message longer than one may be".to_owned())?;
    let mut message = vec![0; length];
    exchange::read(stream, &mut message)
        .await
        .map_err(account)?;
    Ok(message)
}

fn too_long(length: usize, max: usize) -> String {
    format!("a message of {length} bytes is longer than the {max} a message may be")
}

fn account(error: impl std::fmt::Display) -> String {
    error.to_string()
}
