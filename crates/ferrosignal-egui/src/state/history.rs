// SPDX-License-Identifier: GPL-3.0-or-later
//! Unified undo and redo history for [`WaveformUiState`], covering zoom, pan, traces, panes,
//! axes, cursors, notes, and measurements.

use ferrosignal::ScaleMode;

use crate::analysis::{MeasureRow, PlotNote};
use crate::state::overlays::YCursors;
use crate::state::{AxisRange, WaveformPaneConfig, WaveformUiState, ZoomSnapshot};

/// Maximum number of snapshots kept on the undo and redo stacks.
pub const MAX_HISTORY: usize = 64;
/// Continuous gesture coalescing window in seconds (for wheel zoom, pan, or arrow-key nudges).
pub const GESTURE_COALESCE_SECS: f64 = 0.45;

/// Full reversible snapshot of the interactive waveform viewer state.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewSnapshot {
    pub panes: Vec<WaveformPaneConfig>,
    pub active_pane_idx: Option<usize>,
    pub x_range: AxisRange,
    pub x_scale_override: Option<ScaleMode>,
    pub x_tick_step: Option<f64>,
    pub overlay_plot_indices: Vec<usize>,
    pub color_by_corner: bool,
    pub cursors_enabled: bool,
    pub cursor_a: f64,
    pub cursor_b: f64,
    pub cursor_a_trace: Option<String>,
    pub cursor_b_trace: Option<String>,
    pub y_cursors: Option<YCursors>,
    pub notes: Vec<PlotNote>,
    pub measurements: Vec<MeasureRow>,
}

/// Bounded undo/redo history and continuous-gesture coalescing state.
#[derive(Debug, Clone, Default)]
pub struct ViewHistory {
    pub undo_stack: Vec<ViewSnapshot>,
    pub redo_stack: Vec<ViewSnapshot>,
    last_gesture_secs: Option<f64>,
    gesture_open: bool,
}

impl ViewHistory {
    fn to_zoom_snapshot(snap: &ViewSnapshot) -> ZoomSnapshot {
        ZoomSnapshot {
            x_range: snap.x_range,
            pane_y_ranges: snap
                .panes
                .iter()
                .map(|p| (p.y_range, p.right_y_range))
                .collect(),
        }
    }
}

impl WaveformUiState {
    /// Capture a full [`ViewSnapshot`] of the current viewer state.
    #[must_use]
    pub fn capture_snapshot(&self) -> ViewSnapshot {
        ViewSnapshot {
            panes: self.panes.clone(),
            active_pane_idx: self.active_pane_idx,
            x_range: self.x_range,
            x_scale_override: self.x_scale_override,
            x_tick_step: self.x_tick_step,
            overlay_plot_indices: self.overlay_plot_indices.clone(),
            color_by_corner: self.color_by_corner,
            cursors_enabled: self.cursors_enabled,
            cursor_a: self.cursor_a,
            cursor_b: self.cursor_b,
            cursor_a_trace: self.cursor_a_trace.clone(),
            cursor_b_trace: self.cursor_b_trace.clone(),
            y_cursors: self.extras.y_cursors,
            notes: self.analysis.notes.clone(),
            measurements: self.analysis.measurements.clone(),
        }
    }

    /// Restore a previously captured [`ViewSnapshot`] and clear any transient drag state.
    pub fn restore_snapshot(&mut self, snap: ViewSnapshot) {
        self.panes = snap.panes;
        self.active_pane_idx = snap.active_pane_idx;
        self.x_range = snap.x_range;
        self.x_scale_override = snap.x_scale_override;
        self.x_tick_step = snap.x_tick_step;
        self.overlay_plot_indices = snap.overlay_plot_indices;
        self.color_by_corner = snap.color_by_corner;
        self.cursors_enabled = snap.cursors_enabled;
        self.cursor_a = snap.cursor_a;
        self.cursor_b = snap.cursor_b;
        self.cursor_a_trace = snap.cursor_a_trace;
        self.cursor_b_trace = snap.cursor_b_trace;
        self.extras.y_cursors = snap.y_cursors;
        self.analysis.notes = snap.notes;
        self.analysis.measurements = snap.measurements;
        self.analysis.rows_generation = self.analysis.rows_generation.wrapping_add(1);
        self.box_zoom_start = None;
        self.dragging_cursor = None;
        self.extras.dragging_y_cursor = None;
        self.extras.dragging_note = None;
        self.extras.dragging_trace = None;
        self.extras.editing_note = None;
        self.history.last_gesture_secs = None;
        self.history.gesture_open = false;
    }

    fn sync_zoom_history(&mut self) {
        self.zoom_history = self
            .history
            .undo_stack
            .iter()
            .map(ViewHistory::to_zoom_snapshot)
            .collect();
    }

    /// Push the current viewer state onto the bounded undo stack and clear redo history.
    pub fn push_undo_snapshot(&mut self) {
        let snap = self.capture_snapshot();
        if self.history.undo_stack.last() == Some(&snap) {
            self.history.last_gesture_secs = None;
            self.history.gesture_open = false;
            return;
        }
        if self.history.undo_stack.len() >= MAX_HISTORY {
            self.history.undo_stack.remove(0);
        }
        self.history.undo_stack.push(snap);
        self.history.redo_stack.clear();
        self.history.last_gesture_secs = None;
        self.history.gesture_open = false;
        self.sync_zoom_history();
    }

    /// Record a snapshot for continuous input (scroll zoom, trackpad pan, cursor key nudges),
    /// coalescing bursts separated by at most [`GESTURE_COALESCE_SECS`].
    pub fn push_gesture_snapshot(&mut self, now_secs: f64) {
        let within_window = self
            .history
            .last_gesture_secs
            .is_some_and(|prev| now_secs >= prev && (now_secs - prev) <= GESTURE_COALESCE_SECS);
        if !within_window {
            self.push_undo_snapshot();
        }
        self.history.last_gesture_secs = Some(now_secs);
    }

    /// Begin a drag-based mutation (pan, cursor drag, note drag, overview drag) as one undo step.
    pub fn begin_drag_undo(&mut self) {
        if !self.history.gesture_open {
            self.push_undo_snapshot();
            self.history.gesture_open = true;
        }
    }

    /// End an active drag-based mutation so the next drag opens a new undo step.
    pub fn end_drag_undo(&mut self) {
        self.history.gesture_open = false;
    }

    /// Whether there is at least one action to undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.history.undo_stack.is_empty()
    }

    /// Whether there is at least one undone action to redo.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.history.redo_stack.is_empty()
    }

    /// Undo the last recorded action; returns `true` if state changed.
    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.history.undo_stack.pop() else {
            return false;
        };
        let current = self.capture_snapshot();
        if self.history.redo_stack.len() >= MAX_HISTORY {
            self.history.redo_stack.remove(0);
        }
        self.history.redo_stack.push(current);
        self.restore_snapshot(snap);
        self.sync_zoom_history();
        true
    }

    /// Redo the last undone action; returns `true` if state changed.
    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.history.redo_stack.pop() else {
            return false;
        };
        let current = self.capture_snapshot();
        if self.history.undo_stack.len() >= MAX_HISTORY {
            self.history.undo_stack.remove(0);
        }
        self.history.undo_stack.push(current);
        self.restore_snapshot(snap);
        self.sync_zoom_history();
        true
    }

    /// Clear all undo/redo history and reset gesture state.
    pub fn clear_history(&mut self) {
        self.history.undo_stack.clear();
        self.history.redo_stack.clear();
        self.history.last_gesture_secs = None;
        self.history.gesture_open = false;
        self.zoom_history.clear();
    }
}
