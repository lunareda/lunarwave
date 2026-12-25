// SPDX-License-Identifier: GPL-3.0-or-later
//! The pieces a host puts around the plot: the signal browser groups a design's hierarchy,
//! and every side panel tab and the toolbar draw on real files without a crash.

use std::error::Error;
use std::path::PathBuf;

use egui::{Pos2, RawInput, Rect, Vec2};
use ferrosignal::MeasureKind;
use ferrosignal_egui::analysis::MeasureRow;
use ferrosignal_egui::analysis::readouts::cursor_readout;
use ferrosignal_egui::analysis::side_panel::{SIDE_TABS, show_side_panel};
use ferrosignal_egui::analysis::signals::{group_by_hierarchy, hierarchy_of, leaf_name};
use ferrosignal_egui::menus::chrome::NoControls;
use ferrosignal_egui::menus::toolbar::show_toolbar;
use ferrosignal_egui::{ToolbarOptions, WaveChrome, WaveformUiState};
use ferrosignal_raw::parse_raw_bytes;

type TestResult = Result<(), Box<dyn Error>>;

#[test]
fn signal_names_group_by_their_place_in_the_design() {
    assert_eq!(hierarchy_of("v(x1.x2.out)"), "x1.x2");
    assert_eq!(leaf_name("v(x1.x2.out)"), "v(out)");
    assert_eq!(hierarchy_of("v(out)"), "");
    let groups = group_by_hierarchy(&["v(out)", "v(x1.a)", "i(v1)", "v(x1.b)", "v(x2.a)"]);
    let shape: Vec<(&str, usize)> = groups.iter().map(|(g, s)| (*g, s.len())).collect();
    assert_eq!(shape, vec![("", 2), ("x1", 2), ("x2", 1)]);
}

#[test]
fn every_side_tab_and_the_toolbar_draw_on_real_files() -> TestResult {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/raw");
    let ctx = egui::Context::default();
    for name in [
        "rc_tran_binary.raw",
        "rlc_ac_binary.raw",
        "multi_binary.raw",
    ] {
        let dataset = parse_raw_bytes(&std::fs::read(dir.join(name))?)?;
        let mut wf = WaveformUiState::default();
        wf.reconcile_dataset(&dataset, 1);
        wf.cursors_enabled = true;
        for (tab, _) in SIDE_TABS {
            wf.sidebar_tab = tab;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let events = show_toolbar(
                        &mut wf,
                        ui,
                        Some(&dataset),
                        ToolbarOptions::default(),
                        &mut NoControls,
                    );
                    assert!(events.is_empty(), "nothing was pressed");
                    show_side_panel(
                        &mut wf,
                        ui,
                        &dataset,
                        &WaveChrome::default(),
                        &mut NoControls,
                        260.0,
                        500.0,
                    );
                });
            });
            assert_eq!(wf.sidebar_tab, tab);
        }
    }
    Ok(())
}

/// Cursors and measurements used to show nothing at all on an AC result.
#[test]
fn cursors_and_measurements_read_ac_traces() -> TestResult {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/raw");
    let dataset = parse_raw_bytes(&std::fs::read(dir.join("rlc_ac_binary.raw"))?)?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&dataset, 1);
    let trace = wf
        .panes
        .iter()
        .flat_map(|p| p.traces.iter())
        .map(|t| t.expr.clone())
        .next()
        .ok_or("no trace shown")?;

    let readout = cursor_readout(&wf, &dataset).ok_or("no cursor readout")?;
    let units: Vec<&str> = readout.traces.iter().map(|t| t.unit.as_str()).collect();
    assert_eq!(units.get(..2), Some(&["dB", "deg"][..]));
    assert!(readout.traces.iter().all(|t| t.value_a.is_some()));

    wf.analysis
        .add_measurement(MeasureRow::new(MeasureKind::Max, trace));
    let results = wf.analysis.results(&dataset, 1, &[0], (0.0, 0.0));
    let max = results.first().and_then(|r| r.first()).ok_or("no result")?;
    assert_eq!(max.unit, "dB");
    assert!(max.value.is_some_and(f64::is_finite));
    Ok(())
}

/// A new result showed the first three voltages of the file: supplies and nodes inside
/// subcircuits, and often not the output.
#[test]
fn a_new_result_shows_outputs_before_supplies_and_inner_nodes() -> TestResult {
    let raw = "Title: t\nPlotname: Transient Analysis\nFlags: real\nNo. Variables: 7\n\
               No. Points: 2\nVariables:\n\t0\ttime\ttime\n\t1\tv(vcc)\tvoltage\n\
               \t2\tv(vee)\tvoltage\n\t3\tv(vin)\tvoltage\n\t4\tv(x1.n1)\tvoltage\n\
               \t5\tv(vfb)\tvoltage\n\t6\tv(vout)\tvoltage\nValues:\n\
               0\t0\n\t5\n\t-5\n\t0\n\t0\n\t0\n\t0\n1\t1\n\t5\n\t-5\n\t1\n\t1\n\t1\n\t2\n";
    let dataset = parse_raw_bytes(raw.as_bytes())?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&dataset, 1);
    let shown: Vec<&str> = wf
        .panes
        .iter()
        .flat_map(|p| p.traces.iter().map(|t| t.expr.as_str()))
        .collect();
    assert_eq!(shown, ["v(vin)", "v(vfb)", "v(vout)"]);
    Ok(())
}
