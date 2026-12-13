// SPDX-License-Identifier: GPL-3.0-or-later
//! Keyboard shortcuts over the plot, cursor snapping and note placement.
//!
//! Shortcuts only act while the pointer is over the plot and no text field has focus, so they never
//! fight the schematic editor's own keys.

use egui::{Key, Modifiers};
use ferrowave::{Plot, step_sample};

use crate::analysis::{ActiveCursor, CursorSnap, NoteAnchor, PlotNote};
use crate::state::WaveformUiState;

/// Shortcut hints shown in tooltips and menus.
pub const FIT_KEY: &str = "F";
pub const UNDO_ZOOM_KEY: &str = "Backspace";
pub const CURSORS_KEY: &str = "C";
pub const NUDGE_KEYS: &str = "Left / Right, Shift for 10 samples";

/// Handle the plot's shortcuts. `hovered` is true while the pointer is over the plot.
pub fn handle_plot_keys(ui: &egui::Ui, hovered: bool, state: &mut WaveformUiState, plot: &Plot) {
    if !hovered || ui.ctx().wants_keyboard_input() {
        return;
    }
    let (fit, undo, cursors, left, right, pick_a, pick_b, escape) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::F),
            i.consume_key(Modifiers::NONE, Key::Backspace),
            i.consume_key(Modifiers::NONE, Key::C),
            i.key_pressed(Key::ArrowLeft),
            i.key_pressed(Key::ArrowRight),
            i.consume_key(Modifiers::NONE, Key::A),
            i.consume_key(Modifiers::NONE, Key::B),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    let shift = ui.input(|i| i.modifiers.shift);
    if fit {
        state.reset_all_zoom();
    }
    if undo {
        state.undo_zoom();
    }
    if cursors {
        state.cursors_enabled = !state.cursors_enabled;
        if state.cursors_enabled {
            state.reset_cursors_to_plot(plot);
        }
    }
    if pick_a {
        state.analysis.active_cursor = ActiveCursor::A;
    }
    if pick_b {
        state.analysis.active_cursor = ActiveCursor::B;
    }
    if escape {
        state.analysis.placing_note = false;
    }
    if state.cursors_enabled && (left || right) {
        let steps = if shift { 10 } else { 1 } * if left { -1 } else { 1 };
        nudge_cursor(state, plot, steps);
    }
}

/// Move the active cursor by `steps` samples of the plot's X axis.
pub fn nudge_cursor(state: &mut WaveformUiState, plot: &Plot, steps: isize) {
    let Some(xs) = plot.x_values() else {
        return;
    };
    match state.analysis.active_cursor {
        ActiveCursor::A => {
            if let Some(x) = step_sample(&xs, state.cursor_a, steps) {
                state.cursor_a = x;
            }
        }
        ActiveCursor::B => {
            if let Some(x) = step_sample(&xs, state.cursor_b, steps) {
                state.cursor_b = x;
            }
        }
    }
}

/// Snap a cursor the user just placed, using the cursor's attached trace or the first visible one.
pub fn snap_cursor(state: &mut WaveformUiState, plot: &Plot, label: &str) {
    let is_a = label == "A";
    state.analysis.active_cursor = if is_a {
        ActiveCursor::A
    } else {
        ActiveCursor::B
    };
    if state.analysis.snap == CursorSnap::Free {
        return;
    }
    let attached = if is_a {
        state.cursor_a_trace.clone()
    } else {
        state.cursor_b_trace.clone()
    };
    let trace = attached.or_else(|| {
        state
            .panes
            .iter()
            .flat_map(|p| p.traces.iter())
            .find(|t| t.visible)
            .map(|t| t.expr.clone())
    });
    let x = if is_a { state.cursor_a } else { state.cursor_b };
    let snapped = state.analysis.snap_x(plot, trace.as_deref(), x);
    if is_a {
        state.cursor_a = snapped;
    } else {
        state.cursor_b = snapped;
    }
}

/// Place the drafted note at a clicked point. On a trace it sticks to the trace under the pane's
/// first visible trace; otherwise it stays at the point.
pub fn place_note(state: &mut WaveformUiState, pane: usize, ui_pane: usize, x: f64, y: f64) {
    let text = state.analysis.note_draft.trim().to_owned();
    state.analysis.placing_note = false;
    if text.is_empty() {
        return;
    }
    let trace = state
        .panes
        .get(ui_pane)
        .and_then(|p| p.traces.iter().find(|t| t.visible))
        .map(|t| t.expr.clone());
    let anchor = match trace {
        Some(expr) if state.analysis.note_on_trace => NoteAnchor::Trace { expr, x },
        _ => NoteAnchor::Point { pane, x, y },
    };
    state.analysis.notes.push(PlotNote {
        text,
        anchor,
        arrow: true,
    });
    state.analysis.note_draft.clear();
}
