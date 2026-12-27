// SPDX-License-Identifier: GPL-3.0-or-later
//! Phase 2 keyboard navigation, solo/visibility toggles, weighted pane heights, and overview
//! strip edge-resize handles.

use std::error::Error;
use std::path::PathBuf;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use lunarwave::{PlotTheme, WaveformDataset, build_multi_plot_layout};
use lunarwave_egui::menus::chrome::NoControls;
use lunarwave_egui::paint::overview::show_overview_strip;
use lunarwave_egui::paint::paint_waveform_canvas;
use lunarwave_egui::spec::build_active_plot_spec;
use lunarwave_egui::{
    WaveChrome, WaveformPaneConfig, WaveformTraceConfig, WaveformUiState, WaveformView,
};
use lunarwave_raw::parse_raw_bytes;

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

#[test]
fn space_drag_pans_x_and_y_freely_and_horizontal_scroll_does_not_zoom() -> TestResult {
    let ds = load_rc()?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);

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

    run(&mut wf, &mut canvas_rect, vec![]);
    let start = canvas_rect.center();
    let end = start + Vec2::new(80.0, -40.0);

    // Space + primary drag pans both X and autoscaled Y freely right from fit view.
    run(
        &mut wf,
        &mut canvas_rect,
        vec![
            key_event(Key::Space, Modifiers::NONE),
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    run(&mut wf, &mut canvas_rect, vec![Event::PointerMoved(end)]);
    run(
        &mut wf,
        &mut canvas_rect,
        vec![
            Event::PointerButton {
                pos: end,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
            Event::Key {
                key: Key::Space,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    let (pan_lo, pan_hi) = wf.x_range.ok_or("Space+drag should pan X from fit view")?;
    assert!(
        pan_lo < 0.0,
        "dragging right from fit view should pan past 0 without snapping back: {pan_lo}"
    );
    assert!(
        wf.panes[0].y_range.is_some(),
        "Space+drag vertically should unlock and pan Y immediately"
    );

    // A mostly-horizontal trackpad swipe with slight vertical wobble must pan X, not zoom X.
    let span_before = pan_hi - pan_lo;
    run(
        &mut wf,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(start),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(40.0, 5.0),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    let (after_lo, after_hi) = wf.x_range.ok_or("missing x_range after scroll")?;
    let span_after = after_hi - after_lo;
    assert!(
        ((span_after - span_before) / span_before).abs() < 1e-6,
        "horizontal swipe should not zoom X: before={span_before}, after={span_after}"
    );
    assert!(
        after_lo < pan_lo,
        "positive horizontal scroll should pan X left"
    );

    // Right-drag (PointerButton::Secondary) also pans X and Y freely without opening a menu.
    wf.reset_all_zoom();
    run(&mut wf, &mut canvas_rect, vec![]);
    run(
        &mut wf,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Secondary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    run(&mut wf, &mut canvas_rect, vec![Event::PointerMoved(end)]);
    run(
        &mut wf,
        &mut canvas_rect,
        vec![Event::PointerButton {
            pos: end,
            button: PointerButton::Secondary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );
    let (rpan_lo, _) = wf.x_range.ok_or("Right-drag should pan X from fit view")?;
    assert!(rpan_lo < 0.0, "right-drag should pan past 0: {rpan_lo}");
    assert!(
        wf.panes[0].y_range.is_some(),
        "right-drag vertically should unlock and pan Y"
    );
    Ok(())
}

#[test]
fn shift_and_the_wheel_zoom_y_and_leave_x_alone() -> TestResult {
    let ds = load_rc()?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);

    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0));
    let mut canvas_rect = Rect::NOTHING;
    let run = |wf: &mut WaveformUiState, canvas_rect: &mut Rect, events: Vec<Event>| {
        let input = RawInput {
            screen_rect: Some(screen),
            modifiers: Modifiers::SHIFT,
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

    run(&mut wf, &mut canvas_rect, vec![]);
    let x_range = wf.x_range;
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: Vec2::new(0.0, 1.0),
        modifiers: Modifiers::SHIFT,
    };
    let center = canvas_rect.center();
    run(
        &mut wf,
        &mut canvas_rect,
        vec![Event::PointerMoved(center), wheel],
    );
    for _ in 0..5 {
        run(&mut wf, &mut canvas_rect, vec![]);
    }
    assert!(wf.panes[0].y_range.is_some(), "Shift and the wheel zoom Y");
    assert_eq!(wf.x_range, x_range, "Shift and the wheel leave X alone");
    Ok(())
}

#[test]
fn shift_plus_zooms_x_and_enabling_cursors_while_zoomed_stays_in_view() -> TestResult {
    let ds = load_rc()?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);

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

    run(&mut wf, &mut canvas_rect, vec![]);
    let center = canvas_rect.center();

    // Typing '+' on a standard keyboard arrives as Shift + Key::Plus and must zoom X, not Y.
    run(
        &mut wf,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(center),
            key_event(Key::Plus, Modifiers::SHIFT),
        ],
    );
    assert!(wf.x_range.is_some(), "Shift+Plus must zoom X");
    assert!(wf.panes[0].y_range.is_none(), "Shift+Plus must not zoom Y");

    // Zoom into a narrow window and enable cursors with 'C': both must spawn inside the view.
    wf.x_range = Some((0.0005, 0.0010));
    wf.cursors_enabled = false;
    run(
        &mut wf,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(center),
            key_event(Key::C, Modifiers::NONE),
        ],
    );
    assert!(wf.cursors_enabled);
    assert!(
        wf.cursor_a >= 0.0005 && wf.cursor_a <= 0.0010,
        "cursor A should spawn inside visible X range, got {}",
        wf.cursor_a
    );
    assert!(
        wf.cursor_b >= 0.0005 && wf.cursor_b <= 0.0010,
        "cursor B should spawn inside visible X range, got {}",
        wf.cursor_b
    );
    Ok(())
}

#[test]
fn signal_browser_enter_toggles_highlighted_signal() -> TestResult {
    let ds = load_rc()?;
    let plot = &ds.plots[0];
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);
    wf.panes.clear();
    wf.extras.focus_signal_filter = true;

    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 400.0));
    let mut run = |events: Vec<Event>| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    lunarwave_egui::analysis::signals::show_signal_browser(
                        &mut wf,
                        ui,
                        plot,
                        &WaveChrome::default(),
                        &mut NoControls,
                        360.0,
                    );
                });
            },
        );
    };

    run(vec![]);
    run(vec![key_event(Key::Enter, Modifiers::NONE)]);
    assert_eq!(
        wf.total_trace_count(),
        1,
        "Enter on focused signal filter should toggle the highlighted signal"
    );
    Ok(())
}

#[test]
fn clicking_legend_chip_and_pressing_delete_removes_trace_with_undo() -> TestResult {
    let ds = load_rc()?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);
    assert!(wf.panes[0].traces.len() >= 2);
    let initial_count = wf.panes[0].traces.len();

    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0));
    let mut canvas_rect = Rect::NOTHING;

    let run = |wf: &mut WaveformUiState, canvas_rect: &mut Rect, events: Vec<Event>| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let out =
                        paint_waveform_canvas(ui, &ds, wf, PlotTheme::Dark, &WaveChrome::default());
                    *canvas_rect = out.canvas_rect;
                });
            },
        );
    };

    run(&mut wf, &mut canvas_rect, vec![]);
    // Select trace 0 directly (mirrors clicking its legend chip) and press Delete -> removes it.
    wf.extras.selected_trace = Some((0, 0));
    let center = canvas_rect.center();
    run(
        &mut wf,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(center),
            key_event(Key::Delete, Modifiers::NONE),
        ],
    );
    assert_eq!(wf.panes[0].traces.len(), initial_count - 1);
    assert_eq!(wf.extras.selected_trace, None);

    // Undo restores the removed trace.
    assert!(wf.undo());
    assert_eq!(wf.panes[0].traces.len(), initial_count);

    // Backspace also removes a selected legend trace (macOS Delete key sends Backspace).
    wf.extras.selected_trace = Some((0, 0));
    run(
        &mut wf,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(center),
            key_event(Key::Backspace, Modifiers::NONE),
        ],
    );
    assert_eq!(wf.panes[0].traces.len(), initial_count - 1);
    Ok(())
}
