// SPDX-License-Identifier: GPL-3.0-or-later
//! A waveform view saved before the viewer moved into its own crate still loads.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ferrowave::{LineStyle, PaneMode};
use ferrowave_egui::view::WaveformView;

/// Written by FerroSchem's settings before the split (the shape of `main` at bdf105a).
const SAVED_BEFORE_SPLIT: &str = r#"{
  "panes": [
    {
      "title": "Output",
      "traces": [
        {"expr": "v(out)", "label": "Vout", "color": null, "line_width": 2.0,
         "line_style": "dashed", "visible": true},
        {"expr": "v(in)", "visible": false}
      ],
      "mode": {"kind": "analog"}
    },
    {"traces": [{"expr": "i(v1)"}]}
  ],
  "cursors": [1.0e-6, 2.5e-6],
  "show_grid": true,
  "show_minor_grid": false,
  "show_legend": true,
  "measurements": [],
  "notes": [],
  "y_cursors": [0, 0.5, 1.2]
}"#;

#[test]
fn view_saved_before_the_split_loads() {
    let view: WaveformView = serde_json::from_str(SAVED_BEFORE_SPLIT).unwrap();
    assert_eq!(view.panes.len(), 2);
    let out = &view.panes[0];
    assert_eq!(out.title.as_deref(), Some("Output"));
    assert_eq!(out.mode, PaneMode::default());
    assert_eq!(out.traces[0].expr, "v(out)");
    assert_eq!(out.traces[0].label.as_deref(), Some("Vout"));
    assert_eq!(out.traces[0].line_style, LineStyle::Dashed);
    assert!((out.traces[0].line_width - 2.0).abs() < f32::EPSILON);
    assert!(!out.traces[1].visible);
    // Missing fields take their defaults.
    assert!((view.panes[1].traces[0].line_width - 1.5).abs() < f32::EPSILON);
    assert!(view.panes[1].traces[0].visible);
    assert_eq!(view.cursors, Some((1.0e-6, 2.5e-6)));
    assert!(view.show_grid && view.show_legend && !view.show_minor_grid);
    assert_eq!(view.y_cursors, Some((0, 0.5, 1.2)));

    // And it writes back to the same view.
    let again: WaveformView = serde_json::from_str(&serde_json::to_string(&view).unwrap()).unwrap();
    assert_eq!(again, view);
}
