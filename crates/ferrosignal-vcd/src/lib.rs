// SPDX-License-Identifier: GPL-3.0-or-later
//! Reader for VCD (value change dump) files, the text format digital simulators write, part of
//! FerroSignal.
//!
//! The header's scopes and variables and the value changes that follow fill a
//! [`ferrosignal::model::dump::DumpBuilder`], which keeps the limits on variable count, width,
//! scope depth and stored changes, so a damaged or hostile file costs an error and never a
//! crash. Logic variables become digital traces grouped by scope; `real` variables become
//! analogue signals.
//!
//! A file that ends inside its header or inside a value change is an error. One that ends
//! between two value changes reads up to its last whole change, since simulators write VCD
//! files as they run.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod parse;
mod tokens;

use ferrosignal::WaveformError;

pub use parse::parse_vcd_bytes;

/// Largest VCD file read: 512 MiB, and 64 MiB in a browser.
pub const MAX_VCD_BYTES: usize = if cfg!(target_arch = "wasm32") {
    64
} else {
    512
} * 1024
    * 1024;

/// Why a VCD file could not be read.
#[derive(Debug, thiserror::Error)]
pub enum VcdError {
    /// The file is damaged or not a VCD file.
    #[error("line {line}: {message}")]
    Parse { line: usize, message: String },
    /// The file is larger than a size limit allows.
    #[error("size limit exceeded: {0}")]
    LimitExceeded(&'static str),
    /// The file could not be read from disk.
    #[error("cannot read the file: {0}")]
    Io(String),
    /// The data read did not make a valid waveform set.
    #[error("waveform error: {0}")]
    Waveform(WaveformError),
}

impl VcdError {
    /// A builder error found at `line`: limits stay limits, anything else names the line.
    pub(crate) fn at(line: usize, err: WaveformError) -> Self {
        match err {
            WaveformError::LimitExceeded(what) => Self::LimitExceeded(what),
            other => Self::Parse {
                line,
                message: other.to_string(),
            },
        }
    }
}

/// Read the VCD file at `path` into a dataset of one plot.
#[cfg(not(target_arch = "wasm32"))]
pub fn parse_vcd_file(path: &std::path::Path) -> Result<ferrosignal::WaveformDataset, VcdError> {
    let len = std::fs::metadata(path)
        .map_err(|e| VcdError::Io(e.to_string()))?
        .len();
    if len > MAX_VCD_BYTES as u64 {
        return Err(VcdError::LimitExceeded("the VCD file is too large"));
    }
    let bytes = std::fs::read(path).map_err(|e| VcdError::Io(e.to_string()))?;
    parse_vcd_bytes(&bytes)
}

/// True when `head`, the first bytes of a file, look like a VCD file: its first word is one
/// of the keywords a VCD header starts with.
#[must_use]
pub fn looks_like_vcd(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(head);
    let first = text.split_whitespace().next().unwrap_or("");
    matches!(
        first,
        "$date" | "$version" | "$timescale" | "$comment" | "$scope" | "$var" | "$timezero"
    )
}
