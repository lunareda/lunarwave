// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for M10A multi-plot / multi-corner waveform layout,
//! adaptive X-grid overlay, multi-grid cursors, and SVG/PNG rendering.

use std::error::Error;

use ferrosignal::{
    Complex64, LineStyle, PaneSpec, Plot, PlotColor, PlotSpec, PlotTheme, ScaleMode, Signal,
    SignalKind, TraceSpec, WaveformDataset, build_multi_plot_layout, evaluate_multi_plot_cursors,
    render_multi_plot_png, render_multi_plot_svg,
};

fn make_tran_corner(corner: &str, xs: Vec<f64>, ys: Vec<f64>) -> Plot {
    Plot {
        title: "Corner Step".to_owned(),
        plot_name: "Transient Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, xs),
            Signal::new_real("v(out)", SignalKind::Voltage, ys),
        ],
        corner: Some(corner.to_owned()),
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    }
}

fn make_ac_corner(corner: &str, freqs: Vec<f64>, vals: Vec<Complex64>) -> Plot {
    Plot {
        title: "RC Filter".to_owned(),
        plot_name: "AC Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Log10,
        signals: vec![
            Signal::new_complex(
                "frequency",
                SignalKind::Frequency,
                freqs.into_iter().map(|f| Complex64::new(f, 0.0)).collect(),
            ),
            Signal::new_complex("v(out)", SignalKind::Voltage, vals),
        ],
        corner: Some(corner.to_owned()),
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    }
}

#[test]
fn multi_plot_layout_overlays_adaptive_x_grids_and_renders_svg_png() -> Result<(), Box<dyn Error>> {
    // Two corners with different adaptive sample counts and shifted start/stop times.
    let tt = make_tran_corner("tt", vec![0.0, 1e-3, 2e-3, 5e-3], vec![0.0, 1.8, 2.9, 3.3]);
    let ff = make_tran_corner(
        "ff",
        vec![0.5e-3, 1.5e-3, 3.0e-3, 4.5e-3, 6.0e-3, 8.0e-3],
        vec![0.4, 2.4, 3.2, 3.3, 3.3, 3.3],
    );

    let mut dataset = WaveformDataset::new();
    dataset.push_plot(tt)?;
    dataset.push_plot(ff)?;

    let mut tr_tt = TraceSpec::real("v(out)").with_plot_index(0);
    tr_tt.label = Some("v(out) [tt]".to_owned());
    tr_tt.color = Some(PlotColor::rgb(86, 204, 242));

    let mut tr_ff = TraceSpec::real("v(out)").with_plot_index(1);
    tr_ff.label = Some("v(out) [ff]".to_owned());
    tr_ff.color = Some(PlotColor::rgb(242, 153, 74));
    tr_ff.line_style = LineStyle::Dashed;

    let spec = PlotSpec {
        width: 800,
        height: 420,
        x_scale: None,
        x_range: None,
        x_tick_step: None,
        panes: vec![PaneSpec::new(vec![tr_tt, tr_ff])],
        notes: Vec::new(),
        y_cursors: None,
        labels_inside: false,
        cursors: Some((1e-3, 6e-3)),
        theme: PlotTheme::Dark,
        show_grid: true,
        show_minor_grid: true,
        show_legend: true,
    };

    let layout = build_multi_plot_layout(&dataset, 0, &spec)?;
    assert!(
        layout.title.contains("[tt, ff]"),
        "expected corner tags in title, got `{}`",
        layout.title
    );
    // Union X-range spans from tt's 0.0 to ff's 8e-3.
    assert!(
        layout.x_min <= 0.0,
        "expected x_min <= 0, got {}",
        layout.x_min
    );
    assert!(
        layout.x_max >= 8e-3,
        "expected x_max >= 8e-3, got {}",
        layout.x_max
    );

    let pane = &layout.panes[0];
    assert_eq!(pane.polylines.len(), 2);
    let poly_tt = &pane.polylines[0];
    let poly_ff = &pane.polylines[1];
    assert_eq!(poly_tt.label, "v(out) [tt]");
    assert_eq!(poly_ff.label, "v(out) [ff]");
    assert_eq!(poly_ff.line_style, LineStyle::Dashed);

    // `tt` starts at x=0 and ends at 5ms; `ff` starts at x=0.5ms and ends at 8ms.
    let tt_min_x = poly_tt
        .points
        .iter()
        .map(|p| p.x)
        .fold(f32::INFINITY, f32::min);
    let tt_max_x = poly_tt
        .points
        .iter()
        .map(|p| p.x)
        .fold(f32::NEG_INFINITY, f32::max);
    let ff_min_x = poly_ff
        .points
        .iter()
        .map(|p| p.x)
        .fold(f32::INFINITY, f32::min);
    let ff_max_x = poly_ff
        .points
        .iter()
        .map(|p| p.x)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        tt_min_x < ff_min_x,
        "expected tt start px ({tt_min_x}) < ff start px ({ff_min_x})"
    );
    assert!(
        tt_max_x < ff_max_x,
        "expected tt end px ({tt_max_x}) < ff end px ({ff_max_x})"
    );

    let svg = render_multi_plot_svg(&dataset, 0, &spec)?;
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains("[tt, ff]"));
    assert!(svg.contains("v(out) [tt]"));
    assert!(svg.contains("v(out) [ff]"));
    assert!(svg.contains("</svg>"));

    let png = render_multi_plot_png(&dataset, 0, &spec)?;
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(png.len() > 1_000);
    Ok(())
}

#[test]
fn multi_corner_bode_overlay_projects_complex_plots_across_different_freq_grids()
-> Result<(), Box<dyn Error>> {
    let tt = make_ac_corner(
        "tt",
        vec![10.0, 1e3, 1e5],
        vec![
            Complex64::new(1.0, -0.01),
            Complex64::new(0.5, -0.5),
            Complex64::new(0.01, -0.1),
        ],
    );
    let ss = make_ac_corner(
        "ss",
        vec![20.0, 5e2, 2e4, 2e6],
        vec![
            Complex64::new(0.95, -0.05),
            Complex64::new(0.4, -0.45),
            Complex64::new(0.02, -0.15),
            Complex64::new(0.0005, -0.01),
        ],
    );

    let mut dataset = WaveformDataset::new();
    dataset.push_plot(tt)?;
    dataset.push_plot(ss)?;

    let mut mag_tt = TraceSpec::mag_db("v(out)").with_plot_index(0);
    mag_tt.label = Some("|v(out)| [tt]".to_owned());
    let mut ph_tt = TraceSpec::phase_deg_overlay("v(out)").with_plot_index(0);
    ph_tt.label = Some("∠v(out) [tt]".to_owned());

    let mut mag_ss = TraceSpec::mag_db("v(out)").with_plot_index(1);
    mag_ss.label = Some("|v(out)| [ss]".to_owned());
    mag_ss.line_style = LineStyle::Dashed;
    let mut ph_ss = TraceSpec::phase_deg_overlay("v(out)").with_plot_index(1);
    ph_ss.label = Some("∠v(out) [ss]".to_owned());
    ph_ss.line_style = LineStyle::Dotted;

    let mut pane = PaneSpec::new(vec![mag_tt, ph_tt, mag_ss, ph_ss]);
    pane.title = Some("Bode Corner Overlay".to_owned());
    pane.y_unit_override = Some("dB".to_owned());
    pane.right_y_unit_override = Some("deg".to_owned());

    let spec = PlotSpec {
        width: 800,
        height: 440,
        x_scale: None,
        x_range: None,
        x_tick_step: None,
        panes: vec![pane],
        notes: Vec::new(),
        y_cursors: None,
        labels_inside: false,
        cursors: None,
        theme: PlotTheme::HighContrastDark,
        show_grid: true,
        show_minor_grid: true,
        show_legend: true,
    };

    let layout = build_multi_plot_layout(&dataset, 0, &spec)?;
    assert_eq!(layout.x_scale, ScaleMode::Log10);
    assert!(layout.x_min <= 10.0);
    assert!(layout.x_max >= 2e6);
    assert!(layout.title.contains("[tt, ss]"));
    assert!(layout.panes[0].right_y.is_some());
    assert_eq!(layout.panes[0].polylines.len(), 4);

    let svg = render_multi_plot_svg(&dataset, 0, &spec)?;
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains("[tt, ss]"));
    assert!(svg.contains("text-anchor=\"start\""));

    let png = render_multi_plot_png(&dataset, 0, &spec)?;
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    Ok(())
}

#[test]
fn evaluate_multi_plot_cursors_interpolates_independently_per_x_grid() {
    let xs_tt = [0.0, 2e-3, 4e-3];
    let ys_tt = [0.0, 2.0, 4.0];

    let xs_ff = [0.5e-3, 1.5e-3, 3.5e-3, 6.0e-3];
    let ys_ff = [1.0, 3.0, 5.0, 5.0];

    // Inside both grids: A=1ms, B=3ms
    let readout = evaluate_multi_plot_cursors(
        &[
            ("v(out) [tt]", "V", &xs_tt, &ys_tt),
            ("v(out) [ff]", "V", &xs_ff, &ys_ff),
        ],
        1e-3,
        3e-3,
    );
    assert!((readout.delta_x - 2e-3).abs() < 1e-12);
    assert_eq!(
        readout.inv_delta_x.map(|v| (v - 500.0).abs() < 1e-6),
        Some(true)
    );
    assert_eq!(readout.traces.len(), 2);
    assert!((readout.traces[0].value_a.unwrap_or(0.0) - 1.0).abs() < 1e-12);
    assert!((readout.traces[0].value_b.unwrap_or(0.0) - 3.0).abs() < 1e-12);
    assert!((readout.traces[0].delta_y.unwrap_or(0.0) - 2.0).abs() < 1e-12);

    // At 1ms on ff: halfway between (0.5ms, 1.0) and (1.5ms, 3.0) => 2.0
    // At 3ms on ff: 75% between (1.5ms, 3.0) and (3.5ms, 5.0) => 4.5
    assert!((readout.traces[1].value_a.unwrap_or(0.0) - 2.0).abs() < 1e-12);
    assert!((readout.traces[1].value_b.unwrap_or(0.0) - 4.5).abs() < 1e-12);
    assert!((readout.traces[1].delta_y.unwrap_or(0.0) - 2.5).abs() < 1e-12);

    // Cursor B at 5ms is outside `tt` [0, 4ms] but inside `ff` [0.5ms, 6ms].
    let partial = evaluate_multi_plot_cursors(
        &[
            ("v(out) [tt]", "V", &xs_tt, &ys_tt),
            ("v(out) [ff]", "V", &xs_ff, &ys_ff),
        ],
        1e-3,
        5e-3,
    );
    assert!(partial.traces[0].value_a.is_some());
    assert!(partial.traces[0].value_b.is_none());
    assert!(partial.traces[0].delta_y.is_none());
    assert!(partial.traces[1].value_a.is_some());
    assert!(partial.traces[1].value_b.is_some());
    assert!(partial.traces[1].delta_y.is_some());
}

/// Runs of one analysis in one file (a sweep written by a loop) share a plot name and have no
/// corner. They used to read the same in pickers and legends; now each carries its run number,
/// and runs with a corner keep their label.
#[test]
fn repeated_runs_in_one_file_get_their_own_labels() -> Result<(), Box<dyn Error>> {
    let run = || {
        let mut p = make_tran_corner("tt", vec![0.0, 1.0], vec![0.0, 1.0]);
        p.corner = None;
        p
    };
    let mut ds = WaveformDataset::new();
    for _ in 0..3 {
        ds.push_plot(run())?;
    }
    ds.push_plot(make_tran_corner("ff", vec![0.0, 1.0], vec![0.0, 1.0]))?;
    let labels: Vec<String> = ds
        .plots
        .iter()
        .enumerate()
        .map(|(i, p)| p.display_label(i))
        .collect();
    assert_eq!(
        labels,
        [
            "Transient Analysis (run 1)",
            "Transient Analysis (run 2)",
            "Transient Analysis (run 3)",
            "ff",
        ]
    );
    let mut single = WaveformDataset::new();
    single.push_plot(run())?;
    assert_eq!(single.plots[0].plot_name, "Transient Analysis");
    Ok(())
}
