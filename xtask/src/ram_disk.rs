//! A RAM disk for the temporary files of the tests.
//!
//! Enco flushes what it stores to the disk. On macOS each flush has the drive write out all it has
//! cached, one flush after another, so hundreds of tests that store something mostly wait. What a
//! test writes need not outlive a power failure, and on a RAM disk the same calls return at once.
use anyhow::{Context, Result, bail};
use std::{path::Path, process::Command};

/// How much the disk holds. It takes memory as files are written, and gives it back as they go.
const SIZE: &str = "2G";

/// The mounted disk, until it is dropped.
pub struct RamDisk(());

impl RamDisk {
    /// Where the disk is mounted.
    pub const PATH: &str = "/Volumes/enco-tests";

    /// Mount the disk, or take over the one that a killed run left. None on other systems than
    /// macOS, whose temporary directory serves the tests well.
    pub fn mount() -> Result<Option<Self>> {
        if !cfg!(target_os = "macos") {
            return Ok(None);
        }
        if !Path::new(Self::PATH).exists() {
            let name = Self::PATH.trim_start_matches("/Volumes/");
            let device = diskutil(&["image", "attach", "--noMount", &format!("ram://{SIZE}")])?;
            diskutil(&["eraseVolume", "APFS", name, device.trim()])?;
        }
        Ok(Some(Self(())))
    }
}

impl Drop for RamDisk {
    /// Eject the disk, which frees its memory. That fails while another run still uses it; the last
    /// one to end ejects it.
    fn drop(&mut self) {
        let _ = diskutil(&["eject", Self::PATH]);
    }
}

/// What `diskutil` prints.
fn diskutil(arguments: &[&str]) -> Result<String> {
    let output = Command::new("diskutil")
        .args(arguments)
        .output()
        .context("running diskutil")?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        bail!("diskutil {}: {said}", arguments.join(" "));
    }
    Ok(String::from_utf8(output.stdout)?)
}
