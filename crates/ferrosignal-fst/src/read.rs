// SPDX-License-Identifier: GPL-3.0-or-later
//! Walking an FST file's hierarchy and value changes into a [`DumpBuilder`].

use std::collections::HashMap;
use std::io::Cursor;

use crate::fst::{
    FstFilter, FstHierarchyEntry, FstReader, FstSignalValue, FstVarType, ReaderError,
};
use ferrosignal::WaveformDataset;
use ferrosignal::model::dump::{
    DumpBuilder, DumpSignal, DumpVarKind, MAX_DUMP_VARIABLES, MAX_SCOPE_DEPTH, tidy_var_name,
};

use crate::{FstError, MAX_FST_BYTES};

/// The name the plot of an FST file carries.
const PLOT_NAME: &str = "Fast signal trace";
/// Block type of the header, the first block of a plain FST file.
const HEADER_BLOCK: u8 = 0;
/// Block type of the gzip wrapper around a whole FST file.
const GZIP_WRAPPER_BLOCK: u8 = 254;
/// Size of an FST header block, after its type byte and length.
const HEADER_LEN: u64 = 329;

fn be_u64(bytes: &[u8], at: usize) -> Option<u64> {
    let raw: [u8; 8] = bytes.get(at..at + 8)?.try_into().ok()?;
    Some(u64::from_be_bytes(raw))
}

pub(crate) fn looks_like_fst(head: &[u8]) -> bool {
    match head.first() {
        Some(&HEADER_BLOCK) => be_u64(head, 1) == Some(HEADER_LEN),
        Some(&GZIP_WRAPPER_BLOCK) => be_u64(head, 1).is_some_and(|len| len > 0),
        _ => false,
    }
}

/// A gzip-wrapped file is unpacked in memory: refuse one that says it unpacks to more than the
/// size limit before anything is unpacked.
pub(crate) fn check_wrapper(bytes: &[u8]) -> Result<(), FstError> {
    if !looks_like_fst(bytes) {
        return Err(FstError::Parse("not an FST file".to_owned()));
    }
    if bytes.first() == Some(&GZIP_WRAPPER_BLOCK) {
        let unpacked = be_u64(bytes, 9).unwrap_or(u64::MAX);
        if unpacked > MAX_FST_BYTES as u64 {
            return Err(FstError::LimitExceeded(
                "the unpacked FST file is too large",
            ));
        }
    }
    Ok(())
}

fn damaged(err: ReaderError) -> FstError {
    match err {
        ReaderError::Limit(what) => FstError::LimitExceeded(what),
        ReaderError::Damaged(what) => FstError::Parse(format!("the FST file is damaged: {what}")),
        other => FstError::Parse(format!("the FST file is damaged: {other}")),
    }
}

/// Seconds in one tick of a timescale of `10^exponent` seconds.
fn tick_seconds(exponent: i8) -> Result<f64, FstError> {
    if !(-21..=2).contains(&exponent) {
        return Err(FstError::Parse(format!(
            "a timescale of 1e{exponent} s is out of range"
        )));
    }
    Ok(10f64.powi(i32::from(exponent)))
}

/// Where the values of one FST signal handle go.
#[derive(Clone, Copy)]
enum Target {
    Signal(DumpSignal),
    Skip,
}

pub(crate) fn read(bytes: &[u8]) -> Result<WaveformDataset, FstError> {
    let mut reader = FstReader::open(Cursor::new(bytes)).map_err(damaged)?;
    let header = reader.get_header();
    if header.var_count > MAX_DUMP_VARIABLES as u64 || header.max_handle > MAX_DUMP_VARIABLES as u64
    {
        return Err(FstError::LimitExceeded("variable count"));
    }
    if header.end_time < header.start_time {
        return Err(FstError::Parse("the run ends before it starts".to_owned()));
    }

    // The hierarchy callback cannot fail, so the entries are kept and walked afterwards.
    let max_entries = MAX_DUMP_VARIABLES * 2 + MAX_SCOPE_DEPTH;
    let mut entries: Vec<FstHierarchyEntry> = Vec::new();
    let mut too_many = false;
    reader
        .read_hierarchy(|entry| {
            if entries.len() < max_entries {
                entries.push(entry);
            } else {
                too_many = true;
            }
        })
        .map_err(damaged)?;
    if too_many {
        return Err(FstError::LimitExceeded("hierarchy size"));
    }

    let mut dump = DumpBuilder::new(tick_seconds(header.timescale_exponent)?)?;
    let mut handles: HashMap<usize, Target> = HashMap::new();
    for entry in entries {
        match entry {
            FstHierarchyEntry::Scope { name, .. } => dump.push_scope(&name)?,
            FstHierarchyEntry::UpScope => dump.pop_scope(),
            FstHierarchyEntry::Var {
                tpe,
                name,
                length,
                handle,
                ..
            } => {
                let width = usize::try_from(length).unwrap_or(usize::MAX);
                let name = tidy_var_name(&name, width);
                let key = handle.get_index();
                let target = match (handles.get(&key), tpe) {
                    (Some(Target::Signal(signal)), _) => {
                        dump.add_alias(*signal, &name)?;
                        continue;
                    }
                    (Some(Target::Skip), _) | (None, FstVarType::GenericString) => Target::Skip,
                    (None, t) if t.is_real() => {
                        Target::Signal(dump.add_signal(&name, DumpVarKind::Real)?)
                    }
                    (None, FstVarType::Event) => {
                        Target::Signal(dump.add_signal(&name, DumpVarKind::Logic { width: 1 })?)
                    }
                    (None, _) => Target::Signal(dump.add_signal(
                        &name,
                        DumpVarKind::Logic {
                            width: width.max(1),
                        },
                    )?),
                };
                handles.insert(key, target);
            }
            // Attributes, source places and enum tables carry nothing drawn.
            _ => {}
        }
    }
    if dump.is_empty() {
        return Err(FstError::Parse("the file declares no variables".to_owned()));
    }

    dump.set_time(header.start_time)?;
    reader
        .read_signals(&FstFilter::all(), |time, handle, value| {
            let Some(Target::Signal(signal)) = handles.get(&handle.get_index()).copied() else {
                return Ok(());
            };
            dump.set_time(time)?;
            match value {
                FstSignalValue::String(bits) => dump.change_text(signal, bits),
                FstSignalValue::Real(v) => dump.change_real(signal, v),
            }
        })
        .map_err(|e| match e {
            crate::fst::ReadSignalsError::CallbackError(err) => FstError::from(err),
            crate::fst::ReadSignalsError::ReadError(err) => damaged(err),
        })?;
    dump.set_time(header.end_time)?;

    let plot = dump.finish(PLOT_NAME, &header.version, &header.date)?;
    let mut dataset = WaveformDataset::new();
    dataset.push_plot(plot)?;
    Ok(dataset)
}

#[cfg(test)]
mod tests;
