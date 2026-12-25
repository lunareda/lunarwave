// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal::layout`.

use ferrosignal::layout::*;
use ferrosignal::model::{Complex64, Signal, SignalKind};
use ferrosignal::spec::{PlotTheme, TraceSpec};
use ferrosignal::*;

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
