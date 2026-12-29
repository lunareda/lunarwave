// SPDX-License-Identifier: GPL-3.0-or-later
//! An X-Y pane used with the mouse: its own axis zooms, pans and fits, the pointer reads the curve,
//! and every corner on show has its curve.

use std::error::Error;

use egui::{Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, Shape, Vec2};
use lunarwave::{
    PaneMode, Plot, PlotTheme, ScaleMode, Signal, SignalKind, WaveformDataset,
    build_multi_plot_layout,
};
use lunarwave_egui::paint::paint_waveform_canvas;
use lunarwave_egui::spec::build_active_plot_spec;
use lunarwave_egui::{WaveChrome, WaveformPaneConfig, WaveformTraceConfig, WaveformUiState};

/// v(out) is twice v(in), which rises from 0 V to 1 V in 10 s; corner `ss` is 0.1 V lower.
fn corner(name: &str, lower: f64) -> Plot {
    let time: Vec<f64> = (0..=10).map(f64::from).collect();
    let input: Vec<f64> = time.iter().map(|t| t / 10.0).collect();
    let output = input.iter().map(|v| 2.0 * v - lower).collect();
    Plot {
        title: "tb".to_owned(),
        plot_name: "Transient Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, time),
            Signal::new_real("v(in)", SignalKind::Voltage, input),
            Signal::new_real("v(out)", SignalKind::Voltage, output),
        ],
        corner: Some(name.to_owned()),
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    }
}

/// Draw one frame and return the texts in it.
fn frame(
    ctx: &egui::Context,
    events: Vec<Event>,
    ds: &WaveformDataset,
    st: &mut WaveformUiState,
) -> Vec<String> {
    shapes(ctx, events, ds, st)
        .into_iter()
        .filter_map(|shape| match shape {
            Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

/// Draw one frame and return everything in it.
fn shapes(
    ctx: &egui::Context,
    events: Vec<Event>,
    ds: &WaveformDataset,
    st: &mut WaveformUiState,
) -> Vec<Shape> {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0))),
        events,
        ..RawInput::default()
    };
    let out = ctx.run(input, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                paint_waveform_canvas(ui, ds, st, PlotTheme::Dark, &WaveChrome::default());
            });
    });
    out.shapes.into_iter().map(|s| s.shape).collect()
}

#[test]
fn an_xy_pane_zooms_pans_reads_and_fits_its_own_axis() -> Result<(), Box<dyn Error>> {
    let ds = WaveformDataset {
        plots: vec![corner("tt", 0.0), corner("ss", 0.1)],
    };
    let mut st = WaveformUiState::default();
    st.reconcile_dataset(&ds, 1);
    st.panes = vec![WaveformPaneConfig::with_traces(vec![
        WaveformTraceConfig::new("v(out)"),
    ])];
    st.set_overlay_plots(&[0, 1], &ds)?;
    st.set_pane_mode(
        0,
        PaneMode::Xy {
            x_signal: "v(in)".to_owned(),
        },
    );
    let ctx = egui::Context::default();
    let layout = |st: &WaveformUiState| -> Result<_, Box<dyn Error>> {
        let spec = build_active_plot_spec(&ds, st, 1000, 600, PlotTheme::Dark).ok_or("no spec")?;
        Ok(build_multi_plot_layout(&ds, 0, &spec)?)
    };
    let whole = layout(&st)?;
    let pane = &whole.panes[0];
    // Each corner has its curve.
    let labels: Vec<&str> = pane.polylines.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, ["v(out) [tt] vs v(in)", "v(out) [ss] vs v(in)"]);

    // On the first curve at 5 s, the pointer reads 0.5 V, 1 V and the time.
    let mid = pane.polylines[0].points[5];
    let at = Pos2::new(mid.x, mid.y);
    frame(&ctx, vec![Event::PointerMoved(at)], &ds, &mut st);
    let texts = frame(&ctx, vec![Event::PointerMoved(at)], &ds, &mut st).join("\n");
    assert!(
        texts.contains("v(in) = 500mV\nv(out) [tt] = 1V\nat 5s"),
        "{texts}"
    );

    // The wheel zooms the axis of the pane around the pointer. The time stays as it is.
    let own = |st: &WaveformUiState| -> Result<(f64, f64), Box<dyn Error>> {
        let own = layout(st)?.panes[0].own_x.clone().ok_or("no own axis")?;
        Ok((own.min, own.max))
    };
    let full = own(&st)?;
    let wheel = || Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 60.0),
        modifiers: Modifiers::NONE,
    };
    for _ in 0..200 {
        frame(&ctx, vec![Event::PointerMoved(at), wheel()], &ds, &mut st);
    }
    let near = own(&st)?;
    assert!(near.1 - near.0 < 1e-6 * (full.1 - full.0), "{near:?}");
    assert!(near.0 < 0.5 && 0.5 < near.1, "{near:?}");
    assert_eq!(st.x_range, None);
    // Even this deep the curve runs through the place under the pointer.
    let deep = layout(&st)?;
    let hit = deep.panes[0]
        .nearest_on_curve(at.x, at.y, 2.0)
        .ok_or("the curve left the pointer")?;
    assert!((hit.point.vertical - 1.0).abs() < 1e-3, "{hit:?}");

    // A drag with the middle button pans it, and Fit shows everything again.
    st.reset_all_zoom();
    assert_eq!(own(&st)?, full);
    let ctx = egui::Context::default(); // Without what is left of the wheel's movement.
    frame(&ctx, Vec::new(), &ds, &mut st);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Middle,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let to = at + Vec2::new(100.0, 0.0);
    frame(&ctx, vec![Event::PointerMoved(at)], &ds, &mut st);
    frame(&ctx, vec![button(at, true)], &ds, &mut st);
    frame(&ctx, vec![Event::PointerMoved(to)], &ds, &mut st);
    frame(&ctx, vec![button(to, false)], &ds, &mut st);
    let panned = own(&st)?;
    assert!(panned.0 < full.0 && panned.1 < full.1, "{panned:?}");
    assert_eq!(st.x_range, None);
    assert!(st.undo());
    assert_eq!(own(&st)?, full);
    Ok(())
}

/// With two signals, the second corner has dashed lines. A thousand pulses in one view must not become a shape for
/// every dash, which made each frame slow.
#[test]
fn a_dashed_line_with_many_pulses_stays_quick() -> Result<(), Box<dyn Error>> {
    let pulses = |name: &str| {
        let time: Vec<f64> = (0..4000).map(f64::from).collect();
        let input: Vec<f64> = (0..4000).map(|i| f64::from(i / 2 % 2)).collect();
        let output = input.iter().map(|v| 1.0 - v).collect();
        let mut plot = corner(name, 0.0);
        plot.signals = vec![
            Signal::new_real("time", SignalKind::Time, time),
            Signal::new_real("v(in)", SignalKind::Voltage, input),
            Signal::new_real("v(out)", SignalKind::Voltage, output),
        ];
        plot
    };
    let ds = WaveformDataset {
        plots: vec![pulses("tt"), pulses("ss")],
    };
    let mut st = WaveformUiState::default();
    st.reconcile_dataset(&ds, 1);
    st.panes = vec![WaveformPaneConfig::with_traces(vec![
        WaveformTraceConfig::new("v(in)"),
        WaveformTraceConfig::new("v(out)"),
    ])];
    st.set_overlay_plots(&[0, 1], &ds)?;
    let drawn = shapes(&egui::Context::default(), Vec::new(), &ds, &mut st).len();
    assert!(drawn < 2000, "{drawn} shapes");
    Ok(())
}
