// SPDX-License-Identifier: GPL-3.0-or-later
//! A design's saved waveform view: the panes and traces, cursors, saved measurements, notes and
//! spectrum settings. It is kept per design in the app's settings (not in the design file), keyed by
//! the design's path, and comes back the next time that design's results open.

use std::collections::BTreeMap;

use ferrosignal::{LineStyle, PaneMode, Plot, PlotColor};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::analysis::{CursorSnap, MeasureRow, PlotNote, SpectrumSettings};
use crate::state::{WaveformPaneConfig, WaveformTraceConfig, WaveformUiState};

/// How many designs keep a saved view.
pub const MAX_SAVED_VIEWS: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTrace {
    pub expr: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub color: Option<PlotColor>,
    #[serde(default = "default_width")]
    pub line_width: f32,
    #[serde(default)]
    pub line_style: LineStyle,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bus: Vec<String>,
}

const fn default_width() -> f32 {
    1.5
}

const fn default_true() -> bool {
    true
}

const fn default_weight() -> f32 {
    1.0
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedPane {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub traces: Vec<SavedTrace>,
    #[serde(default)]
    pub mode: PaneMode,
    #[serde(default = "default_weight")]
    pub height_weight: f32,
}

/// One design's view. Every field reads on its own, so a damaged part costs only that part.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct WaveformView {
    pub panes: Vec<SavedPane>,
    pub cursors: Option<(f64, f64)>,
    pub show_grid: bool,
    pub show_minor_grid: bool,
    pub show_legend: bool,
    #[serde(default)]
    pub auto_line_styles: bool,
    #[serde(default)]
    pub thick_traces: bool,
    #[serde(default)]
    pub large_targets: bool,
    pub measurements: Vec<MeasureRow>,
    pub notes: Vec<PlotNote>,
    pub spectrum: Option<SpectrumSettings>,
    pub snap: Option<CursorSnap>,
    /// Horizontal cursors: the pane and the two values.
    pub y_cursors: Option<(usize, f64, f64)>,
}

impl<'de> Deserialize<'de> for WaveformView {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(Self::from_value(&value).unwrap_or_default())
    }
}

fn list<T: for<'de> Deserialize<'de>>(value: Option<&Value>) -> Vec<T> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect()
}

impl WaveformView {
    /// Capture the view of `wf`.
    #[must_use]
    pub fn capture(wf: &WaveformUiState) -> Self {
        Self {
            panes: wf
                .panes
                .iter()
                .map(|p| SavedPane {
                    title: p.title.clone(),
                    traces: p
                        .traces
                        .iter()
                        .map(|t| SavedTrace {
                            expr: t.expr.clone(),
                            label: t.label.clone(),
                            color: t.color,
                            line_width: t.line_width,
                            line_style: t.line_style,
                            visible: t.visible,
                            bus: t.bus.clone(),
                        })
                        .collect(),
                    mode: p.mode.clone(),
                    height_weight: p.height_weight,
                })
                .collect(),
            cursors: wf.cursors_enabled.then_some((wf.cursor_a, wf.cursor_b)),
            show_grid: wf.show_grid,
            show_minor_grid: wf.show_minor_grid,
            show_legend: wf.show_legend,
            auto_line_styles: wf.auto_line_styles,
            thick_traces: wf.thick_traces,
            large_targets: wf.large_targets,
            measurements: wf.analysis.measurements.clone(),
            notes: wf.analysis.notes.clone(),
            spectrum: Some(wf.analysis.spectrum.clone()),
            snap: Some(wf.analysis.snap),
            y_cursors: wf
                .extras
                .y_cursors
                .filter(|c| c.a.is_finite() && c.b.is_finite())
                .map(|c| (c.ui_pane, c.a, c.b)),
        }
    }

    /// Read a saved view, keeping every part that still reads.
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let flag =
            |key: &str, default: bool| obj.get(key).and_then(Value::as_bool).unwrap_or(default);
        Some(Self {
            panes: list(obj.get("panes")),
            cursors: obj
                .get("cursors")
                .and_then(|v| serde_json::from_value::<(f64, f64)>(v.clone()).ok())
                .filter(|(a, b)| a.is_finite() && b.is_finite()),
            show_grid: flag("show_grid", true),
            show_minor_grid: flag("show_minor_grid", false),
            show_legend: flag("show_legend", true),
            auto_line_styles: flag("auto_line_styles", false),
            thick_traces: flag("thick_traces", false),
            large_targets: flag("large_targets", false),
            measurements: list(obj.get("measurements")),
            notes: list(obj.get("notes")),
            spectrum: obj
                .get("spectrum")
                .and_then(|v| serde_json::from_value(v.clone()).ok()),
            snap: obj
                .get("snap")
                .and_then(|v| serde_json::from_value(v.clone()).ok()),
            y_cursors: obj
                .get("y_cursors")
                .and_then(|v| serde_json::from_value::<(usize, f64, f64)>(v.clone()).ok())
                .filter(|(_, a, b)| a.is_finite() && b.is_finite()),
        })
    }

    /// Read a map of saved views; a damaged entry costs that entry only.
    #[must_use]
    pub fn map_from_value(value: Option<&Value>) -> BTreeMap<String, Self> {
        value
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), Self::from_value(v)?)))
            .collect()
    }

    /// Put this view back. Traces that the new results no longer have are left out, and the view
    /// is ignored when none of its traces exist.
    pub fn apply(&self, wf: &mut WaveformUiState, plot: &Plot) {
        let panes: Vec<WaveformPaneConfig> = self
            .panes
            .iter()
            .filter_map(|p| {
                let traces: Vec<WaveformTraceConfig> = p
                    .traces
                    .iter()
                    .map(|t| {
                        let mut cfg = WaveformTraceConfig::new(t.expr.clone());
                        cfg.bus.clone_from(&t.bus);
                        cfg.label.clone_from(&t.label);
                        cfg.color = t.color;
                        cfg.line_width = t.line_width.clamp(0.5, 6.0);
                        cfg.line_style = t.line_style;
                        cfg.visible = t.visible;
                        cfg
                    })
                    .filter(|cfg| cfg.resolves(plot))
                    .collect();
                (!traces.is_empty()).then(|| {
                    let mut pane = WaveformPaneConfig {
                        title: p.title.clone(),
                        traces,
                        mode: p.mode.clone(),
                        height_weight: if p.height_weight.is_finite() {
                            p.height_weight.clamp(0.2, 8.0)
                        } else {
                            1.0
                        },
                        ..WaveformPaneConfig::default()
                    };
                    pane.split_buses_outside_lanes();
                    pane
                })
            })
            .collect();
        if panes.is_empty() {
            return;
        }
        wf.panes = panes;
        if let Some((a, b)) = self.cursors {
            wf.cursors_enabled = true;
            wf.cursor_a = a;
            wf.cursor_b = b;
        }
        wf.show_grid = self.show_grid;
        wf.show_minor_grid = self.show_minor_grid;
        wf.show_legend = self.show_legend;
        wf.auto_line_styles = self.auto_line_styles;
        wf.thick_traces = self.thick_traces;
        wf.large_targets = self.large_targets;
        wf.analysis.measurements.clone_from(&self.measurements);
        wf.analysis.rows_generation = wf.analysis.rows_generation.wrapping_add(1);
        wf.analysis.notes.clone_from(&self.notes);
        if let Some(spectrum) = &self.spectrum {
            wf.analysis.spectrum = spectrum.clone();
        }
        if let Some(snap) = self.snap {
            wf.analysis.snap = snap;
        }
        wf.extras.y_cursors = self
            .y_cursors
            .filter(|(pane, _, _)| *pane < wf.panes.len())
            .map(|(ui_pane, a, b)| crate::state::overlays::YCursors { ui_pane, a, b });
    }
}

/// Restore the design's view once, then keep its saved copy current.
pub fn sync_saved_view(
    views: &mut BTreeMap<String, WaveformView>,
    path: Option<&str>,
    wf: &mut WaveformUiState,
    plot: Option<&Plot>,
) {
    let (Some(path), Some(plot)) = (path, plot) else {
        return;
    };
    if !wf.analysis.view_restored {
        wf.analysis.view_restored = true;
        if let Some(view) = views.get(path) {
            view.apply(wf, plot);
        }
        return;
    }
    let view = WaveformView::capture(wf);
    if views.get(path) != Some(&view) {
        if !views.contains_key(path)
            && views.len() >= MAX_SAVED_VIEWS
            && let Some(first) = views.keys().next().cloned()
        {
            views.remove(&first);
        }
        views.insert(path.to_owned(), view);
    }
}
