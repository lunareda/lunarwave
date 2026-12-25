// SPDX-License-Identifier: GPL-3.0-or-later
//! A patched copy of the `fst-reader` crate, version 0.17.1, by Kevin Laeufer, from
//! <https://github.com/ekiwi/fst-reader>, under the BSD-3-Clause licence. Its copyright notices
//! and licence are kept in each file and in `LICENSE-fst-reader` beside this crate's manifest.
//!
//! The changes, recorded in ATTRIBUTION.md: the code that only the original's own tests used is
//! left out, every size read from a file is checked against a limit before memory is set aside
//! for it, and every place that stopped with a panic on a damaged file returns an error instead.
//!
//! The files keep the original's layout, longer than FerroSignal's own, so the copy can be
//! compared with a newer release of the original.

// Indexing and slicing that could panic are refused by the compiler here. The `+` and `-` left
// in this copy each work on values already bounded (a byte, a counter below a checked length);
// every sum or difference of lengths and offsets read from the file goes through `add`, `sub`,
// `checked_len` or `unpacked_len` in `io`.
#![deny(clippy::indexing_slicing)]

mod fastlz;
mod io;
mod reader;
mod types;

pub use io::{ReadSignalsError, ReaderError};
pub use reader::{FstFilter, FstReader, FstSignalValue};
pub use types::{FstHierarchyEntry, FstVarType};
