// SPDX-License-Identifier: GPL-3.0-or-later
//! Viewer state for the waveform extras: horizontal cursors, notes being moved or edited, the
//! picked curve of a sweep family, X-Y and logic lane panes, and results that are still arriving.

use lunarwave::{PaneMode, Plot, Radix};

use crate::state::{WaveformPaneConfig, WaveformTraceConfig, WaveformUiState};

/// Two horizontal cursors on one pane, at left-axis values. Values that are not finite are
/// placed at a third and two thirds of the pane's range when it is next drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct YCursors {
    pub ui_pane: usize,
    pub a: f64,
    pub b: f64,
}

/// Where a trace drag originated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceDragSource {
    Pane { pane_idx: usize, trace_idx: usize },
    Browser,
}

/// Active pointer drag of a waveform trace or signal-browser row.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceDrag {
    pub source: TraceDragSource,
    pub expr: String,
    pub label: String,
    pub digital: bool,
    pub start_pos: egui::Pos2,
    pub active: bool,
}

impl TraceDrag {
    /// Start an immediately active drag from the signal browser.
    #[must_use]
    pub fn from_browser(expr: &str, digital: bool, start_pos: egui::Pos2) -> Self {
        Self {
            source: TraceDragSource::Browser,
            expr: expr.to_owned(),
            label: expr.to_owned(),
            digital,
            start_pos,
            active: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WaveformExtras {
    pub y_cursors: Option<YCursors>,
    pub dragging_y_cursor: Option<&'static str>,
    /// A note being dragged, by its index in the notes list.
    pub dragging_note: Option<usize>,
    /// From the pointer to the dragged note's point when it was grabbed, so the note keeps its
    /// place under the pointer instead of jumping to it.
    pub note_grab_offset: egui::Vec2,
    /// A note whose text is being edited, with the text so far.
    pub editing_note: Option<(usize, String)>,
    /// A trace chip or signal row currently being dragged across panes.
    pub dragging_trace: Option<TraceDrag>,
    /// Active divider drag between two UI panes:
    /// `(top_ui_pane, bot_ui_pane, start_y, start_top_weight, start_bot_weight)`.
    pub resizing_divider: Option<(usize, usize, f32, f32, f32)>,
    /// Active pane header drag-to-reorder: `(ui_pane_idx, start_pos, active)`.
    pub dragging_pane: Option<(usize, egui::Pos2, bool)>,
    /// Request focus on the signal browser filter box on the next frame.
    pub focus_signal_filter: bool,
    /// Currently highlighted row index inside the filtered signal browser.
    pub signal_highlight: usize,
    /// Show the waveform keyboard & mouse shortcuts reference dialog.
    pub show_shortcuts_help: bool,
    /// The plot index of the sweep curve picked on the plot; the others are drawn faint.
    pub family_pick: Option<usize>,
    /// The results are still arriving: keep the zoom when they change.
    pub live: bool,
    /// The panes as they were filled from live results. Untouched, they are filled again as more arrives.
    pub(crate) live_seed: Vec<WaveformPaneConfig>,
    /// Layout pane latched at the start of a pointer pan drag so vertical panning stays steady.
    pub pan_pane: Option<usize>,
    /// Set when Escape cancels an in-progress box-zoom until the primary button is released.
    pub box_zoom_cancelled: bool,
    /// Legend trace chip currently focused/selected `(ui_pane_idx, trace_idx)` for Delete removal.
    pub selected_trace: Option<(usize, usize)>,
}

/// Most digital traces the first view of a dump shows.
const FIRST_VIEW_LANES: usize = 12;

fn is_lanes(pane: &WaveformPaneConfig) -> bool {
    matches!(pane.mode, PaneMode::Lanes { .. })
}

impl WaveformUiState {
    /// Show or hide the digital trace `name` read from a dump. It has no samples on the X axis,
    /// so it goes into a lanes pane: the active one when that is a lanes pane, else the first,
    /// else a new one; or into a new lanes pane when `new_pane`.
    pub fn toggle_digital_trace(&mut self, name: &str, new_pane: bool) {
        self.push_undo_snapshot();
        if !new_pane {
            for pane in &mut self.panes {
                if let Some(pos) = pane
                    .traces
                    .iter()
                    .position(|t| t.expr.eq_ignore_ascii_case(name))
                {
                    pane.traces.remove(pos);
                    return;
                }
            }
        }
        let target = if new_pane {
            None
        } else {
            self.active_pane_idx
                .filter(|&i| self.panes.get(i).is_some_and(is_lanes))
                .or_else(|| self.panes.iter().position(is_lanes))
        };
        if let Some(idx) = target
            && let Some(pane) = self.panes.get_mut(idx)
        {
            pane.traces.push(WaveformTraceConfig::new(name));
            self.active_pane_idx = Some(idx);
        } else {
            self.panes
                .push(lanes_pane(vec![WaveformTraceConfig::new(name)]));
            self.active_pane_idx = Some(self.panes.len() - 1);
        }
    }

    /// Add the first digital traces of a plot read from a dump in a lanes pane, below the
    /// analogue traces the first view already has.
    pub(crate) fn seed_digital_lanes(&mut self, plot: &Plot) {
        let traces: Vec<WaveformTraceConfig> = plot
            .digital_traces()
            .take(FIRST_VIEW_LANES)
            .map(|t| WaveformTraceConfig::new(t.name.clone()))
            .collect();
        if traces.is_empty() {
            return;
        }
        self.panes.push(lanes_pane(traces));
        if self.active_pane_idx.is_none() {
            self.active_pane_idx = Some(0);
        }
    }

    /// Turn the horizontal cursors on (on the active pane) or off.
    pub fn toggle_y_cursors(&mut self) {
        self.push_undo_snapshot();
        self.extras.y_cursors = match self.extras.y_cursors {
            Some(_) => None,
            None => Some(YCursors {
                ui_pane: self.active_pane_idx.unwrap_or(0),
                a: f64::NAN,
                b: f64::NAN,
            }),
        };
        self.extras.dragging_y_cursor = None;
    }

    /// Show `ui_pane` as traces against X, an X-Y plot or logic lanes.
    pub fn set_pane_mode(&mut self, ui_pane: usize, mode: PaneMode) {
        if self.panes.get(ui_pane).is_some_and(|p| p.mode != mode) {
            self.push_undo_snapshot();
        }
        if let Some(pane) = self.panes.get_mut(ui_pane) {
            pane.mode = mode;
            pane.split_buses_outside_lanes();
            pane.y_range = None;
            pane.right_y_range = None;
            pane.own_x_range = None;
        }
        if self.extras.y_cursors.is_some_and(|c| c.ui_pane == ui_pane) {
            self.extras.y_cursors = None;
        }
    }

    /// Set how the buses of a lanes pane write their values.
    pub fn set_lane_radix(&mut self, ui_pane: usize, radix: Radix) {
        if self
            .panes
            .get(ui_pane)
            .is_some_and(|p| matches!(p.mode, PaneMode::Lanes { radix: r } if r != radix))
        {
            self.push_undo_snapshot();
        }
        if let Some(pane) = self.panes.get_mut(ui_pane)
            && matches!(pane.mode, PaneMode::Lanes { .. })
        {
            pane.mode = PaneMode::Lanes { radix };
        }
    }

    /// Group the visible one-bit lanes of `ui_pane` into one bus lane. When every lane's name
    /// ends in a bit index with one common stem (`d[3]`, `d3`, `d_3`, `v(d3)`), the highest index
    /// is the most significant bit and the bus is named `stem[hi:lo]`; otherwise the topmost lane
    /// is the most significant bit. Returns false when fewer than two lanes could be grouped.
    pub fn group_lanes_into_bus(&mut self, ui_pane: usize) -> bool {
        let Some(pane) = self.panes.get_mut(ui_pane) else {
            return false;
        };
        let members: Vec<String> = pane
            .traces
            .iter()
            .filter(|t| t.visible && t.bus.is_empty())
            .map(|t| t.expr.clone())
            .collect();
        if members.len() < 2 {
            return false;
        }
        let first = pane
            .traces
            .iter()
            .position(|t| t.visible && t.bus.is_empty())
            .unwrap_or(0);
        self.push_undo_snapshot();
        let Some(pane) = self.panes.get_mut(ui_pane) else {
            return false;
        };
        pane.traces
            .retain(|t| !(t.visible && t.bus.is_empty() && members.contains(&t.expr)));
        let (members, name) = order_bus_bits(members);
        let mut bus = WaveformTraceConfig::new(name);
        bus.bus = members;
        pane.traces.insert(first.min(pane.traces.len()), bus);
        true
    }

    /// Swap the most and least significant ends of the bus at `trace`, for buses whose names
    /// cannot tell their bit order.
    pub fn reverse_bus_bits(&mut self, ui_pane: usize, trace: usize) {
        if self
            .panes
            .get(ui_pane)
            .and_then(|p| p.traces.get(trace))
            .is_some_and(|b| b.bus.len() >= 2)
        {
            self.push_undo_snapshot();
        }
        if let Some(bus) = self
            .panes
            .get_mut(ui_pane)
            .and_then(|p| p.traces.get_mut(trace))
        {
            bus.bus.reverse();
        }
    }

    /// Split a bus lane back into its one-bit lanes.
    pub fn ungroup_bus(&mut self, ui_pane: usize, trace: usize) {
        if self
            .panes
            .get(ui_pane)
            .and_then(|p| p.traces.get(trace))
            .is_some_and(|t| !t.bus.is_empty())
        {
            self.push_undo_snapshot();
        }
        if let Some(pane) = self.panes.get_mut(ui_pane) {
            pane.ungroup_bus(trace);
        }
    }

    /// Move a trace from `from_pane` at `trace_idx` into `to_pane` (optionally at `insert_at`).
    /// Reorders in place when `from_pane == to_pane`. Recorded as a single undo step.
    pub fn move_trace(
        &mut self,
        from_pane: usize,
        trace_idx: usize,
        to_pane: usize,
        insert_at: Option<usize>,
    ) -> bool {
        let Some(from_len) = self.panes.get(from_pane).map(|p| p.traces.len()) else {
            return false;
        };
        if trace_idx >= from_len || to_pane >= self.panes.len() {
            return false;
        }
        if from_pane == to_pane {
            let target = insert_at.unwrap_or(from_len).min(from_len);
            let adjusted = if target > trace_idx {
                target - 1
            } else {
                target
            };
            if adjusted == trace_idx {
                return false;
            }
            self.push_undo_snapshot();
            if let Some(pane) = self.panes.get_mut(from_pane) {
                let tr = pane.traces.remove(trace_idx);
                let pos = adjusted.min(pane.traces.len());
                pane.traces.insert(pos, tr);
            }
            self.select_pane(to_pane);
            return true;
        }
        self.push_undo_snapshot();
        let Some(mut moved) = self
            .panes
            .get_mut(from_pane)
            .map(|p| p.traces.remove(trace_idx))
        else {
            return false;
        };
        if let Some(dest) = self.panes.get_mut(to_pane) {
            let pos = insert_at
                .unwrap_or(dest.traces.len())
                .min(dest.traces.len());
            if !matches!(dest.mode, PaneMode::Lanes { .. }) && !moved.bus.is_empty() {
                let bits = std::mem::take(&mut moved.bus);
                for (offset, name) in bits.into_iter().enumerate() {
                    dest.traces.insert(
                        (pos + offset).min(dest.traces.len()),
                        WaveformTraceConfig::new(name),
                    );
                }
            } else {
                dest.traces.insert(pos, moved);
            }
        }
        self.select_pane(to_pane);
        true
    }

    /// Copy a trace from `from_pane` at `trace_idx` into `to_pane` (optionally at `insert_at`).
    pub fn copy_trace(
        &mut self,
        from_pane: usize,
        trace_idx: usize,
        to_pane: usize,
        insert_at: Option<usize>,
    ) -> bool {
        let Some(mut cloned) = self
            .panes
            .get(from_pane)
            .and_then(|p| p.traces.get(trace_idx))
            .cloned()
        else {
            return false;
        };
        if to_pane >= self.panes.len() {
            return false;
        }
        self.push_undo_snapshot();
        if let Some(dest) = self.panes.get_mut(to_pane) {
            let pos = insert_at
                .unwrap_or(dest.traces.len())
                .min(dest.traces.len());
            if !matches!(dest.mode, PaneMode::Lanes { .. }) && !cloned.bus.is_empty() {
                let bits = std::mem::take(&mut cloned.bus);
                for (offset, name) in bits.into_iter().enumerate() {
                    dest.traces.insert(
                        (pos + offset).min(dest.traces.len()),
                        WaveformTraceConfig::new(name),
                    );
                }
            } else {
                dest.traces.insert(pos, cloned);
            }
        }
        self.select_pane(to_pane);
        true
    }

    /// Move (or copy when `copy` is true) a trace into a brand-new pane inserted at `insert_pane_at`.
    pub fn move_trace_to_new_pane(
        &mut self,
        from_pane: usize,
        trace_idx: usize,
        insert_pane_at: usize,
        copy: bool,
    ) -> bool {
        let Some(from_mode) = self.panes.get(from_pane).map(|p| p.mode.clone()) else {
            return false;
        };
        if self
            .panes
            .get(from_pane)
            .is_none_or(|p| trace_idx >= p.traces.len())
        {
            return false;
        }
        self.push_undo_snapshot();
        let moved = if copy {
            let Some(tr) = self
                .panes
                .get(from_pane)
                .and_then(|p| p.traces.get(trace_idx))
                .cloned()
            else {
                return false;
            };
            tr
        } else {
            let Some(pane) = self.panes.get_mut(from_pane) else {
                return false;
            };
            pane.traces.remove(trace_idx)
        };
        let mut new_pane = WaveformPaneConfig::with_traces(vec![moved]);
        if matches!(from_mode, PaneMode::Lanes { .. }) {
            new_pane.mode = from_mode;
        }
        let at = insert_pane_at.min(self.panes.len());
        self.panes.insert(at, new_pane);
        self.active_pane_idx = Some(at);
        true
    }

    /// Drop a signal dragged from the signal browser onto existing pane `to_pane`.
    pub fn drop_signal_on_pane(
        &mut self,
        expr: &str,
        digital: bool,
        to_pane: usize,
        insert_at: Option<usize>,
    ) -> bool {
        let Some(dest) = self.panes.get(to_pane) else {
            return false;
        };
        if digital && !dest.traces.is_empty() && !matches!(dest.mode, PaneMode::Lanes { .. }) {
            // Digital dump signals require a lanes pane; put in a new lanes pane right after.
            return self.drop_signal_in_new_pane(expr, true, to_pane + 1);
        }
        self.push_undo_snapshot();
        if let Some(dest) = self.panes.get_mut(to_pane) {
            if digital && dest.traces.is_empty() && !matches!(dest.mode, PaneMode::Lanes { .. }) {
                dest.mode = PaneMode::Lanes { radix: Radix::Hex };
            }
            let pos = insert_at
                .unwrap_or(dest.traces.len())
                .min(dest.traces.len());
            dest.traces.insert(pos, WaveformTraceConfig::new(expr));
        }
        self.select_pane(to_pane);
        true
    }

    /// Drop a signal dragged from the signal browser into a new pane at `insert_pane_at`.
    pub fn drop_signal_in_new_pane(
        &mut self,
        expr: &str,
        digital: bool,
        insert_pane_at: usize,
    ) -> bool {
        self.push_undo_snapshot();
        let pane = if digital {
            lanes_pane(vec![WaveformTraceConfig::new(expr)])
        } else {
            WaveformPaneConfig::with_traces(vec![WaveformTraceConfig::new(expr)])
        };
        let at = insert_pane_at.min(self.panes.len());
        self.panes.insert(at, pane);
        self.active_pane_idx = Some(at);
        true
    }

    /// Zoom X to the interval spanned by cursors A and B when cursors are enabled.
    pub fn zoom_to_cursors(&mut self) -> bool {
        if !self.cursors_enabled {
            return false;
        }
        let lo = self.cursor_a.min(self.cursor_b);
        let hi = self.cursor_a.max(self.cursor_b);
        if !lo.is_finite() || !hi.is_finite() || (hi - lo).abs() <= 1e-18 {
            return false;
        }
        if self.x_scale_override == Some(lunarwave::ScaleMode::Log10) && lo <= 0.0 {
            return false;
        }
        self.push_undo_snapshot();
        self.x_range = Some((lo, hi));
        true
    }

    /// Solo `trace_idx` inside `pane_idx`, or restore all traces if it is already soloed.
    pub fn solo_trace(&mut self, pane_idx: usize, trace_idx: usize) -> bool {
        let Some(pane) = self.panes.get(pane_idx) else {
            return false;
        };
        if trace_idx >= pane.traces.len() {
            return false;
        }
        let already_solo = pane
            .traces
            .iter()
            .enumerate()
            .all(|(i, t)| (i == trace_idx) == t.visible);
        self.push_undo_snapshot();
        if let Some(pane) = self.panes.get_mut(pane_idx) {
            for (i, tr) in pane.traces.iter_mut().enumerate() {
                tr.visible = if already_solo { true } else { i == trace_idx };
            }
        }
        true
    }

    /// Toggle visibility of `trace_idx` inside `pane_idx`.
    pub fn toggle_trace_visibility(&mut self, pane_idx: usize, trace_idx: usize) -> bool {
        if self
            .panes
            .get(pane_idx)
            .and_then(|p| p.traces.get(trace_idx))
            .is_none()
        {
            return false;
        }
        self.push_undo_snapshot();
        if let Some(tr) = self
            .panes
            .get_mut(pane_idx)
            .and_then(|p| p.traces.get_mut(trace_idx))
        {
            tr.visible = !tr.visible;
        }
        true
    }
}

/// The bits of a new bus, most significant first, and its name. Indexed names with one stem
/// are ordered by index, highest first; any other set keeps its order on screen.
fn order_bus_bits(members: Vec<String>) -> (Vec<String>, String) {
    let fallback = format!("bus[{}:0]", members.len().saturating_sub(1));
    let indexed: Option<Vec<(String, u64)>> = members.iter().map(|m| bit_index(m)).collect();
    let Some(indexed) = indexed else {
        return (members, fallback);
    };
    let stem = indexed.first().map(|(s, _)| s.clone()).unwrap_or_default();
    let mut seen: Vec<u64> = indexed.iter().map(|(_, i)| *i).collect();
    seen.sort_unstable();
    seen.dedup();
    if indexed.iter().any(|(s, _)| *s != stem) || seen.len() != indexed.len() {
        return (members, fallback);
    }
    let mut ordered: Vec<(String, u64)> = members
        .into_iter()
        .zip(indexed.into_iter().map(|(_, i)| i))
        .collect();
    ordered.sort_by_key(|o| std::cmp::Reverse(o.1));
    let hi = ordered.first().map_or(0, |o| o.1);
    let lo = ordered.last().map_or(0, |o| o.1);
    let name = format!("{stem}[{hi}:{lo}]");
    (ordered.into_iter().map(|(m, _)| m).collect(), name)
}

/// The stem and bit index at the end of a lane's name: `d[3]`, `d3` and `d_3` give `("d", 3)`;
/// a voltage or current wrapper such as `v(d3)` is looked through.
fn bit_index(name: &str) -> Option<(String, u64)> {
    let name = name.trim();
    let inner = match (name.find('('), name.strip_suffix(')')) {
        (Some(open), Some(body)) => body.get(open + 1..)?,
        _ => name,
    };
    let (stem, digits) = if let Some(body) = inner.strip_suffix(']') {
        let (stem, digits) = body.rsplit_once('[')?;
        (stem, digits)
    } else {
        let cut = inner.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let (stem, digits) = inner.split_at(cut);
        (stem.strip_suffix('_').unwrap_or(stem), digits)
    };
    if stem.is_empty() || digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((stem.to_owned(), digits.parse().ok()?))
}

fn lanes_pane(traces: Vec<WaveformTraceConfig>) -> WaveformPaneConfig {
    WaveformPaneConfig {
        mode: PaneMode::Lanes { radix: Radix::Hex },
        ..WaveformPaneConfig::with_traces(traces)
    }
}

impl WaveformPaneConfig {
    /// Split the bus at `trace` back into its one-bit traces, in its place.
    pub fn ungroup_bus(&mut self, trace: usize) {
        let Some(bus) = self
            .traces
            .get(trace)
            .filter(|t| !t.bus.is_empty())
            .cloned()
        else {
            return;
        };
        self.traces.remove(trace);
        for (offset, name) in bus.bus.into_iter().enumerate() {
            self.traces.insert(
                (trace + offset).min(self.traces.len()),
                WaveformTraceConfig::new(name),
            );
        }
    }

    /// A bus exists only as a lane: any other pane plots its bits one by one.
    pub fn split_buses_outside_lanes(&mut self) {
        if matches!(self.mode, PaneMode::Lanes { .. }) {
            return;
        }
        while let Some(trace) = self.traces.iter().position(|t| !t.bus.is_empty()) {
            self.ungroup_bus(trace);
        }
    }
}
