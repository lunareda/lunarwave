// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal::render`.

use ferrosignal::model::{Complex64, ScaleMode, Signal, SignalKind};
use ferrosignal::render::*;
use ferrosignal::*;

fn sample_tran_plot() -> Plot {
    let xs: Vec<f64> = (0..=100).map(|i| (i as f64) * 1e-4).collect();
    let ys: Vec<f64> = xs
        .iter()
        .map(|&t| 3.3 * (1.0 - (-t / 2e-3).exp()))
        .collect();
    Plot {
        title: "RC <Step> & Test".to_owned(),
        plot_name: "Transient Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, xs),
            Signal::new_real("v(out)", SignalKind::Voltage, ys),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    }
}

#[test]
fn renders_valid_escaped_svg_and_png_for_transient_and_bode() {
    let plot = sample_tran_plot();
    let spec_res = PlotSpec::from_signals(&plot, &["v(out)"], 640, 320);
    assert!(spec_res.is_ok());
    if let Ok(mut spec) = spec_res {
        spec.cursors = Some((2e-3, 6e-3));

        let svg_res = render_plot_svg(&plot, &spec);
        assert!(svg_res.is_ok());
        if let Ok(svg) = svg_res {
            assert!(svg.starts_with("<svg"));
            assert!(svg.contains("&lt;Step&gt; &amp; Test"));
            assert!(svg.contains("<polyline"));
            assert!(svg.contains("</svg>"));
        }

        let png_res = render_plot_png(&plot, &spec);
        assert!(png_res.is_ok());
        if let Ok(png) = png_res {
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(png.len() > 1000);
        }
    }

    let bode_plot = Plot {
        title: "Filter".to_owned(),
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
                    Complex64::new(0.001, -0.03),
                ],
            ),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    let bode_spec_res = PlotSpec::from_signals(&bode_plot, &[], 640, 420);
    assert!(bode_spec_res.is_ok());
    if let Ok(bode_spec) = bode_spec_res {
        let bode_png_res = render_plot_png(&bode_plot, &bode_spec);
        assert!(bode_png_res.is_ok());
        if let Ok(bode_png) = bode_png_res {
            assert!(bode_png.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
    }

    let overlay_spec = PlotSpec {
        width: 640,
        height: 360,
        x_scale: None,
        x_range: None,
        x_tick_step: None,
        panes: vec![ferrosignal::spec::PaneSpec::bode_overlay(
            Some("Overlay".to_owned()),
            &[("v(out)", None)],
        )],
        notes: Vec::new(),
        y_cursors: None,
        labels_inside: false,
        cursors: None,
        theme: ferrosignal::spec::PlotTheme::HighContrastDark,
        show_grid: true,
        show_minor_grid: true,
        show_legend: true,
    };
    let overlay_svg = render_plot_svg(&bode_plot, &overlay_spec);
    assert!(overlay_svg.is_ok());
    if let Ok(overlay_svg) = overlay_svg {
        assert!(overlay_svg.contains("stroke-dasharray=\"6 4\""));
        assert!(overlay_svg.contains("text-anchor=\"start\""));
    }
    let overlay_png = render_plot_png(&bode_plot, &overlay_spec);
    assert!(overlay_png.is_ok());
    if let Ok(overlay_png) = overlay_png {
        assert!(overlay_png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    // Many traces trigger explicit `+N more` legend overflow indicator.
    let mut many_signals = vec![Signal::new_real(
        "time",
        SignalKind::Time,
        vec![0.0, 1e-3, 2e-3],
    )];
    let mut trace_specs = Vec::new();
    for i in 0..20 {
        let name = format!("v(net_{i:02})");
        many_signals.push(Signal::new_real(
            name.clone(),
            SignalKind::Voltage,
            vec![0.0, (i as f64) * 0.1, (i as f64) * 0.2],
        ));
        trace_specs.push(ferrosignal::spec::TraceSpec::real(name));
    }
    let many_plot = Plot {
        title: "** sch_path: top.sch".to_owned(),
        plot_name: "Transient Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: many_signals,
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    let many_spec = PlotSpec {
        width: 480,
        height: 260,
        x_scale: None,
        x_range: None,
        x_tick_step: None,
        panes: vec![ferrosignal::spec::PaneSpec::new(trace_specs)],
        notes: Vec::new(),
        y_cursors: None,
        labels_inside: false,
        cursors: None,
        theme: ferrosignal::spec::PlotTheme::Dark,
        show_grid: true,
        show_minor_grid: false,
        show_legend: true,
    };
    let many_svg = render_plot_svg(&many_plot, &many_spec);
    assert!(many_svg.is_ok());
    if let Ok(svg_text) = many_svg {
        assert!(svg_text.contains("more</text>"), "got:\n{svg_text}");
    }
    let many_png = render_plot_png(&many_plot, &many_spec);
    assert!(many_png.is_ok());
    if let Ok(png_bytes) = many_png {
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
