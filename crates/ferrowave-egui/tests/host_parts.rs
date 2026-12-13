// SPDX-License-Identifier: GPL-3.0-or-later
//! The pieces a host puts around the plot: the signal browser groups a design's hierarchy,
//! and every side panel tab and the toolbar draw on real files without a crash.

use std::error::Error;
use std::path::PathBuf;

use egui::{Pos2, RawInput, Rect, Vec2};
use ferrowave_egui::analysis::side_panel::{SIDE_TABS, show_side_panel};
use ferrowave_egui::analysis::signals::{group_by_hierarchy, hierarchy_of, leaf_name};
use ferrowave_egui::menus::chrome::NoControls;
use ferrowave_egui::menus::toolbar::show_toolbar;
use ferrowave_egui::{ToolbarOptions, WaveChrome, WaveformUiState};
use ferrowave_raw::parse_raw_bytes;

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
