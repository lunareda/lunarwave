// SPDX-License-Identifier: GPL-3.0-or-later
//! `lunarwave render` and `lunarwave info` on real simulator output, and on files that are
//! cut off or claim to be huge: every case gives a picture or an error, never a crash.

use std::error::Error;
use std::path::{Path, PathBuf};

use lunarwave_app::cli::{Cli, parse};
use lunarwave_app::formats::open_dataset;
use lunarwave_app::render::{describe, run_render};

type TestResult = Result<(), Box<dyn Error>>;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/raw")
        .join(name)
}

fn scratch(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("lunarwave-cli-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn render(args: &[&str]) -> Result<PathBuf, String> {
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    match parse(&args)? {
        Cli::Render(req) => run_render(&req),
        other => Err(format!("not a render command: {other:?}")),
    }
}

#[test]
fn render_draws_real_files_as_svg_and_png() -> TestResult {
    let dir = scratch("render")?;
    let svg = dir.join("rc.svg");
    let rc = fixture("rc_tran_binary.raw");
    render(&[
        "render",
        &rc.to_string_lossy(),
        "-o",
        &svg.to_string_lossy(),
    ])?;
    let text = std::fs::read_to_string(&svg)?;
    assert!(text.starts_with("<svg") || text.starts_with("<?xml"));
    assert!(
        text.contains("v(out)"),
        "the default traces are the file's voltages"
    );

    // Chosen signals, one pane each, on another plot of a file with several.
    let png = dir.join("multi.png");
    let multi = fixture("multi_binary.raw");
    render(&[
        "render",
        &multi.to_string_lossy(),
        "--plot",
        "ac",
        "-s",
        "v(out)",
        "-s",
        "v(in)",
        "--stack",
        "--size",
        "640x400",
        "--theme",
        "paper",
        "-o",
        &png.to_string_lossy(),
    ])?;
    let bytes = std::fs::read(&png)?;
    assert_eq!(bytes.get(..4), Some(&b"\x89PNG"[..]));

    let info = describe(&multi).map_err(|e| e.to_string())?;
    assert!(info.contains("Transient Analysis") && info.contains("AC Analysis"));
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn value_change_dumps_and_fst_files_open_with_their_digital_traces_in_lanes() -> TestResult {
    let dir = scratch("vcd")?;
    // By its first bytes, whatever its name ends in.
    let vcd = dir.join("counter.dump");
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/digital/counter.vcd"),
        &vcd,
    )?;
    let info = describe(&vcd).map_err(|e| e.to_string())?;
    assert!(info.contains("tb.dut.count [4 bits"));
    // The first view: the real ramp in a pane, the digital traces in lanes below it.
    let svg = dir.join("counter.svg");
    render(&[
        "render",
        &vcd.to_string_lossy(),
        "-o",
        &svg.to_string_lossy(),
    ])?;
    let text = std::fs::read_to_string(&svg)?;
    assert!(text.contains("tb.ramp") && text.contains("tb.count"));
    // Chosen digital traces go into lanes too.
    render(&[
        "render",
        &vcd.to_string_lossy(),
        "-s",
        "tb.dut.data",
        "-o",
        &svg.to_string_lossy(),
    ])?;
    assert!(std::fs::read_to_string(&svg)?.contains("tb.dut.data"));
    // The FST file of the same run opens the same way, also by its first bytes.
    let fst = dir.join("counter.trace");
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/digital/counter.fst"),
        &fst,
    )?;
    let info = describe(&fst).map_err(|e| e.to_string())?;
    assert!(info.contains("tb.dut.count [4 bits"));
    render(&[
        "render",
        &fst.to_string_lossy(),
        "-s",
        "tb.dut.data",
        "-o",
        &svg.to_string_lossy(),
    ])?;
    assert!(std::fs::read_to_string(&svg)?.contains("tb.dut.data"));
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn bad_arguments_and_unknown_signals_are_errors() {
    let rc = fixture("rc_tran_binary.raw");
    let rc = rc.to_string_lossy();
    for args in [
        vec!["render"],
        vec!["render", &rc, "--size", "big"],
        vec!["render", &rc, "--size", "10x10"],
        vec!["render", &rc, "--theme", "neon"],
        vec!["render", &rc, "-o", "plot.gif"],
        vec!["render", &rc, "-s", "v(nowhere)", "-o", "never.svg"],
        vec!["render", &rc, "--plot", "7", "-o", "never.svg"],
        vec!["--frobnicate"],
    ] {
        assert!(render(&args).is_err(), "{args:?} should fail");
    }
    assert!(!Path::new("never.svg").exists());
}

/// A copy of a real file cut at `keep` bytes, and one whose header claims far more data than
/// any machine holds.
fn damaged_copies(dir: &Path) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut out = Vec::new();
    for name in [
        "rc_tran_binary.raw",
        "rlc_ac_ascii.raw",
        "logic_tran_binary.raw",
    ] {
        let bytes = std::fs::read(fixture(name))?;
        for keep in [0, 10, bytes.len() / 3, bytes.len() - 7] {
            let path = dir.join(format!("cut-{keep}-{name}"));
            std::fs::write(&path, bytes.get(..keep).unwrap_or_default())?;
            out.push(path);
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Some(start) = text.find("No. Points:") {
            let end = start + text.get(start..).and_then(|t| t.find('\n')).unwrap_or(0);
            let mut huge = bytes.clone();
            let claim = b"No. Points: 9999999999999";
            huge.splice(start..end, claim.iter().copied());
            let path = dir.join(format!("huge-{name}"));
            std::fs::write(&path, huge)?;
            out.push(path);
        }
    }
    Ok(out)
}

#[test]
fn cut_off_and_oversized_files_give_errors_not_crashes() -> TestResult {
    let dir = scratch("damaged")?;
    let copies = damaged_copies(&dir)?;
    assert!(copies.len() >= 12);
    let mut refused = 0;
    for path in &copies {
        // Opening either refuses with a message or gives a dataset the renderer can draw.
        match open_dataset(path, None) {
            Err(e) => {
                assert!(!e.to_string().is_empty());
                refused += 1;
            }
            Ok(ds) => assert!(ds.plots.iter().all(|p| p.point_count() <= 10_000_000)),
        }
        let out = dir.join("out.svg");
        let _ = render(&[
            "render",
            &path.to_string_lossy(),
            "-o",
            &out.to_string_lossy(),
        ]);
    }
    assert!(
        refused >= 6,
        "empty, header-only and huge files must be refused"
    );
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn a_command_explains_itself_and_keeps_its_input() -> TestResult {
    for command in ["render", "info"] {
        let args = [command.to_owned(), "--help".to_owned()];
        assert_eq!(parse(&args)?, Cli::Help);
    }
    // Without `-o` the picture is named after the input, which here is called like a picture.
    let input = scratch("input")?.join("run.svg");
    std::fs::copy(fixture("rc_tran_binary.raw"), &input)?;
    let before = std::fs::read(&input)?;
    assert!(render(&["render", &input.to_string_lossy()]).is_err());
    assert_eq!(std::fs::read(&input)?, before);
    Ok(())
}
