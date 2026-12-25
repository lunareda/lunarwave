// SPDX-License-Identifier: GPL-3.0-or-later
//! The viewer on real simulator output from `fixtures/raw`: every plot builds a view in each
//! pane mode, exports, keeps its saved view, and survives being drawn and used frame by frame.

use std::error::Error;
use std::path::PathBuf;

use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, Vec2};
use ferrosignal::{PaneMode, PlotTheme, Radix, SignalData, WaveformDataset, render_multi_plot_svg};
use ferrosignal_egui::analysis::drawer::{
    TabCtx, show_cursors_tab, show_measure_tab, show_notes_tab, show_spectrum_tab,
};
use ferrosignal_egui::analysis::export_csv::visible_traces_csv;
use ferrosignal_egui::menus::chrome::NoControls;
use ferrosignal_egui::paint::overview::show_overview_strip;
use ferrosignal_egui::paint::paint_waveform_canvas;
use ferrosignal_egui::spec::build_active_plot_spec;
use ferrosignal_egui::{
    BodeDisplayMode, WaveChrome, WaveformPaneConfig, WaveformTraceConfig, WaveformUiState,
    WaveformView,
};
use ferrosignal_raw::parse_raw_bytes;

type TestResult = Result<(), Box<dyn Error>>;

fn datasets() -> Result<Vec<(String, WaveformDataset)>, Box<dyn Error>> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/raw");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "raw") {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            out.push((name, parse_raw_bytes(&std::fs::read(&path)?)?));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!out.is_empty(), "no fixtures found");
    Ok(out)
}

/// The viewer opened on plot `idx`, as a host does when results arrive.
fn opened(ds: &WaveformDataset, idx: usize) -> Result<WaveformUiState, Box<dyn Error>> {
    let mut st = WaveformUiState::default();
    st.reconcile_dataset(ds, 1);
    st.select_plot(idx, ds)?;
    Ok(st)
}

fn signal_names(ds: &WaveformDataset, idx: usize) -> Vec<String> {
    ds.plots.get(idx).map_or_else(Vec::new, |p| {
        p.signals
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != p.x_index)
            .map(|(_, s)| s.name.clone())
            .take(3)
            .collect()
    })
}

fn renders(ds: &WaveformDataset, st: &WaveformUiState, what: &str) -> TestResult {
    let spec = build_active_plot_spec(ds, st, 1280, 720, PlotTheme::Dark)
        .ok_or_else(|| format!("{what}: no plot spec"))?;
    let svg =
        render_multi_plot_svg(ds, st.active_plot_idx, &spec).map_err(|e| format!("{what}: {e}"))?;
    assert!(
        svg.contains("<polyline") || svg.contains("<path"),
        "{what}: nothing drawn"
    );
    Ok(())
}

#[test]
fn every_real_plot_builds_each_view_exports_and_keeps_its_saved_view() -> TestResult {
    for (file, ds) in datasets()? {
        for (idx, plot) in ds.plots.iter().enumerate() {
            let what = format!("{file} plot {idx}");
            let st = opened(&ds, idx)?;
            assert!(
                st.total_trace_count() > 0,
                "{what}: no traces shown on open"
            );
            // The operating point is a table, not a plot.
            if plot.point_count() <= 1 {
                continue;
            }
            renders(&ds, &st, &what)?;
            let names = signal_names(&ds, idx);

            let mut stacked = st.clone();
            stacked.panes.clear();
            for n in &names {
                stacked.add_pane_for(n);
            }
            renders(&ds, &stacked, &format!("{what} stacked"))?;

            let mut lanes = st.clone();
            lanes.panes = vec![WaveformPaneConfig::with_traces(
                names
                    .iter()
                    .map(|n| WaveformTraceConfig::new(n.clone()))
                    .collect(),
            )];
            lanes.set_pane_mode(0, PaneMode::Lanes { radix: Radix::Hex });
            lanes.group_lanes_into_bus(0);
            renders(&ds, &lanes, &format!("{what} lanes"))?;

            if let [x, ..] = names.as_slice() {
                let mut xy = st.clone();
                xy.set_pane_mode(
                    0,
                    PaneMode::Xy {
                        x_signal: x.clone(),
                    },
                );
                renders(&ds, &xy, &format!("{what} x-y"))?;
            }

            let complex = matches!(
                plot.signals.first().map(|s| &s.data),
                Some(SignalData::Complex(_))
            );
            if complex {
                for mode in [BodeDisplayMode::Stacked, BodeDisplayMode::PhaseOnly] {
                    let mut bode = st.clone();
                    if let Some(p) = bode.panes.first_mut() {
                        p.bode_mode = mode;
                    }
                    renders(&ds, &bode, &format!("{what} {mode:?}"))?;
                }
                // An AC plot copies as magnitude and phase columns, one line per sample (it used
                // to copy nothing).
                let csv = visible_traces_csv(&ds, &st).ok_or_else(|| format!("{what}: no CSV"))?;
                let header = csv.lines().next().unwrap_or_default();
                assert!(
                    header.contains("(dB)") && header.contains("(deg)"),
                    "{what}: {header}"
                );
                assert_eq!(
                    csv.lines().count(),
                    plot.point_count() + 1,
                    "{what}: CSV rows"
                );
            } else {
                // One CSV line per sample under a header naming every visible trace.
                let csv = visible_traces_csv(&ds, &st).ok_or_else(|| format!("{what}: no CSV"))?;
                assert_eq!(
                    csv.lines().count(),
                    plot.point_count() + 1,
                    "{what}: CSV rows"
                );
            }

            let compat = ds.compatible_plot_indices(idx);
            if compat.len() > 1 {
                let mut overlay = st.clone();
                overlay.set_overlay_plots(&compat, &ds)?;
                renders(&ds, &overlay, &format!("{what} overlay"))?;
            }

            // The saved view comes back the same after a trip through the settings file.
            let saved = serde_json::to_value(WaveformView::capture(&stacked))?;
            let back = WaveformView::from_value(&saved).ok_or("saved view did not read back")?;
            let mut restored = opened(&ds, idx)?;
            back.apply(&mut restored, plot);
            assert_eq!(
                serde_json::to_value(WaveformView::capture(&restored))?,
                saved,
                "{what}"
            );
        }
    }
    Ok(())
}

/// Draw the viewer the way a host does: the overview strip, the plot and the four tabs.
fn frame(ctx: &egui::Context, input: RawInput, ds: &WaveformDataset, st: &mut WaveformUiState) {
    let chrome = WaveChrome::default();
    let _ = ctx.run(input, |ctx| {
        egui::SidePanel::right("tabs").show(ctx, |ui| {
            let tab = TabCtx {
                theme: &chrome,
                dataset: ds,
                width: 220.0,
                height: 600.0,
            };
            show_cursors_tab(st, ui, &tab, &mut NoControls);
            show_measure_tab(st, ui, &tab, &mut NoControls);
            show_spectrum_tab(st, ui, &tab, &mut NoControls);
            show_notes_tab(st, ui, &tab, &mut NoControls);
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            show_overview_strip(st, ui, &chrome, &mut NoControls, ds);
            paint_waveform_canvas(ui, ds, st, PlotTheme::Dark, &chrome);
        });
    });
}

#[test]
fn the_viewer_draws_every_real_plot_and_zooms_with_the_wheel() -> TestResult {
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
    let input = |events: Vec<Event>| RawInput {
        screen_rect: Some(screen),
        events,
        ..RawInput::default()
    };
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    for (file, ds) in datasets()? {
        for (idx, plot) in ds.plots.iter().enumerate() {
            if plot.point_count() <= 1 {
                continue;
            }
            let ctx = egui::Context::default();
            let mut st = opened(&ds, idx)?;
            st.cursors_enabled = true;
            let over = Pos2::new(400.0, 400.0);
            frame(&ctx, input(vec![Event::PointerMoved(over)]), &ds, &mut st);
            for _ in 0..20 {
                let wheel = Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, 40.0),
                    modifiers: Modifiers::NONE,
                };
                frame(
                    &ctx,
                    input(vec![Event::PointerMoved(over), wheel]),
                    &ds,
                    &mut st,
                );
            }
            let (lo, hi) = st
                .x_range
                .ok_or_else(|| format!("{file} plot {idx}: wheel did not zoom"))?;
            assert!(lo < hi, "{file} plot {idx}: empty range after zoom");
            // Keys, a drag and a right click over the plot must not upset the viewer.
            let press = |pressed| Event::PointerButton {
                pos: over,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(
                &ctx,
                input(vec![key(Key::A), key(Key::ArrowRight), key(Key::B)]),
                &ds,
                &mut st,
            );
            frame(&ctx, input(vec![press(true)]), &ds, &mut st);
            frame(
                &ctx,
                input(vec![Event::PointerMoved(Pos2::new(600.0, 420.0))]),
                &ds,
                &mut st,
            );
            frame(&ctx, input(vec![press(false)]), &ds, &mut st);
            let right = Event::PointerButton {
                pos: over,
                button: PointerButton::Secondary,
                pressed: true,
                modifiers: Modifiers::NONE,
            };
            frame(&ctx, input(vec![right]), &ds, &mut st);
            frame(&ctx, input(vec![key(Key::F)]), &ds, &mut st);
        }
    }
    Ok(())
}
