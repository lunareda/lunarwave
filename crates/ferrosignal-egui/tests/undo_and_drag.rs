// SPDX-License-Identifier: GPL-3.0-or-later
//! Unified undo/redo (`Ctrl+Z` / `Ctrl+Shift+Z`), trace drag-and-drop between panes and from the
//! signal browser, and text-scaled legend chip hitboxes.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::PathBuf;

use egui::{Event, FontId, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, TextStyle, Vec2};
use ferrosignal::{PlotTheme, WaveformDataset, build_multi_plot_layout};
use ferrosignal_egui::analysis::signals::show_signal_browser;
use ferrosignal_egui::analysis::{NoteAnchor, PlotNote};
use ferrosignal_egui::interact::keys::place_note;
use ferrosignal_egui::menus::chrome::ControlSink;
use ferrosignal_egui::paint::paint_waveform_canvas;
use ferrosignal_egui::spec::build_active_plot_spec;
use ferrosignal_egui::{WaveChrome, WaveformPaneConfig, WaveformTraceConfig, WaveformUiState};
use ferrosignal_raw::parse_raw_bytes;

type TestResult = Result<(), Box<dyn Error>>;

fn load_rc() -> Result<WaveformDataset, Box<dyn Error>> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/raw/rc_tran_binary.raw");
    Ok(parse_raw_bytes(&std::fs::read(path)?)?)
}

#[derive(Default)]
struct CaptureSink {
    rects: BTreeMap<String, Rect>,
}

impl ControlSink for CaptureSink {
    fn register(&mut self, _id: &str) {}

    fn register_rect(&mut self, id: &str, rect: Rect) {
        self.rects.insert(id.to_owned(), rect);
    }
}

#[test]
fn unified_undo_redo_covers_traces_panes_zoom_and_notes() -> TestResult {
    let ds = load_rc()?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);
    assert!(!wf.can_undo(), "initial load should not create undo steps");

    let initial_traces = wf.total_trace_count();
    assert!(initial_traces > 0);

    // 1. Add a trace in a new pane -> undo -> redo.
    wf.add_pane_for("v(out)");
    assert_eq!(wf.panes.len(), 2);
    assert!(wf.can_undo());
    assert!(wf.undo());
    assert_eq!(wf.panes.len(), 1);
    assert!(wf.can_redo());
    assert!(wf.redo());
    assert_eq!(wf.panes.len(), 2);

    // 2. Gesture-coalesced zoom bursts within 0.45s count as one undo step.
    wf.push_gesture_snapshot(1.0);
    wf.x_range = Some((0.0, 0.005));
    wf.push_gesture_snapshot(1.1);
    wf.x_range = Some((0.0, 0.002));
    assert!(wf.undo());
    assert_eq!(wf.x_range, None);
    assert!(wf.redo());
    assert_eq!(wf.x_range, Some((0.0, 0.002)));

    // 3. Place a note -> undo removes it -> redo restores it.
    wf.analysis.note_draft = "Peak".to_owned();
    place_note(&mut wf, 0, 0, 1e-3, 1.0);
    assert_eq!(
        wf.analysis.notes,
        vec![PlotNote {
            text: "Peak".to_owned(),
            anchor: NoteAnchor::Point {
                pane: 0,
                x: 1e-3,
                y: 1.0
            },
            arrow: true
        }]
    );
    assert!(wf.undo());
    assert!(wf.analysis.notes.is_empty());

    // 4. A brand-new edit clears the redo stack.
    wf.add_empty_pane();
    assert!(!wf.can_redo());
    Ok(())
}

#[test]
fn move_copy_and_new_pane_trace_operations() -> TestResult {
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

    // Move v(out) from pane 0 to pane 1 -> single undo restores both panes.
    assert!(wf.move_trace(0, 1, 1, None));
    assert_eq!(wf.panes[0].traces.len(), 1);
    assert_eq!(wf.panes[1].traces.len(), 2);
    assert_eq!(wf.panes[1].traces[1].expr, "v(out)");
    assert!(wf.undo());
    assert_eq!(wf.panes[0].traces.len(), 2);
    assert_eq!(wf.panes[1].traces.len(), 1);

    // Copy v(in) into pane 1.
    assert!(wf.copy_trace(0, 0, 1, Some(0)));
    assert_eq!(wf.panes[0].traces.len(), 2);
    assert_eq!(wf.panes[1].traces.len(), 2);
    assert_eq!(wf.panes[1].traces[0].expr, "v(in)");
    assert!(wf.undo());
    assert_eq!(wf.panes[1].traces.len(), 1);

    // Reorder within pane 0.
    assert!(wf.move_trace(0, 0, 0, Some(2)));
    assert_eq!(wf.panes[0].traces[0].expr, "v(out)");
    assert_eq!(wf.panes[0].traces[1].expr, "v(in)");
    assert!(wf.undo());
    assert_eq!(wf.panes[0].traces[0].expr, "v(in)");

    // Split trace out into a new pane at index 1.
    assert!(wf.move_trace_to_new_pane(0, 1, 1, false));
    assert_eq!(wf.panes.len(), 3);
    assert_eq!(wf.panes[1].traces[0].expr, "v(out)");
    assert!(wf.undo());
    assert_eq!(wf.panes.len(), 2);
    Ok(())
}

#[test]
fn drag_legend_chip_between_panes_and_from_browser_via_egui_frames() -> TestResult {
    let ds = load_rc()?;
    let plot = &ds.plots[0];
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
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 680.0));
    let mut sink = CaptureSink::default();
    let mut canvas_rect = Rect::NOTHING;

    let run_frame = |wf: &mut WaveformUiState,
                     sink: &mut CaptureSink,
                     canvas_rect: &mut Rect,
                     events: Vec<Event>| {
        let input = RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::SidePanel::left("signals").show(ctx, |ui| {
                show_signal_browser(wf, ui, plot, &WaveChrome::default(), sink, 640.0);
            });
            egui::CentralPanel::default().show(ctx, |ui| {
                let out =
                    paint_waveform_canvas(ui, &ds, wf, PlotTheme::Dark, &WaveChrome::default());
                *canvas_rect = out.canvas_rect;
            });
        });
    };

    // Frame 1: measure layout and rects.
    run_frame(&mut wf, &mut sink, &mut canvas_rect, vec![]);

    // Compute exact chip center of v(out) (rightmost chip in pane 0) from layout geometry.
    let spec = build_active_plot_spec(
        &ds,
        &wf,
        canvas_rect.width().round() as u32,
        canvas_rect.height().round() as u32,
        PlotTheme::Dark,
    )
    .ok_or("missing plot spec")?;
    let layout = build_multi_plot_layout(&ds, 0, &spec)?;
    let p0 = layout.panes[0].rect;
    let p1 = layout.panes[1].rect;
    let chip_pos = Pos2::new(
        canvas_rect.left() + p0.right() - 28.0,
        canvas_rect.top() + p0.y + 14.0,
    );
    let drop_pane1 = Pos2::new(
        canvas_rect.left() + p1.x + p1.w * 0.5,
        canvas_rect.top() + p1.y + p1.h * 0.5,
    );

    // Drag legend chip from pane 0 into pane 1.
    run_frame(
        &mut wf,
        &mut sink,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(chip_pos),
            Event::PointerButton {
                pos: chip_pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    run_frame(
        &mut wf,
        &mut sink,
        &mut canvas_rect,
        vec![Event::PointerMoved(drop_pane1)],
    );
    run_frame(
        &mut wf,
        &mut sink,
        &mut canvas_rect,
        vec![Event::PointerButton {
            pos: drop_pane1,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );

    assert_eq!(wf.panes[0].traces.len(), 1, "trace moved out of pane 0");
    assert_eq!(wf.panes[1].traces.len(), 2, "trace dropped into pane 1");
    assert_eq!(wf.panes[1].traces[1].expr, "v(out)");

    // Ctrl+Z over the plot undoes the drag-and-drop move; Ctrl+Shift+Z redoes it.
    run_frame(
        &mut wf,
        &mut sink,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(drop_pane1),
            Event::Key {
                key: Key::Z,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            },
        ],
    );
    assert_eq!(wf.panes[0].traces.len(), 2);
    assert_eq!(wf.panes[1].traces.len(), 1);

    run_frame(
        &mut wf,
        &mut sink,
        &mut canvas_rect,
        vec![Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
        }],
    );
    assert_eq!(wf.panes[0].traces.len(), 1);
    assert_eq!(wf.panes[1].traces.len(), 2);

    // Drag a signal row from the signal browser onto pane 0.
    let sig_rect = sink
        .rects
        .get("waveform.sig.v(in)")
        .copied()
        .ok_or("missing browser rect")?;
    let sig_start = sig_rect.center();
    let drop_pane0 = Pos2::new(
        canvas_rect.left() + p0.x + p0.w * 0.5,
        canvas_rect.top() + p0.y + p0.h * 0.5,
    );
    run_frame(
        &mut wf,
        &mut sink,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(sig_start),
            Event::PointerButton {
                pos: sig_start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    run_frame(
        &mut wf,
        &mut sink,
        &mut canvas_rect,
        vec![Event::PointerMoved(drop_pane0)],
    );
    run_frame(
        &mut wf,
        &mut sink,
        &mut canvas_rect,
        vec![Event::PointerButton {
            pos: drop_pane0,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert_eq!(wf.panes[0].traces.len(), 2);
    Ok(())
}

#[test]
fn legend_chip_hitboxes_scale_with_text_size() -> TestResult {
    let ds = load_rc()?;
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(&ds, 1);
    wf.panes = vec![WaveformPaneConfig::with_traces(vec![
        WaveformTraceConfig::new("v(out)"),
    ])];

    let ctx = egui::Context::default();
    ctx.style_mut(|s| {
        s.text_styles
            .insert(TextStyle::Small, FontId::monospace(22.0));
    });
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 500.0));
    let mut canvas_rect = Rect::NOTHING;
    let run_frame = |wf: &mut WaveformUiState, canvas_rect: &mut Rect, events: Vec<Event>| {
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

    run_frame(&mut wf, &mut canvas_rect, vec![]);
    let spec = build_active_plot_spec(
        &ds,
        &wf,
        canvas_rect.width().round() as u32,
        canvas_rect.height().round() as u32,
        PlotTheme::Dark,
    )
    .ok_or("missing plot spec")?;
    let layout = build_multi_plot_layout(&ds, 0, &spec)?;
    let p0 = layout.panes[0].rect;

    // At 22pt font, the chip height is 28pt (extending ~20px below the old hardcoded 16px box).
    let scaled_chip_bottom_hit = Pos2::new(
        canvas_rect.left() + p0.right() - 24.0,
        canvas_rect.top() + p0.y + 28.0,
    );
    run_frame(
        &mut wf,
        &mut canvas_rect,
        vec![
            Event::PointerMoved(scaled_chip_bottom_hit),
            Event::PointerButton {
                pos: scaled_chip_bottom_hit,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: scaled_chip_bottom_hit,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert!(
        wf.cursors_enabled && wf.cursor_a_trace.as_deref() == Some("v(out)"),
        "clicking scaled legend chip should attach cursor A"
    );
    Ok(())
}
