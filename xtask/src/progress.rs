//! What a long command tells whoever runs it, in Cargo's style.
use anyhow::Result;
use std::io::{IsTerminal, Write};

const BAR: usize = 40;

/// Bytes in binary units with one decimal, as Cargo reports what it cleaned.
pub fn human(bytes: u64) -> String {
    const UNITS: [&str; 3] = ["KiB", "MiB", "GiB"];
    if bytes < 1024 {
        return format!("{bytes}B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1}{}", UNITS[unit])
}

/// A Cargo-style status line: a right-aligned verb, bold green on a terminal.
pub fn status(verb: &str, message: &str) -> Result<()> {
    let mut stderr = std::io::stderr();
    if stderr.is_terminal() {
        writeln!(stderr, "\x1b[1;32m{verb:>12}\x1b[0m {message}")?;
    } else {
        writeln!(stderr, "{verb:>12} {message}")?;
    }
    Ok(())
}

/// A one-line bar in Cargo's style on a terminal; nothing when stderr is redirected.
pub struct Progress {
    label: &'static str,
    total: usize,
    drawn: Option<usize>,
    terminal: bool,
}

impl Progress {
    pub fn new(label: &'static str, total: usize) -> Self {
        Self {
            label,
            total,
            drawn: None,
            terminal: std::io::stderr().is_terminal(),
        }
    }

    pub fn tick(&mut self, done: usize) -> Result<()> {
        let filled = BAR * done / self.total.max(1);
        // Redraw only as the bar grows, so thousands of entries do not flood the terminal.
        if !self.terminal || self.drawn == Some(filled) {
            return Ok(());
        }
        self.drawn = Some(filled);
        write!(
            std::io::stderr(),
            "\r\x1b[1;36m{:>12}\x1b[0m [{}>{}] {done}/{}",
            self.label,
            "=".repeat(filled),
            " ".repeat(BAR - filled),
            self.total
        )?;
        Ok(())
    }

    pub fn finish(&self) -> Result<()> {
        if self.drawn.is_some() {
            write!(std::io::stderr(), "\r\x1b[2K")?;
        }
        Ok(())
    }
}
