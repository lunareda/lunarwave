// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `lunarwave::layout`.

use lunarwave::layout::*;
use lunarwave::model::{Complex64, Signal, SignalKind};
use lunarwave::spec::{PlotTheme, TraceSpec};
use lunarwave::*;

#[test]
fn from_signals_auto_splits_complex_ac_sweep_into_bode_panes() {
    let plot = Plot {
        title: "RC Filter".to_owned(),
        plot_name: "AC Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Log10,
        signals: vec![
            Signal::new_complex(
                "frequency",
                SignalKind::Frequency,
                vec![
                    Complex64::new(10.0, 0.0),
                    Complex64::new(1_000.0, 0.0),
                    Complex64::new(100_000.0, 0.0),
                ],
            ),
            Signal::new_complex(
                "v(out)",
                SignalKind::Voltage,
                vec![
                    Complex64::new(1.0, -0.01),
                    Complex64::new(0.5, -0.5),
                    Complex64::new(0.0001, -0.01),
                ],
            ),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };

    let spec = PlotSpec::from_signals(&plot, &[], 800, 480);
    assert!(spec.is_ok());
    if let Ok(spec) = spec {
        assert_eq!(spec.panes.len(), 2);
        let layout = build_plot_layout(&plot, &spec);
        assert!(layout.is_ok());
        if let Ok(layout) = layout {
            assert_eq!(layout.x_scale, ScaleMode::Log10);
            assert_eq!(layout.panes.len(), 2);
            assert_eq!(layout.panes[0].y_unit, "dB");
            assert_eq!(layout.panes[1].y_unit, "deg");
            assert!(layout.panes[0].rect.bottom() < layout.panes[1].rect.y);
        }
    }
}

#[test]
fn min_max_decimation_caps_vertices_and_preserves_spikes() {
    let n = 100_000;
    let mut xs = Vec::with_capacity(n);
    let mut ys = Vec::with_capacity(n);
    for i in 0..n {
        xs.push((i as f64) * 1e-6);
        ys.push(if i == 50_000 { 12.0 } else { 0.0 });
    }
    let plot = Plot {
        title: "Spike".to_owned(),
        plot_name: "Transient".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, xs),
            Signal::new_real("v(spike)", SignalKind::Voltage, ys),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    let spec = PlotSpec::from_signals(&plot, &["v(spike)"], 640, 360);
    assert!(spec.is_ok());
    if let Ok(spec) = spec {
        let layout = build_plot_layout(&plot, &spec);
        assert!(layout.is_ok());
        if let Ok(layout) = layout {
            let pts = &layout.panes[0].polylines[0].points;
            assert!(pts.len() <= 640 * 4);
            // The 12.0 spike must map near the top of the pane (y_min ~ -0.72, y_max ~ 12.72).
            let min_px_y = pts.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
            let pane = layout.panes[0].rect;
            assert!(min_px_y < pane.y + pane.h * 0.15);
        }
    }
}

#[test]
fn supports_bode_overlay_log_y_expressions_hidden_traces_and_single_point_dc() {
    let ac_plot = Plot {
        title: "Filter".to_owned(),
        plot_name: "AC".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Log10,
        signals: vec![
            Signal::new_complex(
                "frequency",
                SignalKind::Frequency,
                vec![
                    Complex64::new(10.0, 0.0),
                    Complex64::new(100.0, 0.0),
                    Complex64::new(1000.0, 0.0),
                ],
            ),
            Signal::new_complex(
                "v(out)",
                SignalKind::Voltage,
                vec![
                    Complex64::new(1.0, -0.01),
                    Complex64::new(0.7, -0.3),
                    Complex64::new(0.1, -0.5),
                ],
            ),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    let overlay = PaneSpec::bode_overlay(Some("Bode".to_owned()), &[("v(out)", None)]);
    let spec = PlotSpec {
        width: 800,
        height: 420,
        x_scale: None,
        x_range: None,
        x_tick_step: None,
        panes: vec![overlay],
        notes: Vec::new(),
        y_cursors: None,
        labels_inside: false,
        cursors: None,
        theme: PlotTheme::HighContrastDark,
        show_grid: true,
        show_minor_grid: true,
        show_legend: true,
    };
    let layout = build_plot_layout(&ac_plot, &spec);
    assert!(layout.is_ok());
    if let Ok(layout) = layout {
        assert_eq!(layout.panes.len(), 1);
        assert!(layout.panes[0].right_y.is_some());
        assert_eq!(layout.panes[0].polylines[1].line_style, LineStyle::Dashed);
        assert_eq!(layout.panes[0].polylines[1].y_axis, YAxisSide::Right);
        assert!(!layout.x_minor_ticks.is_empty());
    }

    let dc_plot = Plot {
        title: "OP".to_owned(),
        plot_name: "Operating Point".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("op", SignalKind::Generic, vec![0.0]),
            Signal::new_real("v(vdd)", SignalKind::Voltage, vec![3.3]),
            Signal::new_real("v(mid)", SignalKind::Voltage, vec![1.65]),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    let mut hidden = TraceSpec::real("v(vdd)");
    hidden.visible = false;
    let mut expr_pane = PaneSpec::new(vec![hidden, TraceSpec::real("v(vdd) - v(mid)")]);
    expr_pane.y_scale = ScaleMode::Log10;
    let dc_spec = PlotSpec {
        width: 640,
        height: 300,
        x_scale: None,
        x_range: None,
        x_tick_step: None,
        panes: vec![expr_pane],
        notes: Vec::new(),
        y_cursors: None,
        labels_inside: false,
        cursors: None,
        theme: PlotTheme::Dark,
        show_grid: true,
        show_minor_grid: true,
        show_legend: true,
    };
    let dc_layout = build_plot_layout(&dc_plot, &dc_spec);
    assert!(dc_layout.is_ok());
    if let Ok(dc_layout) = dc_layout {
        assert_eq!(dc_layout.panes[0].polylines.len(), 1);
        assert_eq!(dc_layout.panes[0].polylines[0].points.len(), 2);
        assert_eq!(dc_layout.panes[0].y_scale, ScaleMode::Log10);
    }
}

#[test]
fn clean_plot_title_strips_spice_comments_and_sch_path() {
    assert_eq!(
        clean_plot_title("** sch_path: rlc_bandpass.fsch"),
        "rlc_bandpass.fsch"
    );
    assert_eq!(
        clean_plot_title("** sch_path: /tmp/designs/rc_lowpass.sch"),
        "rc_lowpass.sch"
    );
    assert_eq!(clean_plot_title("* Transient Test"), "Transient Test");
}

#[test]
fn empty_pane_spec_builds_valid_empty_pane() {
    let plot = Plot {
        title: "** sch_path: rlc_bandpass.fsch".to_owned(),
        plot_name: "AC Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, vec![0.0, 1e-3, 2e-3]),
            Signal::new_real("v(out)", SignalKind::Voltage, vec![0.0, 1.0, 0.0]),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    let spec = PlotSpec {
        width: 640,
        height: 360,
        x_scale: None,
        x_range: None,
        x_tick_step: None,
        panes: vec![PaneSpec::new(Vec::new())],
        notes: Vec::new(),
        y_cursors: None,
        labels_inside: false,
        cursors: None,
        theme: PlotTheme::Dark,
        show_grid: true,
        show_minor_grid: true,
        show_legend: true,
    };
    let layout = build_plot_layout(&plot, &spec);
    assert!(layout.is_ok());
    if let Ok(layout) = layout {
        assert_eq!(layout.title, "rlc_bandpass.fsch — AC Analysis");
        assert_eq!(layout.panes.len(), 1);
        assert!(layout.panes[0].polylines.is_empty());
        assert!(!layout.panes[0].y_ticks.is_empty());
    }
}

#[test]
fn zoomed_lines_reach_the_sides_and_keep_their_slope() -> Result<(), WaveformError> {
    // A pulse as a simulator saves it: samples at the edges, hardly any where it is flat.
    let time = vec![14.10, 14.151, 14.152, 14.165, 14.20, 14.201, 14.25];
    let volts = vec![1.8, 1.8, 0.0, 0.0, 0.0, 1.8, 1.8];
    let plot = Plot {
        title: String::new(),
        plot_name: "Transient".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, time),
            Signal::new_real("v(in)", SignalKind::Voltage, volts),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    let mut spec = PlotSpec::from_signals(&plot, &["v(in)"], 1000, 400)?;
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;

    // Around the falling edge, and between two samples, where the view holds none.
    for (view, first, last) in [((14.143, 14.177), 1.8, 0.0), ((14.17, 14.19), 0.0, 0.0)] {
        spec.x_range = Some(view);
        let layout = build_plot_layout(&plot, &spec)?;
        let pane = &layout.panes[0];
        let pts = &pane.polylines[0].points;
        let y = |v: f64| {
            let up = (v - pane.y_min) / (pane.y_max - pane.y_min);
            pane.rect.bottom() - up as f32 * pane.rect.h
        };
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        assert!(near(a.x, pane.rect.x) && near(a.y, y(first)), "{a:?}");
        assert!(near(b.x, pane.rect.right()) && near(b.y, y(last)), "{b:?}");
        assert!(pane.y_min < 0.0 && pane.y_max > 0.0);
    }

    // The edge takes half of this view for 1.8 V, so 0.2 V of it take a ninth of that half.
    spec.x_range = Some((14.1505, 14.1525));
    spec.panes[0].y_range = Some((0.8, 1.0));
    let layout = build_plot_layout(&plot, &spec)?;
    let pane = &layout.panes[0];
    let inside: f32 = pane.polylines[0]
        .points
        .windows(2)
        .filter(|p| p[0].y != p[1].y)
        .map(|p| pane.rect.h * (p[1].x - p[0].x) / (p[1].y - p[0].y))
        .fold(0.0, f32::max);
    assert!(near(inside, pane.rect.w / 18.0), "{inside}");

    // A loop that turns round outside the view leaves no line along its side.
    let mut looped = plot;
    looped.signals = vec![
        Signal::new_real("v(in)", SignalKind::Voltage, vec![0.0, 2.0, 2.0, 0.0]),
        Signal::new_real("v(out)", SignalKind::Voltage, vec![0.0, 0.0, 1.8, 1.8]),
    ];
    let mut spec = PlotSpec::from_signals(&looped, &["v(out)"], 1000, 400)?;
    spec.x_range = Some((0.5, 1.5));
    let layout = build_plot_layout(&looped, &spec)?;
    let pane = &layout.panes[0];
    let visible = |x: f32| x >= pane.rect.x && x <= pane.rect.right();
    let upright = pane.polylines[0]
        .points
        .windows(2)
        .any(|p| p[0].x == p[1].x && visible(p[0].x));
    assert!(!upright, "{:?}", pane.polylines[0].points);
    Ok(())
}
