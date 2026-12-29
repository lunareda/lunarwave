// SPDX-License-Identifier: GPL-3.0-or-later
//! State model, theme/Bode options, zoom history, and pane/trace helpers for LunarWave.

mod default_traces;
pub mod dialog;
pub mod history;
pub mod options;
pub mod overlays;
pub mod phone;
pub mod saved_view;

use lunarwave::{
    LineStyle, PaneMode, Plot, PlotColor, ScaleMode, WaveformDataset, resolve_trace_signal,
};

use crate::menus::chrome::Placement;
use crate::state::dialog::AxisEditDialog;
pub use crate::state::history::ViewHistory;
pub use crate::state::options::{BodeDisplayMode, WaveformSideTab, WaveformThemeChoice};
pub use crate::state::overlays::WaveformExtras;

/// Per-trace display configuration inside a [`WaveformPaneConfig`].
#[derive(Debug, Clone, PartialEq)]
pub struct WaveformTraceConfig {
    pub expr: String,
    pub label: Option<String>,
    pub color: Option<PlotColor>,
    pub line_width: f32,
    pub line_style: LineStyle,
    pub visible: bool,
    /// In a pane of logic lanes: the one-bit signals of a bus, most significant first.
    pub bus: Vec<String>,
}

impl WaveformTraceConfig {
    /// Create a trace configuration for signal or expression `expr`.
    #[must_use]
    pub fn new(expr: impl Into<String>) -> Self {
        Self {
            expr: expr.into(),
            label: None,
            color: None,
            line_width: 1.6,
            line_style: LineStyle::Solid,
            visible: true,
            bus: Vec::new(),
        }
    }

    /// True when `plot` has this trace's signal, or every member of its bus.
    #[must_use]
    pub fn resolves(&self, plot: &Plot) -> bool {
        let found = |name: &str| {
            plot.digital_trace(name).is_some() || resolve_trace_signal(plot, name).is_ok()
        };
        if self.bus.is_empty() {
            found(&self.expr)
        } else {
            self.bus.iter().all(|name| found(name))
        }
    }

    /// Effective display name used in legends, tooltips, and menus.
    #[must_use]
    pub fn display_name(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.expr)
    }
}

/// One stacked vertical pane inside [`WaveformUiState`].
#[derive(Debug, Clone, PartialEq)]
pub struct WaveformPaneConfig {
    pub title: Option<String>,
    pub traces: Vec<WaveformTraceConfig>,
    pub y_range: Option<(f64, f64)>,
    pub y_scale: ScaleMode,
    pub y_tick_step: Option<f64>,
    pub right_y_range: Option<(f64, f64)>,
    pub right_y_tick_step: Option<f64>,
    pub bode_mode: BodeDisplayMode,
    /// Traces against X, an X-Y plot, or logic lanes.
    pub mode: PaneMode,
    /// The part of an X-Y pane's own horizontal axis on show; all of it when `None`.
    pub own_x_range: Option<(f64, f64)>,
    /// Relative vertical height share when multiple panes are stacked.
    pub height_weight: f32,
}

impl Default for WaveformPaneConfig {
    fn default() -> Self {
        Self {
            title: None,
            traces: Vec::new(),
            y_range: None,
            y_scale: ScaleMode::Linear,
            y_tick_step: None,
            right_y_range: None,
            right_y_tick_step: None,
            bode_mode: BodeDisplayMode::Overlay,
            mode: PaneMode::Analog,
            own_x_range: None,
            height_weight: 1.0,
        }
    }
}

impl WaveformPaneConfig {
    /// Construct a pane populated with `traces`.
    #[must_use]
    pub fn with_traces(traces: Vec<WaveformTraceConfig>) -> Self {
        Self {
            traces,
            ..Self::default()
        }
    }
}

/// Optional `(min, max)` axis bounds for one side of a pane.
pub type AxisRange = Option<(f64, f64)>;

/// Saved X/Y viewport ranges for Zoom Undo.
#[derive(Debug, Clone, PartialEq)]
pub struct ZoomSnapshot {
    pub x_range: AxisRange,
    pub pane_y_ranges: Vec<(AxisRange, AxisRange)>,
}

/// Per-tab interactive waveform viewer state.
#[derive(Debug, Clone)]
pub struct WaveformUiState {
    pub active_plot_idx: usize,
    pub panes: Vec<WaveformPaneConfig>,
    pub active_pane_idx: Option<usize>,
    pub x_range: Option<(f64, f64)>,
    pub x_scale_override: Option<ScaleMode>,
    pub x_tick_step: Option<f64>,
    pub zoom_history: Vec<ZoomSnapshot>,
    pub history: ViewHistory,
    pub show_grid: bool,
    pub show_minor_grid: bool,
    pub show_legend: bool,
    pub theme_choice: WaveformThemeChoice,
    /// Cycle Solid/Dashed/Dotted line styles across traces automatically for color-independent distinction.
    pub auto_line_styles: bool,
    /// Render thicker traces and digital lane edges for improved legibility.
    pub thick_traces: bool,
    /// Enlarge interactive targets (pills, chips, cursor/divider grab tolerances).
    pub large_targets: bool,
    pub cursors_enabled: bool,
    pub cursor_a: f64,
    pub cursor_b: f64,
    pub cursor_a_trace: Option<String>,
    pub cursor_b_trace: Option<String>,
    pub dragging_cursor: Option<&'static str>,
    pub box_zoom_start: Option<(usize, egui::Pos2)>,
    pub show_sidebar: bool,
    pub sidebar_user_overridden: bool,
    pub sidebar_tab: WaveformSideTab,
    pub signal_filter: String,
    pub op_filter: String,
    pub op_show_as_plot: bool,
    pub axis_dialog: Option<AxisEditDialog>,
    pub prefer_tab_probing: bool,
    pub unread_probes: usize,
    pub dataset_revision: Option<u64>,
    pub overlay_plot_indices: Vec<usize>,
    pub color_by_corner: bool,
    /// Snapping, saved measurements, notes, spectrum and the reference run.
    pub analysis: crate::analysis::WaveformAnalysis,
    /// Horizontal cursors, note edits, the picked sweep curve and live results.
    pub extras: WaveformExtras,
    /// The layout and touch state used on a phone.
    pub phone: crate::state::phone::WaveformPhone,
}

impl Default for WaveformUiState {
    fn default() -> Self {
        Self {
            active_plot_idx: 0,
            panes: Vec::new(),
            active_pane_idx: None,
            x_range: None,
            x_scale_override: None,
            x_tick_step: None,
            zoom_history: Vec::new(),
            history: ViewHistory::default(),
            show_grid: true,
            show_minor_grid: true,
            show_legend: true,
            theme_choice: WaveformThemeChoice::MatchApp,
            auto_line_styles: false,
            thick_traces: false,
            large_targets: false,
            cursors_enabled: false,
            cursor_a: 0.0,
            cursor_b: 0.0,
            cursor_a_trace: None,
            cursor_b_trace: None,
            dragging_cursor: None,
            box_zoom_start: None,
            show_sidebar: false,
            sidebar_user_overridden: false,
            sidebar_tab: WaveformSideTab::Signals,
            signal_filter: String::new(),
            op_filter: String::new(),
            op_show_as_plot: false,
            axis_dialog: None,
            prefer_tab_probing: false,
            unread_probes: 0,
            dataset_revision: None,
            overlay_plot_indices: Vec::new(),
            color_by_corner: false,
            analysis: crate::analysis::WaveformAnalysis::default(),
            extras: WaveformExtras::default(),
            phone: crate::state::phone::WaveformPhone::default(),
        }
    }
}

impl WaveformUiState {
    /// Adapt to the viewer moving from `previous` to `next`.
    pub fn enter_mode(&mut self, previous: impl Into<Placement>, next: impl Into<Placement>) {
        let (previous, next) = (previous.into(), next.into());
        if next.is_beside() {
            self.prefer_tab_probing = false;
        } else if next == Placement::FullPage {
            self.unread_probes = 0;
            self.prefer_tab_probing = false;
        } else if next == Placement::Closed && previous == Placement::FullPage {
            self.prefer_tab_probing = true;
        }

        self.apply_sidebar_default(next);
        self.box_zoom_start = None;
        self.dragging_cursor = None;
    }

    /// The side drawer starts open only in the full tab, until the user chooses.
    pub fn apply_sidebar_default(&mut self, mode: impl Into<Placement>) {
        if !self.sidebar_user_overridden {
            self.show_sidebar = mode.into() == Placement::FullPage;
        }
    }

    /// Push the current X/Y zoom ranges onto the bounded undo stack.
    pub fn push_zoom_snapshot(&mut self) {
        self.push_undo_snapshot();
    }

    /// Restore the most recent zoom snapshot; returns `true` if one was popped.
    pub fn undo_zoom(&mut self) -> bool {
        self.undo()
    }

    /// Reset X and all pane Y ranges back to autoscale fit (recording a zoom snapshot first).
    pub fn reset_all_zoom(&mut self) {
        let has_manual = self.x_range.is_some()
            || self.panes.iter().any(|p| {
                p.y_range.is_some() || p.right_y_range.is_some() || p.own_x_range.is_some()
            });
        if has_manual {
            self.push_zoom_snapshot();
        }
        self.x_range = None;
        for pane in &mut self.panes {
            pane.y_range = None;
            pane.right_y_range = None;
            pane.own_x_range = None;
        }
    }

    /// Resolve the ordered list of plot indices overlaid in LunarWave, starting
    /// with the active plot followed by any additional compatible overlay plots.
    #[must_use]
    pub fn effective_overlay_plots(&self, dataset: &WaveformDataset) -> Vec<usize> {
        if dataset.plots.is_empty() {
            return Vec::new();
        }
        let active_idx = self.active_plot_idx.min(dataset.plots.len() - 1);
        let compatible = dataset.compatible_plot_indices(active_idx);
        let mut out = vec![active_idx];
        for &idx in &self.overlay_plot_indices {
            if idx != active_idx && compatible.contains(&idx) && !out.contains(&idx) {
                out.push(idx);
            }
        }
        out
    }

    /// Toggle whether `plot_idx` participates in the multi-corner overlay strip.
    pub fn toggle_overlay_plot(&mut self, plot_idx: usize) {
        self.push_undo_snapshot();
        if let Some(pos) = self
            .overlay_plot_indices
            .iter()
            .position(|&i| i == plot_idx)
        {
            if plot_idx == self.active_plot_idx {
                if let Some(&replacement) =
                    self.overlay_plot_indices.iter().find(|&&i| i != plot_idx)
                {
                    self.overlay_plot_indices.remove(pos);
                    self.active_plot_idx = replacement;
                }
            } else {
                self.overlay_plot_indices.remove(pos);
            }
        } else {
            if !self.overlay_plot_indices.contains(&self.active_plot_idx) {
                self.overlay_plot_indices.push(self.active_plot_idx);
            }
            self.overlay_plot_indices.push(plot_idx);
        }
    }

    /// Switch the active plot index and prune incompatible overlays.
    pub fn select_plot(
        &mut self,
        plot_idx: usize,
        dataset: &WaveformDataset,
    ) -> Result<(), String> {
        if plot_idx >= dataset.plots.len() {
            return Err(format!(
                "plot index {plot_idx} out of range ({} plot(s) loaded)",
                dataset.plots.len()
            ));
        }
        self.active_plot_idx = plot_idx;
        let compatible = dataset.compatible_plot_indices(plot_idx);
        self.overlay_plot_indices
            .retain(|idx| compatible.contains(idx));
        if !self.overlay_plot_indices.is_empty() && !self.overlay_plot_indices.contains(&plot_idx) {
            self.overlay_plot_indices.insert(0, plot_idx);
        }
        if let Some(plot) = dataset.plots.get(plot_idx) {
            for pane in &mut self.panes {
                pane.traces.retain(|tr| tr.resolves(plot));
            }
            if self.panes.is_empty() || self.total_trace_count() == 0 {
                self.seed_default_traces(plot);
            }
            self.reset_cursors_to_plot(plot);
        }
        self.reset_all_zoom();
        self.clear_history();
        Ok(())
    }

    /// Replace the multi-corner overlay strip with an explicit set of compatible plot indices.
    pub fn set_overlay_plots(
        &mut self,
        indices: &[usize],
        dataset: &WaveformDataset,
    ) -> Result<(), String> {
        if dataset.plots.is_empty() {
            return Err("no simulation dataset loaded".to_owned());
        }
        let active_idx = self.active_plot_idx.min(dataset.plots.len() - 1);
        let compatible = dataset.compatible_plot_indices(active_idx);
        let mut next = vec![active_idx];
        for &idx in indices {
            if idx >= dataset.plots.len() {
                return Err(format!(
                    "overlay plot index {idx} out of range ({} plot(s) loaded)",
                    dataset.plots.len()
                ));
            }
            if !compatible.contains(&idx) {
                return Err(format!(
                    "plot {idx} has incompatible axis kind/domain for active plot {active_idx}"
                ));
            }
            if !next.contains(&idx) {
                next.push(idx);
            }
        }
        self.overlay_plot_indices = next;
        Ok(())
    }

    /// Reconcile panes, active plot index, and default cursors with `dataset`.
    pub fn reconcile_dataset(&mut self, dataset: &WaveformDataset, revision: u64) {
        if dataset.plots.is_empty() {
            self.panes.clear();
            self.active_pane_idx = None;
            self.active_plot_idx = 0;
            self.overlay_plot_indices.clear();
            self.dataset_revision = Some(revision);
            return;
        }
        if self.active_plot_idx >= dataset.plots.len() {
            self.active_plot_idx = dataset
                .plots
                .iter()
                .position(|p| p.point_count() > 1)
                .unwrap_or(0);
        }
        let Some(plot) = dataset.plots.get(self.active_plot_idx) else {
            return;
        };

        for pane in &mut self.panes {
            pane.traces.retain(|tr| tr.resolves(plot));
        }
        if self.active_pane_idx.is_some_and(|i| i >= self.panes.len()) {
            self.active_pane_idx = self.panes.len().checked_sub(1);
        }

        let compatible = dataset.compatible_plot_indices(self.active_plot_idx);
        self.overlay_plot_indices
            .retain(|idx| compatible.contains(idx));

        // What says most about the circuit can still be at rest in the first results.
        if self.dataset_revision != Some(revision)
            && !self.extras.live_seed.is_empty()
            && self.extras.live_seed == self.panes
        {
            self.seed_default_traces(plot);
        }
        if self.extras.live && self.dataset_revision.is_some() {
            // Results still arriving: keep the zoom, cursors and runs as they are.
            if self.panes.is_empty() || self.total_trace_count() == 0 {
                self.seed_default_traces(plot);
            }
            self.dataset_revision = Some(revision);
            return;
        }
        if self.dataset_revision != Some(revision) {
            self.analysis.rotate_runs(plot);
            if self.panes.is_empty() || self.total_trace_count() == 0 {
                self.seed_default_traces(plot);
            }
            let has_multi_corner = compatible.len() > 1
                && compatible
                    .iter()
                    .filter_map(|&idx| dataset.plots.get(idx))
                    .any(|p| p.corner.is_some());
            if has_multi_corner {
                self.overlay_plot_indices = compatible;
            }
            self.x_range = None;
            for pane in &mut self.panes {
                pane.y_range = None;
                pane.right_y_range = None;
                pane.own_x_range = None;
            }
            self.clear_history();
            self.op_show_as_plot = false;
            self.reset_cursors_to_plot(plot);
            self.dataset_revision = Some(revision);
        }
    }

    /// Start with the signals that say most about `plot`: up to three voltages, outputs first.
    pub fn seed_default_traces(&mut self, plot: &Plot) {
        let selected: Vec<WaveformTraceConfig> = default_traces::default_trace_names(plot)
            .into_iter()
            .map(WaveformTraceConfig::new)
            .collect();
        self.panes.clear();
        if !selected.is_empty() {
            self.panes.push(WaveformPaneConfig::with_traces(selected));
        }
        self.active_pane_idx = (!self.panes.is_empty()).then_some(0);
        self.seed_digital_lanes(plot);
        self.extras.live_seed.clear();
        if self.extras.live {
            self.extras.live_seed.clone_from(&self.panes);
        }
    }

    /// Position dual A/B cursors at 25% and 75% of `plot`'s X axis.
    pub fn reset_cursors_to_plot(&mut self, plot: &Plot) {
        let Some((lo, hi)) = plot_x_span(plot) else {
            return;
        };
        let effective_scale = self.x_scale_override.unwrap_or(plot.default_x_scale);
        self.place_cursors_in_span(lo, hi, effective_scale);
    }

    /// Enable dual A/B cursors, preserving their positions if already inside the visible X range
    /// and otherwise placing them at 25% and 75% of the visible view (falling back to full plot).
    pub fn enable_cursors(&mut self, plot: &Plot) {
        self.cursors_enabled = true;
        let effective_scale = self.x_scale_override.unwrap_or(plot.default_x_scale);
        let visible = self
            .x_range
            .filter(|(lo, hi)| lo.is_finite() && hi.is_finite() && hi > lo)
            .or_else(|| plot_x_span(plot));
        let Some((lo, hi)) = visible else {
            return;
        };
        let distinct = (self.cursor_a - self.cursor_b).abs() > 1e-18;
        let in_view = self.cursor_a.is_finite()
            && self.cursor_b.is_finite()
            && distinct
            && ((self.cursor_a >= lo && self.cursor_a <= hi)
                || (self.cursor_b >= lo && self.cursor_b <= hi));
        if !in_view {
            self.place_cursors_in_span(lo, hi, effective_scale);
        }
    }

    fn place_cursors_in_span(&mut self, lo: f64, hi: f64, scale: ScaleMode) {
        if scale == ScaleMode::Log10 && lo > 0.0 && hi > 0.0 {
            let l0 = lo.log10();
            let l1 = hi.log10();
            self.cursor_a = 10_f64.powf(l0 + 0.25 * (l1 - l0));
            self.cursor_b = 10_f64.powf(l0 + 0.75 * (l1 - l0));
        } else {
            self.cursor_a = lo + 0.25 * (hi - lo);
            self.cursor_b = lo + 0.75 * (hi - lo);
        }
    }

    /// Append a new empty pane, select it as active, and return its index.
    pub fn add_empty_pane(&mut self) -> usize {
        self.push_undo_snapshot();
        self.panes.push(WaveformPaneConfig::default());
        let idx = self.panes.len() - 1;
        self.active_pane_idx = Some(idx);
        idx
    }

    /// Mark pane `idx` as the active target pane if in bounds.
    pub fn select_pane(&mut self, idx: usize) {
        if idx < self.panes.len() {
            self.active_pane_idx = Some(idx);
        }
    }

    /// The one pane a phone shows, when it is laid out for a phone and has more than one.
    #[must_use]
    pub fn phone_solo_pane(&self) -> Option<usize> {
        (self.phone.on && self.panes.len() > 1)
            .then(|| self.target_pane_index())
            .flatten()
    }

    /// Return the currently selected pane index, or the last pane if any exist.
    #[must_use]
    pub fn target_pane_index(&self) -> Option<usize> {
        self.active_pane_idx
            .filter(|&i| i < self.panes.len())
            .or_else(|| self.panes.len().checked_sub(1))
    }

    /// Toggle `expr` in the active/last pane, populate an empty active pane first,
    /// or add it into a brand-new pane when `new_pane`.
    pub fn toggle_trace(&mut self, expr: &str, new_pane: bool) {
        self.toggle_trace_with_label(expr, None, new_pane);
    }

    /// Toggle `expr` with optional display `label` into the active/last or new pane.
    pub fn toggle_trace_with_label(&mut self, expr: &str, label: Option<&str>, new_pane: bool) {
        self.push_undo_snapshot();
        self.toggle_trace_with_label_inner(expr, label, new_pane);
    }

    fn toggle_trace_with_label_inner(&mut self, expr: &str, label: Option<&str>, new_pane: bool) {
        let make_trace = || {
            let mut tr = WaveformTraceConfig::new(expr);
            tr.label = label.map(str::to_owned);
            tr
        };
        if new_pane {
            self.panes
                .push(WaveformPaneConfig::with_traces(vec![make_trace()]));
            self.active_pane_idx = Some(self.panes.len() - 1);
            return;
        }
        if let Some(active_idx) = self.active_pane_idx
            && let Some(active_pane) = self.panes.get_mut(active_idx)
            && active_pane.traces.is_empty()
        {
            active_pane.traces.push(make_trace());
            return;
        }
        for pane in &mut self.panes {
            if let Some(pos) = pane
                .traces
                .iter()
                .position(|t| t.expr.eq_ignore_ascii_case(expr))
            {
                pane.traces.remove(pos);
                return;
            }
        }
        if let Some(target_idx) = self.target_pane_index()
            && let Some(target_pane) = self.panes.get_mut(target_idx)
        {
            target_pane.traces.push(make_trace());
        } else {
            self.panes
                .push(WaveformPaneConfig::with_traces(vec![make_trace()]));
            self.active_pane_idx = Some(0);
        }
    }

    /// Make sure `expr` can be looked at: add it like [`Self::toggle_trace_with_label`],
    /// but keep a trace that is already plotted, switch it on if the legend had it
    /// off, and make its pane the active one.
    pub fn add_trace_with_label(&mut self, expr: &str, label: Option<&str>, new_pane: bool) {
        let plotted = self
            .panes
            .iter()
            .position(|p| p.traces.iter().any(|t| t.expr.eq_ignore_ascii_case(expr)));
        match plotted {
            Some(idx) if !new_pane => {
                let already_visible = self
                    .panes
                    .get(idx)
                    .and_then(|pane| {
                        pane.traces
                            .iter()
                            .find(|t| t.expr.eq_ignore_ascii_case(expr))
                    })
                    .is_some_and(|t| t.visible);
                if !already_visible {
                    self.push_undo_snapshot();
                    if let Some(trace) = self.panes.get_mut(idx).and_then(|pane| {
                        pane.traces
                            .iter_mut()
                            .find(|t| t.expr.eq_ignore_ascii_case(expr))
                    }) {
                        trace.visible = true;
                    }
                }
                self.select_pane(idx);
            }
            _ => {
                self.push_undo_snapshot();
                self.toggle_trace_with_label_inner(expr, label, new_pane);
            }
        }
    }

    /// Check whether `expr` is currently plotted in any pane.
    #[must_use]
    pub fn contains_trace(&self, expr: &str) -> bool {
        self.panes
            .iter()
            .any(|p| p.traces.iter().any(|t| t.expr.eq_ignore_ascii_case(expr)))
    }

    /// Total number of configured traces across all panes.
    #[must_use]
    pub fn total_trace_count(&self) -> usize {
        self.panes.iter().map(|p| p.traces.len()).sum()
    }

    /// Add `expr` to its own dedicated stacked pane (even if plotted elsewhere).
    pub fn add_pane_for(&mut self, expr: &str) {
        self.push_undo_snapshot();
        self.panes.push(WaveformPaneConfig::with_traces(vec![
            WaveformTraceConfig::new(expr),
        ]));
        self.active_pane_idx = Some(self.panes.len() - 1);
    }

    /// Delete pane at `idx` safely while keeping `active_pane_idx` coherent.
    pub fn delete_pane(&mut self, idx: usize) {
        if idx < self.panes.len() {
            self.push_undo_snapshot();
            self.panes.remove(idx);
            self.active_pane_idx = if self.panes.is_empty() {
                None
            } else {
                match self.active_pane_idx {
                    Some(active) if active > idx => Some(active - 1),
                    Some(active) => Some(active.min(self.panes.len() - 1)),
                    None => None,
                }
            };
        }
    }

    /// Reorder pane `from` to index `to`, keeping `active_pane_idx` coherent.
    pub fn move_pane_to(&mut self, from: usize, to: usize) -> bool {
        if from >= self.panes.len() || to >= self.panes.len() || from == to {
            return false;
        }
        self.push_undo_snapshot();
        let pane = self.panes.remove(from);
        let dest = to.min(self.panes.len());
        self.panes.insert(dest, pane);
        if let Some(active) = self.active_pane_idx {
            self.active_pane_idx = Some(if active == from {
                dest
            } else if from < dest && active > from && active <= dest {
                active - 1
            } else if dest < from && active >= dest && active < from {
                active + 1
            } else {
                active
            });
        }
        true
    }

    /// Reset all stacked pane height weights back to equal proportions.
    pub fn reset_pane_heights(&mut self) {
        if self
            .panes
            .iter()
            .any(|p| (p.height_weight - 1.0).abs() > 1e-4)
        {
            self.push_undo_snapshot();
            for pane in &mut self.panes {
                pane.height_weight = 1.0;
            }
        }
    }
    pub fn move_pane(&mut self, idx: usize, delta: isize) {
        let Some(target) = idx.checked_add_signed(delta) else {
            return;
        };
        if idx < self.panes.len() && target < self.panes.len() && idx != target {
            self.push_undo_snapshot();
            self.panes.swap(idx, target);
            if self.active_pane_idx == Some(idx) {
                self.active_pane_idx = Some(target);
            } else if self.active_pane_idx == Some(target) {
                self.active_pane_idx = Some(idx);
            }
        }
    }

    /// Clear all traces inside pane `idx`, keeping the empty pane ready for new signals.
    pub fn clear_pane(&mut self, idx: usize) {
        if self.panes.get(idx).is_some_and(|p| {
            !p.traces.is_empty() || p.y_range.is_some() || p.right_y_range.is_some()
        }) {
            self.push_undo_snapshot();
        }
        if let Some(pane) = self.panes.get_mut(idx) {
            pane.traces.clear();
            pane.y_range = None;
            pane.right_y_range = None;
            pane.own_x_range = None;
            self.active_pane_idx = Some(idx);
        }
    }

    /// Remove trace `trace_idx` from pane `pane_idx`.
    pub fn remove_trace(&mut self, pane_idx: usize, trace_idx: usize) {
        if self
            .panes
            .get(pane_idx)
            .is_some_and(|p| trace_idx < p.traces.len())
        {
            self.push_undo_snapshot();
        }
        if let Some(pane) = self.panes.get_mut(pane_idx)
            && trace_idx < pane.traces.len()
        {
            pane.traces.remove(trace_idx);
        }
    }

    /// Enable cursors and attach cursor `"A"` or `"B"` to `expr`.
    pub fn attach_cursor(&mut self, cursor_label: &'static str, expr: &str) {
        self.push_undo_snapshot();
        self.cursors_enabled = true;
        if cursor_label == "A" {
            self.cursor_a_trace = Some(expr.to_owned());
        } else {
            self.cursor_b_trace = Some(expr.to_owned());
        }
    }
}

/// Parse a user-entered number with optional SPICE SI suffix (`f`, `p`, `n`, `u`, `m`, `k`, `meg`, `g`, `t`).
fn plot_x_span(plot: &Plot) -> Option<(f64, f64)> {
    let xs = plot.x_values()?;
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &x in &xs {
        if x.is_finite() {
            lo = lo.min(x);
            hi = hi.max(x);
        }
    }
    (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
}

#[must_use]
pub fn parse_si_number(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (num_part, scale) = if let Some(prefix) = lower.strip_suffix("meg") {
        (prefix, 1e6)
    } else if let Some(last) = lower.as_bytes().last().copied()
        && last.is_ascii_alphabetic()
    {
        let mult = match last {
            b'f' => 1e-15,
            b'p' => 1e-12,
            b'n' => 1e-9,
            b'u' => 1e-6,
            b'm' => 1e-3,
            b'k' => 1e3,
            b'g' => 1e9,
            b't' => 1e12,
            _ => return None,
        };
        (&lower[..lower.len() - 1], mult)
    } else {
        (lower.as_str(), 1.0)
    };
    let base: f64 = num_part.trim().parse().ok()?;
    let val = base * scale;
    val.is_finite().then_some(val)
}
