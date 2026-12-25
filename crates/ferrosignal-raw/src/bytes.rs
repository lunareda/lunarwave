// SPDX-License-Identifier: GPL-3.0-or-later
//! Hostile-input-safe `ngspice` Binary and ASCII `.raw` parser.
//!
//! Supports concatenated multi-plot `.raw` files (e.g. `.ac` + `.op` + `.tran`),
//! real and complex vectors, `grid=3` logarithmic frequency hints, and strict
//! pre-allocation size caps.

use std::io::Cursor;

use ferrosignal::WaveformDataset;

use crate::RawError;
use crate::stream::{RawLoadOptions, parse_raw_reader};

/// Maximum `.raw` byte buffer accepted by [`parse_raw_bytes`]: 512 MiB, and 64 MiB in a browser.
/// A phase-locked loop over a few microseconds already fills 80 MB.
pub const MAX_RAW_BYTES: usize = if cfg!(target_arch = "wasm32") {
    64
} else {
    512
} * 1024
    * 1024;

/// Parse an `ngspice` Binary or ASCII `.raw` byte buffer into a [`WaveformDataset`].
pub fn parse_raw_bytes(bytes: &[u8]) -> Result<WaveformDataset, RawError> {
    parse_raw_bytes_with_options(bytes, &RawLoadOptions::in_memory())
}

/// Parse an `ngspice` Binary or ASCII `.raw` byte buffer using explicit [`RawLoadOptions`].
pub fn parse_raw_bytes_with_options(
    bytes: &[u8],
    opts: &RawLoadOptions,
) -> Result<WaveformDataset, RawError> {
    if bytes.is_empty() {
        return Err(RawError::Parse("empty .raw buffer".to_owned()));
    }
    if (bytes.len() as u64) > opts.max_bytes {
        return Err(RawError::LimitExceeded(
            "the result file is too large: save fewer signals or simulate a shorter time",
        ));
    }
    parse_raw_reader(Cursor::new(bytes), opts)
}
