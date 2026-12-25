// SPDX-License-Identifier: GPL-3.0-or-later
//! Reader for SPICE `.raw` waveform files, Binary and ASCII, part of FerroSignal.
//!
//! Every size is checked before memory is set aside, so a damaged or hostile file costs an
//! error and never a crash. Files can be read whole from bytes or streamed from disk with
//! signal filtering and min-max downsampling that keeps narrow spikes.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod bytes;
pub mod stream;

pub use bytes::{MAX_RAW_BYTES, parse_raw_bytes, parse_raw_bytes_with_options};
#[cfg(not(target_arch = "wasm32"))]
pub use stream::parse_raw_file;
pub use stream::{
    DEFAULT_DOWNSAMPLE_MAX_POINTS, MAX_STREAM_RAW_BYTES, MAX_STREAM_SOURCE_POINTS, RawLoadOptions,
    RawPlotHeaderSummary, inspect_raw_reader, parse_raw_reader,
};

/// Why a `.raw` file could not be read.
#[derive(Debug, thiserror::Error)]
pub enum RawError {
    /// The file is damaged or not a `.raw` file.
    #[error("failed to parse .raw waveform data: {0}")]
    Parse(String),
    /// The file is larger than a size limit allows.
    #[error("size limit exceeded: {0}")]
    LimitExceeded(&'static str),
    /// The data read did not make a valid waveform set.
    #[error("waveform error: {0}")]
    Waveform(#[from] ferrosignal::WaveformError),
}
