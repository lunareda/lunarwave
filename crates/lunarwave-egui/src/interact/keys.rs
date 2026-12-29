// SPDX-License-Identifier: GPL-3.0-or-later
//! Keyboard shortcuts over the plot, cursor snapping and note placement.
//!
//! Shortcuts act while the plot is hovered or focused and no text field has keyboard focus, so
//! they never fight the schematic editor's own keys.

use egui::{Key, Modifiers};
use lunarwave::{Plot, PlotLayout, ScaleMode, step_sample};

use crate::analysis::{ActiveCursor, CursorSnap, NoteAnchor, PlotNote};
use crate::interact::{PaneMapping, pan_own_x, zoom_own_x};
use crate::state::{WaveformSideTab, WaveformUiState};

/// Shortcut hints shown in tooltips and menus.
pub const FIT_KEY: &str = "F";
pub const UNDO_ZOOM_KEY: &str = "Backspace";
pub const UNDO_KEY: &str = "Ctrl+Z / Backspace";
pub const REDO_KEY: &str = "Ctrl+Shift+Z";
pub const CURSORS_KEY: &str = "C";
pub const NUDGE_KEYS: &str = "Left / Right, Shift for 10 samples";

/// Handle the plot's shortcuts. `active` is true while the pointer is over the plot or it has focus.
pub fn handle_plot_keys(ui: &egui::Ui, active: bool, state: &mut WaveformUiState, plot: &Plot) {
    handle_plot_keys_with_layout(ui, active, state, plot, None, &[]);
}

/// Handle the plot's shortcuts with layout context for Y-axis zoom and horizontal cursor nudging.
pub fn handle_plot_keys_with_layout(
    ui: &egui::Ui,
    active: bool,
    state: &mut WaveformUiState,
    plot: &Plot,
    layout: Option<&PlotLayout>,
    mappings: &[PaneMapping],
) {
    if !active || ui.ctx().wants_keyboard_input() || state.axis_dialog.is_some() {
        return;
    }
    if state.extras.show_shortcuts_help {
        let close = ui.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Escape)
                || i.consume_key(Modifiers::SHIFT, Key::Slash)
                || i.consume_key(Modifiers::NONE, Key::F1)
        });
        if close {
            state.extras.show_shortcuts_help = false;
        }
        return;
    }
    let (
        redo_shift,
        redo_y,
        undo_cmd,
        fit,
        undo_bs,
        delete_key,
        cursors,
        alt_up,
        alt_down,
        shift_left,
        shift_right,
        shift_up,
        shift_down,
        left,
        right,
        up,
        down,
        pick_a,
        pick_b,
        escape,
    ) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
            i.consume_key(Modifiers::COMMAND, Key::Y),
            i.consume_key(Modifiers::COMMAND, Key::Z),
            i.consume_key(Modifiers::NONE, Key::F),
            i.consume_key(Modifiers::NONE, Key::Backspace),
            i.consume_key(Modifiers::NONE, Key::Delete),
            i.consume_key(Modifiers::NONE, Key::C),
            i.consume_key(Modifiers::ALT, Key::ArrowUp),
            i.consume_key(Modifiers::ALT, Key::ArrowDown),
            i.consume_key(Modifiers::SHIFT, Key::ArrowLeft),
            i.consume_key(Modifiers::SHIFT, Key::ArrowRight),
            i.consume_key(Modifiers::SHIFT, Key::ArrowUp),
            i.consume_key(Modifiers::SHIFT, Key::ArrowDown),
            i.key_pressed(Key::ArrowLeft),
            i.key_pressed(Key::ArrowRight),
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::A),
            i.consume_key(Modifiers::NONE, Key::B),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    let (
        zoom_x_in,
        zoom_x_out,
        zoom_y_in,
        zoom_y_out,
        pan_left,
        pan_right,
        grid,
        log_x,
        y_cursors,
        zoom_cursors,
        focus_filter,
        help,
    ) = ui.input_mut(|i| {
        (
            // On standard QWERTY keyboards, typing '+' sends Shift + Key::Plus.
            i.consume_key(Modifiers::NONE, Key::Plus)
                || i.consume_key(Modifiers::SHIFT, Key::Plus)
                || i.consume_key(Modifiers::NONE, Key::Equals),
            i.consume_key(Modifiers::NONE, Key::Minus),
            i.consume_key(Modifiers::ALT, Key::Plus)
                || i.consume_key(Modifiers::ALT | Modifiers::SHIFT, Key::Plus)
                || i.consume_key(Modifiers::ALT, Key::Equals)
                || i.consume_key(Modifiers::SHIFT, Key::Equals),
            i.consume_key(Modifiers::ALT, Key::Minus)
                || i.consume_key(Modifiers::SHIFT, Key::Minus),
            i.consume_key(Modifiers::NONE, Key::OpenBracket)
                || i.consume_key(Modifiers::NONE, Key::PageUp),
            i.consume_key(Modifiers::NONE, Key::CloseBracket)
                || i.consume_key(Modifiers::NONE, Key::PageDown),
            i.consume_key(Modifiers::NONE, Key::G),
            i.consume_key(Modifiers::NONE, Key::L),
            i.consume_key(Modifiers::NONE, Key::H),
            i.consume_key(Modifiers::NONE, Key::Z),
            i.consume_key(Modifiers::NONE, Key::Slash),
            i.consume_key(Modifiers::SHIFT, Key::Slash) || i.consume_key(Modifiers::NONE, Key::F1),
        )
    });

    let pane_pick = ui.input_mut(|i| {
        const NUM_KEYS: [Key; 9] = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        NUM_KEYS
            .iter()
            .position(|&k| i.consume_key(Modifiers::NONE, k))
    });

    let (shift_mod, alt_mod, now_secs) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt, i.time));
    let shift = shift_mod || shift_left || shift_right || shift_up || shift_down;
    let alt = alt_mod || alt_up || alt_down;

    let selected_trace = state.extras.selected_trace.filter(|&(p_idx, t_idx)| {
        state
            .panes
            .get(p_idx)
            .is_some_and(|pane| t_idx < pane.traces.len())
    });
    if selected_trace.is_none() {
        state.extras.selected_trace = None;
    }

    if fit {
        state.reset_all_zoom();
    }
    if (delete_key || undo_bs)
        && let Some((pane_idx, trace_idx)) = selected_trace
    {
        state.remove_trace(pane_idx, trace_idx);
        state.extras.selected_trace = None;
    } else if redo_shift || redo_y {
        state.redo();
    } else if undo_cmd || undo_bs {
        state.undo();
    }
    if cursors {
        state.push_undo_snapshot();
        if state.cursors_enabled {
            state.cursors_enabled = false;
        } else {
            state.enable_cursors(plot);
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
        state.extras.show_shortcuts_help = false;
        state.extras.selected_trace = None;
        if state.box_zoom_start.take().is_some() {
            state.extras.box_zoom_cancelled = true;
        }
    }
    if state.cursors_enabled && (left || right || shift_left || shift_right) {
        state.push_gesture_snapshot(now_secs);
        let dir = if left || shift_left { -1 } else { 1 };
        let steps = if shift { 10 } else { 1 } * dir;
        nudge_cursor(state, plot, steps);
    }

    if zoom_x_in {
        zoom_x_center(state, plot, layout, mappings, 0.75, now_secs);
    } else if zoom_x_out {
        zoom_x_center(
            state,
            plot,
            layout,
            mappings,
            1.333_333_333_333_333_3,
            now_secs,
        );
    }
    if let Some(layout) = layout {
        if zoom_y_in {
            zoom_active_y_center(state, layout, mappings, 0.75, now_secs);
        } else if zoom_y_out {
            zoom_active_y_center(state, layout, mappings, 1.333_333_333_333_333_3, now_secs);
        }
    }
    if pan_left {
        pan_x_fraction(state, plot, layout, mappings, -0.2, now_secs);
    } else if pan_right {
        pan_x_fraction(state, plot, layout, mappings, 0.2, now_secs);
    }
    if let Some(idx) = pane_pick {
        state.select_pane(idx);
    }
    if grid {
        state.show_grid = !state.show_grid;
    }
    if log_x {
        let is_log = match state.x_scale_override {
            Some(mode) => mode == ScaleMode::Log10,
            None => plot.default_x_scale == ScaleMode::Log10,
        };
        state.push_undo_snapshot();
        state.x_scale_override = Some(if is_log {
            ScaleMode::Linear
        } else {
            ScaleMode::Log10
        });
        state.x_range = None;
    }
    if y_cursors {
        state.toggle_y_cursors();
    }
    if zoom_cursors {
        state.zoom_to_cursors();
    }
    if focus_filter {
        state.show_sidebar = true;
        state.sidebar_user_overridden = true;
        state.sidebar_tab = WaveformSideTab::Signals;
        state.extras.focus_signal_filter = true;
    }
    if help {
        state.extras.show_shortcuts_help = !state.extras.show_shortcuts_help;
    }
    if up || down || alt_up || alt_down || shift_up || shift_down {
        let is_up = up || alt_up || shift_up;
        let dir: isize = if is_up { -1 } else { 1 };
        if alt {
            if let Some(from) = state.target_pane_index()
                && let Some(target) = from.checked_add_signed(dir)
                && target < state.panes.len()
                && let Some(last_trace) = state
                    .panes
                    .get(from)
                    .and_then(|p| p.traces.len().checked_sub(1))
            {
                state.move_trace(from, last_trace, target, None);
            }
        } else if state.extras.y_cursors.is_some() {
            if let Some(layout) = layout {
                let frac = if shift { 0.10 } else { 0.02 } * if is_up { 1.0 } else { -1.0 };
                nudge_y_cursor(state, layout, mappings, frac, now_secs);
            }
        } else if state.panes.len() > 1 {
            let cur = state.target_pane_index().unwrap_or(0);
            if let Some(next) = cur.checked_add_signed(dir)
                && next < state.panes.len()
            {
                state.select_pane(next);
            }
        }
    }
}

fn current_x_bounds(
    state: &WaveformUiState,
    plot: &Plot,
    layout: Option<&PlotLayout>,
) -> Option<(f64, f64, ScaleMode)> {
    if let Some(l) = layout {
        return Some((l.x_min, l.x_max, l.x_scale));
    }
    let scale = state.x_scale_override.unwrap_or(plot.default_x_scale);
    if let Some((lo, hi)) = state.x_range {
        return Some((lo, hi, scale));
    }
    let xs = plot.x_values()?;
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &x in &xs {
        if !x.is_finite() || (scale == ScaleMode::Log10 && x <= 0.0) {
            continue;
        }
        lo = lo.min(x);
        hi = hi.max(x);
    }
    (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi, scale))
}

/// The active pane, when it is an X-Y pane with its own horizontal axis.
fn active_xy_pane<'a>(
    state: &WaveformUiState,
    layout: Option<&'a PlotLayout>,
    mappings: &[PaneMapping],
) -> Option<(usize, &'a PlotLayout)> {
    let target = state.target_pane_index().unwrap_or(0);
    let layout = layout?;
    let idx = mappings.iter().position(|m| m.ui_pane_idx == target)?;
    layout.panes.get(idx)?.own_x.as_ref()?;
    Some((idx, layout))
}

fn zoom_x_center(
    state: &mut WaveformUiState,
    plot: &Plot,
    layout: Option<&PlotLayout>,
    mappings: &[PaneMapping],
    factor: f64,
    now_secs: f64,
) {
    if let Some((idx, layout)) = active_xy_pane(state, layout, mappings) {
        state.push_gesture_snapshot(now_secs);
        zoom_own_x(state, layout, mappings, idx, 0.5, factor);
        return;
    }
    let Some((lo, hi, scale)) = current_x_bounds(state, plot, layout) else {
        return;
    };
    state.push_gesture_snapshot(now_secs);
    match scale {
        ScaleMode::Linear => {
            let mid = (lo + hi) * 0.5;
            let half = (hi - lo) * 0.5 * factor;
            if half > 1e-18 && (mid - half).is_finite() && (mid + half).is_finite() {
                state.x_range = Some((mid - half, mid + half));
            }
        }
        ScaleMode::Log10 if lo > 0.0 && hi > 0.0 => {
            let l0 = lo.log10();
            let l1 = hi.log10();
            let mid = (l0 + l1) * 0.5;
            let half = (l1 - l0) * 0.5 * factor;
            if half > 1e-6 {
                let nlo = 10_f64.powf(mid - half);
                let nhi = 10_f64.powf(mid + half);
                if nlo.is_finite() && nhi.is_finite() && nhi > nlo && nlo > 0.0 {
                    state.x_range = Some((nlo, nhi));
                }
            }
        }
        ScaleMode::Log10 => {}
    }
}

fn pan_x_fraction(
    state: &mut WaveformUiState,
    plot: &Plot,
    layout: Option<&PlotLayout>,
    mappings: &[PaneMapping],
    frac: f64,
    now_secs: f64,
) {
    if let Some((idx, layout)) = active_xy_pane(state, layout, mappings) {
        state.push_gesture_snapshot(now_secs);
        pan_own_x(state, layout, mappings, idx, frac);
        return;
    }
    let Some((lo, hi, scale)) = current_x_bounds(state, plot, layout) else {
        return;
    };
    state.push_gesture_snapshot(now_secs);
    match scale {
        ScaleMode::Linear => {
            let shift = (hi - lo) * frac;
            if (lo + shift).is_finite() && (hi + shift).is_finite() && hi > lo {
                state.x_range = Some((lo + shift, hi + shift));
            }
        }
        ScaleMode::Log10 if lo > 0.0 && hi > 0.0 => {
            let l0 = lo.log10();
            let l1 = hi.log10();
            let shift = (l1 - l0) * frac;
            let nlo = 10_f64.powf(l0 + shift);
            let nhi = 10_f64.powf(l1 + shift);
            if nlo.is_finite() && nhi.is_finite() && nhi > nlo && nlo > 0.0 {
                state.x_range = Some((nlo, nhi));
            }
        }
        ScaleMode::Log10 => {}
    }
}

fn zoom_active_y_center(
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    factor: f64,
    now_secs: f64,
) {
    let target = state.target_pane_index().unwrap_or(0);
    let Some(lp_idx) = mappings.iter().position(|m| m.ui_pane_idx == target) else {
        return;
    };
    let (Some(pane), Some(map)) = (layout.panes.get(lp_idx), mappings.get(lp_idx)) else {
        return;
    };
    if map.ui_pane_idx >= state.panes.len() {
        return;
    }
    state.push_gesture_snapshot(now_secs);
    let Some(ui_pane) = state.panes.get_mut(map.ui_pane_idx) else {
        return;
    };
    let new_range = match pane.y_scale {
        ScaleMode::Linear => {
            let mid = (pane.y_min + pane.y_max) * 0.5;
            let half = (pane.y_max - pane.y_min) * 0.5 * factor;
            (half > 1e-18 && (mid - half).is_finite() && (mid + half).is_finite())
                .then_some((mid - half, mid + half))
        }
        ScaleMode::Log10 if pane.y_min > 0.0 && pane.y_max > 0.0 => {
            let l0 = pane.y_min.log10();
            let l1 = pane.y_max.log10();
            let mid = (l0 + l1) * 0.5;
            let half = (l1 - l0) * 0.5 * factor;
            if half > 1e-6 {
                let nlo = 10_f64.powf(mid - half);
                let nhi = 10_f64.powf(mid + half);
                (nlo.is_finite() && nhi.is_finite() && nhi > nlo && nlo > 0.0).then_some((nlo, nhi))
            } else {
                None
            }
        }
        ScaleMode::Log10 => None,
    };
    if let Some(r) = new_range {
        if map.is_phase_pane {
            ui_pane.right_y_range = Some(r);
        } else {
            ui_pane.y_range = Some(r);
        }
    }
}

fn nudge_y_cursor(
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    frac: f64,
    now_secs: f64,
) {
    let Some(yc) = state.extras.y_cursors else {
        return;
    };
    let Some(pane) = mappings
        .iter()
        .position(|m| m.ui_pane_idx == yc.ui_pane)
        .and_then(|lp| layout.panes.get(lp))
    else {
        return;
    };
    let active = state.analysis.active_cursor;
    state.push_gesture_snapshot(now_secs);
    let Some(yc) = state.extras.y_cursors.as_mut() else {
        return;
    };
    let val = match active {
        ActiveCursor::A => &mut yc.a,
        ActiveCursor::B => &mut yc.b,
    };
    if !val.is_finite() {
        return;
    }
    match pane.y_scale {
        ScaleMode::Linear => {
            let next = (*val + (pane.y_max - pane.y_min) * frac).clamp(pane.y_min, pane.y_max);
            if next.is_finite() {
                *val = next;
            }
        }
        ScaleMode::Log10 if pane.y_min > 0.0 && pane.y_max > 0.0 && *val > 0.0 => {
            let l0 = pane.y_min.log10();
            let l1 = pane.y_max.log10();
            let next = 10_f64.powf((val.log10() + (l1 - l0) * frac).clamp(l0, l1));
            if next.is_finite() && next > 0.0 {
                *val = next;
            }
        }
        ScaleMode::Log10 => {}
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
    state.push_undo_snapshot();
    state.analysis.notes.push(PlotNote {
        text,
        anchor,
        arrow: true,
    });
    state.analysis.note_draft.clear();
}
