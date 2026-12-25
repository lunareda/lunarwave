// SPDX-License-Identifier: GPL-3.0-or-later
//! Phase 2 keyboard navigation, solo/visibility toggles, weighted pane heights, and overview
//! strip edge-resize handles.

use std::error::Error;
use std::path::PathBuf;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use ferrosignal::{PlotTheme, WaveformDataset, build_multi_plot_layout};
use ferrosignal_egui::menus::chrome::NoControls;
use ferrosignal_egui::paint::overview::show_overview_strip;
use ferrosignal_egui::paint::paint_waveform_canvas;
use ferrosignal_egui::spec::build_active_plot_spec;
use ferrosignal_egui::{
    WaveChrome, WaveformPaneConfig, WaveformTraceConfig, WaveformUiState, WaveformView,
};
use ferrosignal_raw::parse_raw_bytes;

type TestResult = Result<(), Box<dyn Error>>;

fn load_rc() -> Result<WaveformDataset, Box<dyn Error>> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/raw/rc_tran_binary.raw");
    Ok(parse_raw_bytes(&std::fs::read(path)?)?)
}

fn key_event(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn keyboard_zoom_pan_pane_select_y_cursors_and_alt_move_work_via_focus() -> TestResult {
    let ds = load_rc()?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);
    wf.panes = vec![
        WaveformPaneConfig::with_traces(vec![
            WaveformTraceConfig::new("v(in)"),
            WaveformTraceConfig::new("v(out)"),
        ]),
        WaveformPaneConfig::with_traces(vec![WaveformTraceConfig::new("i(v1)")]),
    ];

    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0));
    let mut canvas_rect = Rect::NOTHING;

    let run = |wf: &mut WaveformUiState, canvas_rect: &mut Rect, events: Vec<Event>| {
        let input = RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let out =
                    paint_waveform_canvas(ui, &ds, wf, PlotTheme::Dark, &WaveChrome::default());
                *canvas_rect = out.canvas_rect;
            });
        });
    };

    // Click inside the plot to give it keyboard focus, then move pointer outside it.
    run(&mut wf, &mut canvas_rect, vec![]);
    let inside = canvas_rect.center();
    let outside = Pos2::new(2.0, 2.0);
    run(
        &mut wf,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(inside),
            Event::PointerButton {
                pos: inside,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: inside,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    run(
        &mut wf,
        &mut canvas_rect,
        vec![Event::PointerMoved(outside)],
    );

    // Select pane 2 via '2', zoom X in via '=', pan right via ']', toggle grid via 'G'.
    run(
        &mut wf,
        &mut canvas_rect,
        vec![
            key_event(Key::Num2, Modifiers::NONE),
            key_event(Key::Equals, Modifiers::NONE),
            key_event(Key::CloseBracket, Modifiers::NONE),
            key_event(Key::G, Modifiers::NONE),
        ],
    );
    assert_eq!(wf.active_pane_idx, Some(1));
    assert!(wf.x_range.is_some());
    assert!(!wf.show_grid);

    // Enable cursors, set range, zoom between cursors with 'Z'.
    wf.cursors_enabled = true;
    wf.cursor_a = 0.001;
    wf.cursor_b = 0.004;
    run(
        &mut wf,
        &mut canvas_rect,
        vec![key_event(Key::Z, Modifiers::NONE)],
    );
    assert_eq!(wf.x_range, Some((0.001, 0.004)));

    // Toggle horizontal Y cursors with 'H', render 1 frame to seed values, then nudge up.
    run(
        &mut wf,
        &mut canvas_rect,
        vec![key_event(Key::H, Modifiers::NONE)],
    );
    assert!(wf.extras.y_cursors.is_some());
    run(&mut wf, &mut canvas_rect, vec![]);
    let before_y = wf.extras.y_cursors.map(|c| c.a);
    run(
        &mut wf,
        &mut canvas_rect,
        vec![key_event(Key::ArrowUp, Modifiers::NONE)],
    );
    let after_y = wf.extras.y_cursors.map(|c| c.a);
    assert_ne!(
        before_y, after_y,
        "ArrowUp should nudge horizontal cursor A"
    );

    // Alt+ArrowUp moves active pane's last trace from pane 1 to pane 0, and Ctrl+Z undoes it.
    run(
        &mut wf,
        &mut canvas_rect,
        vec![key_event(Key::ArrowUp, Modifiers::ALT)],
    );
    assert_eq!(wf.panes[0].traces.len(), 3);
    assert_eq!(wf.panes[1].traces.len(), 0);
    assert!(wf.undo());
    assert_eq!(wf.panes[0].traces.len(), 2);
    assert_eq!(wf.panes[1].traces.len(), 1);
    Ok(())
}

#[test]
fn solo_and_visibility_toggle_with_undo() -> TestResult {
    let ds = load_rc()?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);
    wf.panes = vec![WaveformPaneConfig::with_traces(vec![
        WaveformTraceConfig::new("v(in)"),
        WaveformTraceConfig::new("v(out)"),
        WaveformTraceConfig::new("i(v1)"),
    ])];

    assert!(wf.solo_trace(0, 1));
    assert!(!wf.panes[0].traces[0].visible);
    assert!(wf.panes[0].traces[1].visible);
    assert!(!wf.panes[0].traces[2].visible);

    // Calling solo again on the already-soloed trace restores all traces.
    assert!(wf.solo_trace(0, 1));
    assert!(wf.panes[0].traces.iter().all(|t| t.visible));

    // Toggle individual trace visibility and undo.
    assert!(wf.toggle_trace_visibility(0, 0));
    assert!(!wf.panes[0].traces[0].visible);
    assert!(wf.undo());
    assert!(wf.panes[0].traces[0].visible);
    Ok(())
}

#[test]
fn weighted_pane_heights_layout_proportionally_and_persist() -> TestResult {
    let ds = load_rc()?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);
    let mut p0 = WaveformPaneConfig::with_traces(vec![WaveformTraceConfig::new("v(in)")]);
    p0.height_weight = 3.0;
    let mut p1 = WaveformPaneConfig::with_traces(vec![WaveformTraceConfig::new("v(out)")]);
    p1.height_weight = 1.0;
    wf.panes = vec![p0, p1];

    let spec =
        build_active_plot_spec(&ds, &wf, 1000, 600, PlotTheme::Dark).ok_or("missing plot spec")?;
    let layout = build_multi_plot_layout(&ds, 0, &spec)?;
    let ratio = layout.panes[0].rect.h / layout.panes[1].rect.h;
    assert!(
        (ratio - 3.0).abs() < 0.05,
        "expected ~3:1 height ratio, got {ratio}"
    );

    let view = WaveformView::capture(&wf);
    let json = serde_json::to_string(&view)?;
    let back: WaveformView = serde_json::from_str(&json)?;
    assert!((back.panes[0].height_weight - 3.0).abs() < 1e-4);

    wf.reset_pane_heights();
    assert!((wf.panes[0].height_weight - 1.0).abs() < 1e-4);
    assert!(wf.undo());
    assert!((wf.panes[0].height_weight - 3.0).abs() < 1e-4);
    Ok(())
}

#[test]
fn overview_strip_edge_resize_and_window_pan_are_undoable() -> TestResult {
    let ds = load_rc()?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);
    let plot = &ds.plots[0];
    let xs = plot.x_values().ok_or("missing x values")?;
    let x_min = *xs.first().ok_or("empty x")?;
    let x_max = *xs.last().ok_or("empty x")?;
    let initial = (
        x_min + (x_max - x_min) * 0.25,
        x_min + (x_max - x_min) * 0.75,
    );
    wf.x_range = Some(initial);

    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 120.0));
    let mut strip_rect = Rect::NOTHING;

    let run = |wf: &mut WaveformUiState, strip_rect: &mut Rect, events: Vec<Event>| {
        let input = RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let before = ui.available_rect_before_wrap();
                show_overview_strip(wf, ui, &WaveChrome::default(), &mut NoControls, &ds);
                *strip_rect = Rect::from_min_size(before.min, Vec2::new(before.width(), 34.0));
            });
        });
    };

    run(&mut wf, &mut strip_rect, vec![]);
    let left_handle_x = strip_rect.left() + strip_rect.width() * 0.25;
    let mid_y = strip_rect.center().y;
    let drag_to_x = strip_rect.left() + strip_rect.width() * 0.40;

    run(
        &mut wf,
        &mut strip_rect,
        vec![
            Event::PointerMoved(Pos2::new(left_handle_x, mid_y)),
            Event::PointerButton {
                pos: Pos2::new(left_handle_x, mid_y),
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    run(
        &mut wf,
        &mut strip_rect,
        vec![Event::PointerMoved(Pos2::new(drag_to_x, mid_y))],
    );
    run(
        &mut wf,
        &mut strip_rect,
        vec![Event::PointerButton {
            pos: Pos2::new(drag_to_x, mid_y),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );

    let (new_lo, new_hi) = wf.x_range.ok_or("missing x_range")?;
    assert!(
        new_lo > initial.0,
        "left edge drag should narrow from the left"
    );
    assert!(
        (new_hi - initial.1).abs() < 1e-9,
        "right edge should stay fixed"
    );
    assert!(wf.undo());
    let (restored_lo, _) = wf.x_range.ok_or("missing restored x_range")?;
    assert!((restored_lo - initial.0).abs() < 1e-9);
    Ok(())
}
