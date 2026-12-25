// SPDX-License-Identifier: GPL-3.0-or-later
//! Real simulator output from `fixtures/raw`: every file reads the same whole and streamed, the
//! values match the circuits, and damaged copies of the files never crash the reader.

use std::error::Error;
use std::io::Cursor;
use std::path::PathBuf;

use ferrosignal::{Plot, SignalData, WaveformDataset};
use ferrosignal_raw::{RawLoadOptions, parse_raw_bytes, parse_raw_reader};

type TestResult = Result<(), Box<dyn Error>>;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/raw")
}

fn fixture(name: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    Ok(std::fs::read(fixture_dir().join(name))?)
}

/// Each fixture's file name and bytes, sorted by name.
type Fixtures = Vec<(String, Vec<u8>)>;

fn all_fixtures() -> Result<Fixtures, Box<dyn Error>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(fixture_dir())? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "raw") {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            out.push((name, std::fs::read(&path)?));
        }
    }
    out.sort();
    Ok(out)
}

fn real<'a>(plot: &'a Plot, name: &str) -> Result<&'a [f64], Box<dyn Error>> {
    match plot.signal_by_name(name).map(|(_, s)| &s.data) {
        Some(SignalData::Real(v)) => Ok(v),
        _ => Err(format!("no real signal {name}").into()),
    }
}

fn layout_of(ds: &WaveformDataset) -> Vec<(String, usize, Vec<String>)> {
    ds.plots
        .iter()
        .map(|p| {
            let names = p.signals.iter().map(|s| s.name.clone()).collect();
            (p.plot_name.clone(), p.point_count(), names)
        })
        .collect()
}

#[test]
fn every_fixture_reads_the_same_whole_and_streamed() -> TestResult {
    let files = all_fixtures()?;
    assert_eq!(files.len(), 9, "fixtures/raw should hold 9 .raw files");
    for (name, bytes) in &files {
        let whole = parse_raw_bytes(bytes)?;
        let streamed = parse_raw_reader(Cursor::new(bytes), &RawLoadOptions::in_memory())?;
        assert_eq!(whole, streamed, "{name}: whole and streamed reads differ");
        assert!(!whole.plots.is_empty(), "{name}: no plots");
    }
    // The text and binary forms of one run hold the same plots and signals.
    for stem in ["rlc_ac", "diode_dc", "multi"] {
        let text = parse_raw_bytes(&fixture(&format!("{stem}_ascii.raw"))?)?;
        let binary = parse_raw_bytes(&fixture(&format!("{stem}_binary.raw"))?)?;
        assert_eq!(
            layout_of(&text),
            layout_of(&binary),
            "{stem}: text and binary differ"
        );
    }
    let multi = parse_raw_bytes(&fixture("multi_binary.raw")?)?;
    let names: Vec<&str> = multi.plots.iter().map(|p| p.plot_name.as_str()).collect();
    assert_eq!(
        names,
        ["Operating Point", "Transient Analysis", "AC Analysis"]
    );
    assert_eq!(
        parse_raw_bytes(&fixture("sweep_binary.raw")?)?.plots.len(),
        3
    );
    Ok(())
}

#[test]
fn simulator_values_match_the_circuits() -> TestResult {
    // RC step: one time constant (1 ms) after the step, the output is at 1 - 1/e of 1 V.
    let rc = parse_raw_bytes(&fixture("rc_tran_binary.raw")?)?;
    let plot = rc.plots.first().ok_or("no plot")?;
    let (t, out) = (real(plot, "time")?, real(plot, "v(out)")?);
    let i = t
        .iter()
        .position(|&x| x >= 1.0e-3)
        .ok_or("no sample at 1 ms")?;
    assert!(
        (out[i] - (1.0 - (-1.0f64).exp())).abs() < 0.01,
        "v(out) at 1 ms = {}",
        out[i]
    );

    // RLC low-pass: at 1/(2*pi*sqrt(LC)) the gain equals Q = sqrt(L/C)/R = 0.632.
    let rlc = parse_raw_bytes(&fixture("rlc_ac_binary.raw")?)?;
    let plot = rlc.plots.first().ok_or("no plot")?;
    let f0 = 1.0 / (2.0 * std::f64::consts::PI * (1.0e-3f64 * 1.0e-6).sqrt());
    let freqs = plot.x_values().ok_or("no frequency axis")?;
    let i = freqs
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - f0).abs().total_cmp(&(b.1 - f0).abs()))
        .map(|(i, _)| i)
        .ok_or("empty sweep")?;
    let Some((_, out)) = plot.signal_by_name("v(out)") else {
        return Err("no v(out)".into());
    };
    let SignalData::Complex(out) = &out.data else {
        return Err("v(out) is not complex".into());
    };
    let gain = out[i].magnitude();
    let q = (1.0e-3f64 / 1.0e-6).sqrt() / 50.0;
    // The nearest swept frequency is within 6 % of f0, where the gain is still within 10 %.
    assert!(
        (gain - q).abs() / q < 0.10,
        "gain at {} Hz = {gain}",
        freqs[i]
    );

    // The sweep runs differ only in R, so a larger R charges more slowly.
    let sweep = parse_raw_bytes(&fixture("sweep_binary.raw")?)?;
    let at_1ms: Vec<f64> = sweep
        .plots
        .iter()
        .map(|p| {
            let t = real(p, "time")?;
            let v = real(p, "v(out)")?;
            let i = t
                .iter()
                .position(|&x| x >= 1.0e-3)
                .ok_or("no sample at 1 ms")?;
            Ok(v[i])
        })
        .collect::<Result<_, Box<dyn Error>>>()?;
    assert!(at_1ms.windows(2).all(|w| w[0] > w[1]), "{at_1ms:?}");
    Ok(())
}

#[test]
fn damaged_copies_of_real_files_never_crash() -> TestResult {
    // A small fixed pseudo-random sequence, so a failure is repeatable.
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    };
    for (_, bytes) in all_fixtures()? {
        let mut damaged: Vec<Vec<u8>> = (0..bytes.len())
            .step_by((bytes.len() / 200).max(1))
            .map(|cut| bytes[..cut].to_vec())
            .collect();
        for _ in 0..200 {
            let mut b = bytes.clone();
            for _ in 0..1 + next(6) {
                let at = next(b.len());
                b[at] = next(256) as u8;
            }
            damaged.push(b);
        }
        for b in &damaged {
            // An error is fine; a crash fails the test.
            let _ = parse_raw_bytes(b);
            let _ = parse_raw_reader(Cursor::new(b), &RawLoadOptions::streaming_default());
        }
    }
    Ok(())
}
