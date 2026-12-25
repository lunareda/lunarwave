// SPDX-License-Identifier: GPL-3.0-or-later
//! Reader for FST (fast signal trace) files, the compressed binary waveform format of
//! open-source digital simulators, part of FerroSignal.
//!
//! The file is decoded by a patched copy of the `fst-reader` crate kept in `src/fst` (see
//! ATTRIBUTION.md). The copy checks every size it reads from the file before it sets memory
//! aside, and returns an error wherever the original stopped with a panic, so a damaged file
//! gives an error in the desktop app and in a browser alike. As a second guard, the desktop build
//! also turns any panic left into an error.
//!
//! The decoded file fills the same [`ferrosignal::model::dump::DumpBuilder`] the VCD reader fills,
//! so both formats give the same digital groups and keep the same limits.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod fst;
mod read;

use ferrosignal::{WaveformDataset, WaveformError};

/// Largest FST file read, and the largest a gzip-wrapped one may unpack to: 512 MiB, or 64 MiB in
/// a browser build.
pub const MAX_FST_BYTES: usize = if cfg!(target_arch = "wasm32") {
    64 * 1024 * 1024
} else {
    512 * 1024 * 1024
};

/// Why an FST file could not be read.
#[derive(Debug, thiserror::Error)]
pub enum FstError {
    /// The file is damaged or not an FST file.
    #[error("{0}")]
    Parse(String),
    /// The file is larger than a size limit allows.
    #[error("size limit exceeded: {0}")]
    LimitExceeded(&'static str),
    /// The file could not be read from disk.
    #[error("cannot read the file: {0}")]
    Io(String),
}

impl From<WaveformError> for FstError {
    fn from(err: WaveformError) -> Self {
        match err {
            WaveformError::LimitExceeded(what) => Self::LimitExceeded(what),
            other => Self::Parse(other.to_string()),
        }
    }
}

/// Read a whole FST file held in memory into a dataset of one plot.
pub fn parse_fst_bytes(bytes: &[u8]) -> Result<WaveformDataset, FstError> {
    if bytes.len() > MAX_FST_BYTES {
        return Err(FstError::LimitExceeded("the FST file is too large"));
    }
    read::check_wrapper(bytes)?;
    if cfg!(target_arch = "wasm32") {
        return read::read(bytes);
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read::read(bytes)))
        .unwrap_or_else(|_| Err(FstError::Parse("the FST file is damaged".to_owned())))
}

/// Read the FST file at `path` into a dataset of one plot.
#[cfg(not(target_arch = "wasm32"))]
pub fn parse_fst_file(path: &std::path::Path) -> Result<WaveformDataset, FstError> {
    let len = std::fs::metadata(path)
        .map_err(|e| FstError::Io(e.to_string()))?
        .len();
    if len > MAX_FST_BYTES as u64 {
        return Err(FstError::LimitExceeded("the FST file is too large"));
    }
    let bytes = std::fs::read(path).map_err(|e| FstError::Io(e.to_string()))?;
    parse_fst_bytes(&bytes)
}

/// True when `head`, the first bytes of a file, start like an FST file: a header block, or the
/// gzip wrapper some writers put around the whole file.
#[must_use]
pub fn looks_like_fst(head: &[u8]) -> bool {
    read::looks_like_fst(head)
}
