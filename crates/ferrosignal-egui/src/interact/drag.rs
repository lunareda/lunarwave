// SPDX-License-Identifier: GPL-3.0-or-later
//! Viewer input for the waveform extras: dragging horizontal cursors and notes, editing a
//! note's text in place, and picking one curve of a sweep family.

use egui::{CursorIcon, Id, PointerButton, Pos2, Rect, Response, TextEdit, Ui, Vec2};
use ferrosignal::{
    PlotLayout, WaveformDataset, nearest_polyline, note_at, pane_value_at, sweep_family,
};

use crate::interact::{PaintHitRegions, PaneMapping, domain_x_at_screen, to_egui_rect};
use crate::state::WaveformUiState;

/// How close, in pixels, the pointer has to be to grab a horizontal cursor.
const GRAB_PX: f32 = 6.0;
/// How close, in pixels, a click has to be to a curve to pick it.
const PICK_PX: f32 = 5.0;

/// Measures of the note text, matching how the notes are painted.
fn note_metrics(font_size: f32) -> (f32, f32) {
    let size = font_size + 1.0;
    (size * 0.55, size + 2.0)
}

/// The id of the note text editor inside the plot.
pub fn note_editor_id(response: &Response) -> Id {
    response.id.with("wf_note_edit")
}

/// Handle input for the extras before the usual plot input. Returns `true` when the input
/// was used here and the usual handling should be skipped this frame.
#[allow(clippy::too_many_arguments)]
pub fn process_extra_interactions(
    ui: &Ui,
    response: &Response,
    origin: Pos2,
    dataset: &WaveformDataset,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    regions: &PaintHitRegions,
    font_size: f32,
) -> bool {
    seed_y_cursors(ui, state, layout, mappings);

    let pointer = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos());
    let Some(pos) = pointer else {
        return false;
    };
    if regions.interactive_rects.iter().any(|r| r.contains(pos))
        && state.extras.dragging_y_cursor.is_none()
        && state.extras.dragging_note.is_none()
    {
        return false;
    }
    let local = pos - origin.to_vec2();
    let (char_w, line_h) = note_metrics(font_size);
    let finger = state.phone.on;
    let grab_px = if state.large_targets { 14.0 } else { GRAB_PX };
    let note_under = note_near(&layout.notes, local.x, local.y, char_w, line_h, finger);
    let y_cursor_under = y_cursor_at(layout, local, grab_px);

    if response.double_clicked()
        && let Some(idx) = note_under
        && let Some(note) = state.analysis.notes.get(idx)
    {
        state.extras.editing_note = Some((idx, note.text.clone()));
        let id = note_editor_id(response);
        ui.memory_mut(|m| m.request_focus(id));
        return true;
    }

    if response.drag_started_by(PointerButton::Primary) {
        // What was under the press, not under the pointer once it is a drag.
        let pressed = ui
            .input(|i| i.pointer.press_origin())
            .map_or(local, |p| p - origin.to_vec2());
        if let Some(idx) = note_near(&layout.notes, pressed.x, pressed.y, char_w, line_h, finger) {
            state.begin_drag_undo();
            state.extras.dragging_note = Some(idx);
            state.extras.note_grab_offset = layout
                .notes
                .iter()
                .find(|n| n.source == idx)
                .map_or(Vec2::ZERO, |n| Pos2::new(n.x_px, n.y_px) - pressed);
        } else if let Some(label) = y_cursor_at(layout, pressed, grab_px) {
            state.begin_drag_undo();
            state.extras.dragging_y_cursor = Some(label);
        }
    }

    if let Some(label) = state.extras.dragging_y_cursor {
        if response.dragged_by(PointerButton::Primary) {
            drag_y_cursor(state, layout, mappings, label, local.y);
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if response.drag_stopped() {
            state.extras.dragging_y_cursor = None;
            state.end_drag_undo();
        }
        return true;
    }

    if let Some(idx) = state.extras.dragging_note {
        if response.dragged_by(PointerButton::Primary) {
            let grabbed = pos + state.extras.note_grab_offset;
            drag_note(state, layout, origin, idx, grabbed);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if response.drag_stopped() {
            state.extras.dragging_note = None;
            state.end_drag_undo();
        }
        return true;
    }

    if response.hovered() {
        if note_under.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        } else if y_cursor_under.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
    }

    if response.clicked_by(PointerButton::Primary) {
        return pick_family_curve(dataset, state, layout, local);
    }
    false
}

/// The note under a press: on a phone, within a 44 pt handle around its text or its point.
fn note_near(
    notes: &[ferrosignal::LayoutNote],
    x: f32,
    y: f32,
    char_w: f32,
    line_h: f32,
    finger: bool,
) -> Option<usize> {
    note_at(notes, x, y, char_w, line_h).or_else(|| {
        finger
            .then(|| {
                notes.iter().rev().find_map(|note| {
                    let width = note.text.chars().count() as f32 * char_w;
                    let text = Rect::from_min_max(
                        Pos2::new(note.text_x, note.text_y - line_h),
                        Pos2::new(note.text_x + width, note.text_y),
                    );
                    let handle = Rect::from_center_size(
                        text.center(),
                        text.size().max(Vec2::splat(44.0)) + Vec2::splat(8.0),
                    );
                    let near_point = (x - note.x_px).hypot(y - note.y_px) <= 22.0;
                    (handle.contains(Pos2::new(x, y)) || near_point).then_some(note.source)
                })
            })
            .flatten()
    })
}

/// Place cursors that were just switched on at a third and two thirds of their pane.
fn seed_y_cursors(
    ui: &Ui,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
) {
    let Some(cursors) = state.extras.y_cursors.as_mut() else {
        return;
    };
    if cursors.a.is_finite() && cursors.b.is_finite() {
        return;
    }
    let Some(pane) = mappings
        .iter()
        .position(|m| m.ui_pane_idx == cursors.ui_pane)
        .and_then(|lp| layout.panes.get(lp))
    else {
        return;
    };
    let at = |share: f32| pane_value_at(pane, pane.rect.y + pane.rect.h * share);
    if let (Some(a), Some(b)) = (at(2.0 / 3.0), at(1.0 / 3.0)) {
        cursors.a = a;
        cursors.b = b;
        ui.ctx().request_repaint();
    }
}

/// The label of the horizontal cursor under `local`, in plot pixels.
fn y_cursor_at(layout: &PlotLayout, local: Pos2, grab_px: f32) -> Option<&'static str> {
    layout.panes.iter().find_map(|pane| {
        let inside = local.x >= pane.rect.x && local.x <= pane.rect.right();
        inside
            .then(|| {
                pane.y_cursors
                    .iter()
                    .find(|c| (c.y_px - local.y).abs() <= grab_px)
                    .map(|c| c.label)
            })
            .flatten()
    })
}

fn drag_y_cursor(
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    label: &str,
    local_y: f32,
) {
    let Some(cursors) = state.extras.y_cursors.as_mut() else {
        return;
    };
    let Some(pane) = mappings
        .iter()
        .position(|m| m.ui_pane_idx == cursors.ui_pane)
        .and_then(|lp| layout.panes.get(lp))
    else {
        return;
    };
    let y = local_y.clamp(pane.rect.y, pane.rect.bottom());
    if let Some(value) = pane_value_at(pane, y) {
        if label == "A" {
            cursors.a = value;
        } else {
            cursors.b = value;
        }
    }
}

fn drag_note(
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    origin: Pos2,
    idx: usize,
    pos: Pos2,
) {
    // Notes sit on trace panes only, where X is the shared time or frequency axis.
    let Some((lp, pane)) = layout.panes.iter().enumerate().find(|(_, p)| {
        p.lanes.is_empty() && p.own_x.is_none() && to_egui_rect(origin, p.rect).contains(pos)
    }) else {
        return;
    };
    let (Some(x), Some(y)) = (
        domain_x_at_screen(pos.x, origin.x, layout),
        pane_value_at(pane, pos.y - origin.y),
    ) else {
        return;
    };
    if let Some(note) = state.analysis.notes.get_mut(idx) {
        note.move_to(lp, x, y);
    }
}

/// Pick the sweep family curve under a click, or clear the pick on a click away from every
/// curve. Returns `true` when a curve was picked.
fn pick_family_curve(
    dataset: &WaveformDataset,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    local: Pos2,
) -> bool {
    let overlay = state.effective_overlay_plots(dataset);
    let Some(family) = sweep_family(dataset, &overlay) else {
        return false;
    };
    let Some(pane) = layout.panes.iter().find(|p| {
        local.x >= p.rect.x
            && local.x <= p.rect.right()
            && local.y >= p.rect.y
            && local.y <= p.rect.bottom()
    }) else {
        return false;
    };
    let picked = nearest_polyline(pane, local.x, local.y, PICK_PX)
        .and_then(|i| pane.polylines.get(i))
        .and_then(|poly| {
            let open = poly.label.rfind('[')?;
            let tag = poly.label.get(open + 1..)?.strip_suffix(']')?;
            (0..family.members.len())
                .find(|&rank| family.legend(rank).as_deref() == Some(tag))
                .and_then(|rank| family.members.get(rank))
                .map(|m| m.plot_index)
        });
    match picked {
        Some(plot_index) => {
            state.extras.family_pick =
                (state.extras.family_pick != Some(plot_index)).then_some(plot_index);
            true
        }
        None => {
            state.extras.family_pick = None;
            false
        }
    }
}

/// Show the in-place editor for the note being edited, over its text. Enter or a click
/// away keeps the new text; Escape drops it.
pub fn show_note_editor(
    ui: &mut Ui,
    response: &Response,
    origin: Pos2,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    font_size: f32,
) {
    let Some((idx, mut text)) = state.extras.editing_note.take() else {
        return;
    };
    let Some(note) = layout.notes.iter().find(|n| n.source == idx) else {
        return;
    };
    let (_, line_h) = note_metrics(font_size);
    let at = Pos2::new(
        origin.x + note.text_x - 4.0,
        origin.y + note.text_y - line_h - 4.0,
    );
    let rect = Rect::from_min_size(at, Vec2::new(220.0, line_h + 8.0));
    let id = note_editor_id(response);
    let edit = ui.put(rect, TextEdit::singleline(&mut text).id(id));
    let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if escaped {
        return;
    }
    if edit.lost_focus() {
        let trimmed = text.trim();
        let changed = !trimmed.is_empty()
            && state
                .analysis
                .notes
                .get(idx)
                .is_some_and(|n| n.text != trimmed);
        if changed {
            state.push_undo_snapshot();
        }
        if let Some(n) = state.analysis.notes.get_mut(idx) {
            n.set_text(&text);
        }
        return;
    }
    state.extras.editing_note = Some((idx, text));
}
