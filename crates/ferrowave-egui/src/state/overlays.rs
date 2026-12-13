// SPDX-License-Identifier: GPL-3.0-or-later
//! Viewer state for the waveform extras: horizontal cursors, notes being moved or edited, the
//! picked curve of a sweep family, X-Y and logic lane panes, and results that are still arriving.

use ferrowave::{PaneMode, Plot, Radix};

use crate::state::{WaveformPaneConfig, WaveformTraceConfig, WaveformUiState};

/// Two horizontal cursors on one pane, at left-axis values. Values that are not finite are
/// placed at a third and two thirds of the pane's range when it is next drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct YCursors {
    pub ui_pane: usize,
    pub a: f64,
    pub b: f64,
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
    /// The plot index of the sweep curve picked on the plot; the others are drawn faint.
    pub family_pick: Option<usize>,
    /// The results are still arriving: keep the zoom when they change.
    pub live: bool,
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
        if let Some(pane) = self.panes.get_mut(ui_pane) {
            pane.mode = mode;
            pane.split_buses_outside_lanes();
            pane.y_range = None;
            pane.right_y_range = None;
        }
        if self.extras.y_cursors.is_some_and(|c| c.ui_pane == ui_pane) {
            self.extras.y_cursors = None;
        }
    }

    /// Set how the buses of a lanes pane write their values.
    pub fn set_lane_radix(&mut self, ui_pane: usize, radix: Radix) {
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
        if let Some(pane) = self.panes.get_mut(ui_pane) {
            pane.ungroup_bus(trace);
        }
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
