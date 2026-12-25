// SPDX-License-Identifier: GPL-3.0-or-later
//! Accessibility checks: WCAG contrast across themes, non-color trace differentiation,
//! saved-view persistence of accessibility toggles, and X/Z pattern rendering on logic lanes.

use std::error::Error;

use egui::RawInput;
use ferrosignal::model::digital::{DigitalChange, DigitalGroup, DigitalTrace, LogicWord};
use ferrosignal::{
    DigitalLevel, LineStyle, PaneMode, Plot, PlotTheme, Radix, ScaleMode, Signal, SignalKind,
    WaveformDataset, render_multi_plot_png, render_multi_plot_svg,
};
use ferrosignal_egui::paint::paint_waveform_canvas;
use ferrosignal_egui::spec::build_active_plot_spec;
use ferrosignal_egui::{
    WaveChrome, WaveformPaneConfig, WaveformThemeChoice, WaveformTraceConfig, WaveformUiState,
    WaveformView,
};

type TestResult = Result<(), Box<dyn Error>>;

const ALL_THEMES: [PlotTheme; 9] = [
    PlotTheme::Dark,
    PlotTheme::HighContrastDark,
    PlotTheme::HighContrastLight,
    PlotTheme::ColorblindDark,
    PlotTheme::ColorblindLight,
    PlotTheme::Light,
    PlotTheme::Paper,
    PlotTheme::Warm,
    PlotTheme::WarmLight,
];

#[test]
fn all_themes_meet_wcag_aa_contrast() {
    assert_eq!(WaveformThemeChoice::all().len(), 10);
    for theme in ALL_THEMES {
        let pal = theme.palette();
        assert!(
            pal.text.contrast_ratio(pal.background) >= 4.5,
            "{theme:?} text on background contrast too low: {}",
            pal.text.contrast_ratio(pal.background)
        );
        assert!(
            pal.text.contrast_ratio(pal.plot_bg) >= 4.5,
            "{theme:?} text on plot_bg contrast too low: {}",
            pal.text.contrast_ratio(pal.plot_bg)
        );
        assert!(
            pal.text_muted.contrast_ratio(pal.background) >= 4.5,
            "{theme:?} text_muted on background contrast too low: {}",
            pal.text_muted.contrast_ratio(pal.background)
        );
        assert!(
            pal.text_muted.contrast_ratio(pal.plot_bg) >= 4.5,
            "{theme:?} text_muted on plot_bg contrast too low: {}",
            pal.text_muted.contrast_ratio(pal.plot_bg)
        );

        let ink_a = pal.cursor_a.contrasting_text();
        let ink_b = pal.cursor_b.contrasting_text();
        assert!(
            pal.cursor_a.contrast_ratio(ink_a) >= 4.5,
            "{theme:?} cursor_a pill text contrast too low: {}",
            pal.cursor_a.contrast_ratio(ink_a)
        );
        assert!(
            pal.cursor_b.contrast_ratio(ink_b) >= 4.5,
            "{theme:?} cursor_b pill text contrast too low: {}",
            pal.cursor_b.contrast_ratio(ink_b)
        );
    }

    for theme in [
        PlotTheme::HighContrastDark,
        PlotTheme::HighContrastLight,
        PlotTheme::ColorblindDark,
        PlotTheme::ColorblindLight,
    ] {
        let pal = theme.palette();
        for (idx, color) in pal.trace_colors.iter().enumerate() {
            assert!(
                color.contrast_ratio(pal.plot_bg) >= 3.0,
                "{theme:?} trace color {idx} contrast too low on plot_bg: {}",
                color.contrast_ratio(pal.plot_bg)
            );
        }
        assert!(pal.cursor_a.contrast_ratio(pal.plot_bg) >= 3.0);
        assert!(pal.cursor_b.contrast_ratio(pal.plot_bg) >= 3.0);
    }
}

fn synthetic_analog_dataset() -> WaveformDataset {
    let time = vec![0.0, 1e-6, 2e-6, 3e-6, 4e-6];
    let plot = Plot {
        title: "A11y".to_owned(),
        plot_name: "Transient".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, time),
            Signal::new_real("v(n1)", SignalKind::Voltage, vec![0.0, 0.5, 1.0, 1.5, 2.0]),
            Signal::new_real("v(n2)", SignalKind::Voltage, vec![2.0, 1.5, 1.0, 0.5, 0.0]),
            Signal::new_real("v(n3)", SignalKind::Voltage, vec![0.2, 0.8, 1.2, 0.8, 0.2]),
            Signal::new_real("v(n4)", SignalKind::Voltage, vec![1.0, 1.0, 1.0, 1.0, 1.0]),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    WaveformDataset { plots: vec![plot] }
}

#[test]
fn auto_line_styles_thick_traces_and_saved_view_roundtrip() -> TestResult {
    let ds = synthetic_analog_dataset();
    let mut custom = WaveformTraceConfig::new("v(n4)");
    custom.line_style = LineStyle::Dashed;
    let mut wf = WaveformUiState {
        panes: vec![WaveformPaneConfig {
            title: Some("Main".to_owned()),
            traces: vec![
                WaveformTraceConfig::new("v(n1)"),
                WaveformTraceConfig::new("v(n2)"),
                WaveformTraceConfig::new("v(n3)"),
                custom,
            ],
            ..WaveformPaneConfig::default()
        }],
        auto_line_styles: true,
        thick_traces: true,
        large_targets: true,
        ..WaveformUiState::default()
    };

    let spec = build_active_plot_spec(&ds, &wf, 900, 500, PlotTheme::ColorblindDark)
        .ok_or("missing plot spec")?;
    let traces = &spec.panes[0].traces;
    assert_eq!(traces.len(), 4);
    assert_eq!(traces[0].line_style, LineStyle::Solid);
    assert_eq!(traces[1].line_style, LineStyle::Dashed);
    assert_eq!(traces[2].line_style, LineStyle::Dotted);
    assert_eq!(
        traces[3].line_style,
        LineStyle::Dashed,
        "explicit non-solid line style must be preserved"
    );
    assert!(
        traces[0].line_width > 2.2,
        "expected thick_traces to widen stroke width, got {}",
        traces[0].line_width
    );

    let view = WaveformView::capture(&wf);
    let json = serde_json::to_value(&view)?;
    let decoded = WaveformView::from_value(&json).ok_or("decode saved view")?;
    assert!(decoded.auto_line_styles);
    assert!(decoded.thick_traces);
    assert!(decoded.large_targets);

    let mut restored = WaveformUiState::default();
    decoded.apply(&mut restored, &ds.plots[0]);
    assert!(restored.auto_line_styles);
    assert!(restored.thick_traces);
    assert!(restored.large_targets);

    // Legacy JSON without accessibility toggles defaults all three to false.
    let legacy = serde_json::json!({
        "panes": [{"traces": [{"expr": "v(n1)"}]}],
        "show_grid": true,
        "show_minor_grid": false,
        "show_legend": true
    });
    let legacy_view = WaveformView::from_value(&legacy).ok_or("decode legacy view")?;
    assert!(!legacy_view.auto_line_styles);
    assert!(!legacy_view.thick_traces);
    assert!(!legacy_view.large_targets);
    wf.auto_line_styles = false;
    Ok(())
}

#[test]
fn digital_unknown_and_highz_render_badges_and_headless_canvas() -> TestResult {
    let time = vec![0.0, 10e-9, 20e-9, 30e-9, 40e-9];
    let sig_dig = DigitalTrace {
        name: "tb.bus".to_owned(),
        width: 1,
        changes: vec![
            DigitalChange {
                time: 0.0,
                value: LogicWord::bit(DigitalLevel::Low),
            },
            DigitalChange {
                time: 10e-9,
                value: LogicWord::bit(DigitalLevel::Unknown),
            },
            DigitalChange {
                time: 20e-9,
                value: LogicWord::bit(DigitalLevel::HighZ),
            },
            DigitalChange {
                time: 30e-9,
                value: LogicWord::bit(DigitalLevel::High),
            },
        ],
    };
    let plot = Plot {
        title: "Digital".to_owned(),
        plot_name: "Logic".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, time),
            Signal::new_real("v(clk)", SignalKind::Voltage, vec![0.0, 1.8, 0.0, 1.8, 0.0]),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: vec![DigitalGroup {
            name: "tb".to_owned(),
            scope: "tb".to_owned(),
            traces: vec![sig_dig],
        }],
    };
    let ds = WaveformDataset { plots: vec![plot] };
    let mut wf = WaveformUiState {
        panes: vec![WaveformPaneConfig {
            title: Some("Lanes".to_owned()),
            mode: PaneMode::Lanes { radix: Radix::Hex },
            traces: vec![WaveformTraceConfig::new("tb.bus")],
            ..WaveformPaneConfig::default()
        }],
        cursors_enabled: true,
        cursor_a: 10e-9,
        cursor_b: 25e-9,
        thick_traces: true,
        large_targets: true,
        ..WaveformUiState::default()
    };

    let spec = build_active_plot_spec(&ds, &wf, 960, 420, PlotTheme::HighContrastLight)
        .ok_or("missing lane spec")?;
    let svg = render_multi_plot_svg(&ds, 0, &spec)?;
    assert!(svg.contains(">X<"), "expected X badge in SVG lane output");
    assert!(svg.contains(">Z<"), "expected Z badge in SVG lane output");
    assert!(
        svg.contains("stroke-dasharray"),
        "expected pattern stroke-dasharray in SVG lane output"
    );

    let png = render_multi_plot_png(&ds, 0, &spec)?;
    assert!(png.len() > 128, "expected non-empty PNG output");

    let ctx = egui::Context::default();
    let input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(960.0, 420.0),
        )),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            paint_waveform_canvas(
                ui,
                &ds,
                &mut wf,
                PlotTheme::ColorblindLight,
                &WaveChrome::default(),
            );
        });
    });
    Ok(())
}
