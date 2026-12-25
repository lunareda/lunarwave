// SPDX-License-Identifier: GPL-3.0-or-later
//! The FST reader on real files (`fixtures/digital`): a run from an open-source simulator gives
//! the same traces as the VCD file of the same run, every compression the reference writer uses
//! gives the same traces, and damaged or oversized files give errors.

use ferrosignal::Plot;
use ferrosignal_fst::{FstError, looks_like_fst, parse_fst_bytes};

const COUNTER_FST: &[u8] = include_bytes!("../../../fixtures/digital/counter.fst");
const COUNTER_VCD: &[u8] = include_bytes!("../../../fixtures/digital/counter.vcd");
const WRITER_ZLIB: &[u8] = include_bytes!("../../../fixtures/digital/writer-zlib.fst");
const WRITER_FASTLZ: &[u8] = include_bytes!("../../../fixtures/digital/writer-fastlz.fst");
const WRITER_LZ4_WRAPPED: &[u8] =
    include_bytes!("../../../fixtures/digital/writer-lz4-wrapped.fst");

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn first_plot(dataset: ferrosignal::WaveformDataset) -> Result<Plot, Box<dyn std::error::Error>> {
    dataset
        .plots
        .into_iter()
        .next()
        .ok_or_else(|| "no plot".into())
}

#[test]
fn gives_the_same_traces_as_the_vcd_of_the_same_run() -> TestResult {
    assert!(looks_like_fst(COUNTER_FST));
    let fst = first_plot(parse_fst_bytes(COUNTER_FST)?)?;
    let vcd = first_plot(ferrosignal_vcd::parse_vcd_bytes(COUNTER_VCD)?)?;
    // Scopes, names, widths and every change, aliases and buses included.
    assert_eq!(fst.digital, vcd.digital);
    assert!(fst.digital_trace("tb.dut.clk").is_some());
    assert_eq!(fst.x_values(), vcd.x_values());
    let ramp = |p: &Plot| p.signal_by_name("tb.ramp").map(|(_, s)| s.data.clone());
    assert!(ramp(&fst).is_some());
    assert_eq!(ramp(&fst), ramp(&vcd));
    Ok(())
}

#[test]
fn every_packing_of_the_reference_writer_gives_the_same_traces() -> TestResult {
    let zlib = first_plot(parse_fst_bytes(WRITER_ZLIB)?)?;
    for other in [WRITER_FASTLZ, WRITER_LZ4_WRAPPED] {
        assert!(looks_like_fst(other));
        let plot = first_plot(parse_fst_bytes(other)?)?;
        assert_eq!(plot.digital, zlib.digital);
        assert_eq!(plot.x_values(), zlib.x_values());
    }
    // Three data blocks read as one run; the alias, the 70-bit vector and the real all arrive.
    let clk = zlib.digital_trace("top.clk").ok_or("no clock")?;
    assert_eq!(clk.changes.len(), 3000);
    let alias = zlib.digital_trace("top.sub.clk").ok_or("no alias")?;
    assert_eq!(alias.changes, clk.changes);
    assert_eq!(
        zlib.digital_trace("top.sub.wide").map(|t| t.width),
        Some(70)
    );
    assert!(zlib.signal_by_name("top.ramp").is_some());
    Ok(())
}

/// The offset of the first block of type `kind` in a plain (not gzip-wrapped) FST file.
fn block(bytes: &[u8], kind: u8) -> Option<usize> {
    let mut at = 0usize;
    loop {
        let tpe = *bytes.get(at)?;
        if tpe == kind {
            return Some(at);
        }
        let len: [u8; 8] = bytes.get(at + 1..at + 9)?.try_into().ok()?;
        at = at.checked_add(1 + usize::try_from(u64::from_be_bytes(len)).ok()?)?;
    }
}

fn with_u64(bytes: &[u8], at: usize, value: u64) -> Vec<u8> {
    let mut out = bytes.to_vec();
    if let Some(slot) = out.get_mut(at..at + 8) {
        slot.copy_from_slice(&value.to_be_bytes());
    }
    out
}

#[test]
fn damaged_and_oversized_files_give_errors() -> TestResult {
    // Cut off anywhere: a dataset or an error, never a crash.
    for len in 0..COUNTER_FST.len() {
        let _ = parse_fst_bytes(COUNTER_FST.get(..len).unwrap_or_default());
    }
    let half = COUNTER_FST.get(..COUNTER_FST.len() / 2).unwrap_or_default();
    assert!(parse_fst_bytes(half).is_err());

    // Sizes read from the file are checked before memory is set aside for them.
    const GEOMETRY: u8 = 3;
    let geometry = block(WRITER_ZLIB, GEOMETRY).ok_or("no geometry block")?;
    let huge_count = with_u64(WRITER_ZLIB, geometry + 17, 1 << 40);
    assert!(matches!(
        parse_fst_bytes(&huge_count),
        Err(FstError::LimitExceeded(_))
    ));
    let huge_unpacked = with_u64(WRITER_ZLIB, geometry + 9, 1 << 40);
    assert!(parse_fst_bytes(&huge_unpacked).is_err());
    // A gzip wrapper that claims to unpack to more than the limit is refused before unpacking.
    let mut wrapped = vec![254u8];
    wrapped.extend_from_slice(&100u64.to_be_bytes());
    wrapped.extend_from_slice(&u64::MAX.to_be_bytes());
    wrapped.extend_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3]);
    assert!(matches!(
        parse_fst_bytes(&wrapped),
        Err(FstError::LimitExceeded(_))
    ));
    assert!(matches!(
        parse_fst_bytes(b"$timescale 1ns $end"),
        Err(FstError::Parse(_))
    ));
    Ok(())
}
