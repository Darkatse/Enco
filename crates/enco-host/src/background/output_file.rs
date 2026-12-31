//! The files that the output of commands in the background goes to.
use crate::{
    limits::{COMMAND_OUTPUT_FILE_BYTES, COMMAND_OUTPUT_FILE_KEPT_FOR, COMMAND_OUTPUT_LAST_BYTES},
    output::LastPart,
};
use std::{collections::BTreeSet, io, path::Path};
use tokio::{fs::File, io::AsyncWriteExt};

/// The output of a command, written to a file up to a limit, with its last part at hand.
///
/// The file can be read at any time: what is in it ends with a whole character and shows no secret
/// the command was given.
pub(super) struct OutputFile {
    /// Absent once nothing more is written to it.
    file: Option<File>,
    /// How many bytes it still takes.
    room: usize,
    last: LastPart,
}

impl OutputFile {
    /// Create the file at `path` with what the command has written `so_far`.
    pub async fn create(path: &Path, so_far: &str) -> io::Result<Self> {
        let mut file = File::create_new(path).await?;
        file.write_all(so_far.as_bytes()).await?;
        file.flush().await?;
        Ok(Self {
            file: Some(file),
            room: COMMAND_OUTPUT_FILE_BYTES.saturating_sub(so_far.len()),
            last: last_part(so_far),
        })
    }

    /// Add `text`. When the file is full or cannot be written, the command goes on without it.
    pub async fn write(&mut self, text: &str) {
        self.last.push(text);
        let Some(file) = &mut self.file else {
            return;
        };
        let taken = &text[..text.floor_char_boundary(self.room)];
        let is_full = taken.len() < text.len();
        self.room -= taken.len();
        let written = async {
            file.write_all(taken.as_bytes()).await?;
            if is_full {
                file.write_all(b"\n[truncated]\n").await?;
            }
            file.flush().await
        };
        let written = written.await;
        if let Err(error) = &written {
            tracing::warn!(%error, "the output of a command in the background is written no further");
        }
        if is_full || written.is_err() {
            self.file = None;
        }
    }

    /// The last part of what the command has written, also when the file did not take it.
    pub fn last_part(&self) -> &str {
        self.last.text()
    }
}

/// The last part of the output in the file at `path`; none when the file cannot be read any more.
pub(super) async fn last_part_in(path: &Path) -> Option<String> {
    let output = tokio::fs::read(path).await.ok()?;
    // Enco may have stopped in the middle of writing a character.
    let output = String::from_utf8_lossy(&output);
    Some(last_part(&output).text().to_owned())
}

/// Remove the files in `directory` that nothing was written to for as long as such a file is kept,
/// but for those named in `in_use`, whose commands still run.
pub(super) async fn remove_old_files(
    directory: &Path,
    in_use: &BTreeSet<String>,
) -> io::Result<()> {
    let mut files = tokio::fs::read_dir(directory).await?;
    while let Some(file) = files.next_entry().await? {
        let name = file.file_name();
        if name.to_str().is_some_and(|name| in_use.contains(name)) {
            continue;
        }
        let written_at = file.metadata().await?.modified()?;
        // One written to later than now, by a clock that was set since, is not old.
        let unwritten_for = written_at.elapsed().unwrap_or_default();
        if unwritten_for > COMMAND_OUTPUT_FILE_KEPT_FOR {
            tokio::fs::remove_file(file.path()).await?;
        }
    }
    Ok(())
}

fn last_part(output: &str) -> LastPart {
    let mut last = LastPart::new(COMMAND_OUTPUT_LAST_BYTES);
    last.push(output);
    last
}
