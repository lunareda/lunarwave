// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive pointer handling for LunarWave: 2D box zoom (X+Y), middle/Space/Alt/trackpad
//! pan, cursor-anchored X/Y scroll zoom, direct cursor snapping/dragging, and
//! zone detection for right-click context menus.

pub mod drag;
pub mod keys;
pub mod trace_drag;

use egui::{CursorIcon, Key, PointerButton, Pos2, Rect, Vec2};
use lunarwave::{LayoutPane, Plot, PlotLayout, PlotRect, ScaleMode};

use crate::analysis::ActiveCursor;
use crate::interact::keys::{place_note, snap_cursor};
use crate::menus::ContextZone;
use crate::state::WaveformUiState;
use crate::state::dialog::AxisEditDialog;
use crate::state::phone::CURSOR_GRAB;

/// Links a rendered [`lunarwave::LayoutPane`] back to [`WaveformUiState::panes`].
#[derive(Debug, Clone)]
pub struct PaneMapping {
    pub ui_pane_idx: usize,
    pub is_phase_pane: bool,
    pub is_bode_overlay: bool,
    pub has_complex: bool,
    /// `(trace_config_idx)` aligned with `layout_pane.polylines` when lengths match.
    pub trace_indices: Vec<usize>,
}

/// Interactive chip/header/lane hit regions computed during one paint frame.
#[derive(Debug, Default)]
pub struct PaintHitRegions {
    pub legend_chips: Vec<(Rect, usize, usize)>,
    pub lane_labels: Vec<(Rect, usize, usize)>,
    pub interactive_rects: Vec<Rect>,
}

#[inline]
pub fn to_egui_rect(origin: Pos2, r: PlotRect) -> Rect {
    Rect::from_min_size(
        Pos2::new(origin.x + r.x, origin.y + r.y),
        Vec2::new(r.w, r.h),
    )
}

pub fn domain_x_at_screen(screen_x: f32, origin_x: f32, layout: &PlotLayout) -> Option<f64> {
    let first_pane = layout.panes.first()?;
    let left = origin_x + first_pane.rect.x;
    let w = first_pane.rect.w;
    if w <= 1.0 || !screen_x.is_finite() {
        return None;
    }
    let u = f64::from((screen_x - left) / w).clamp(0.0, 1.0);
    match layout.x_scale {
        ScaleMode::Linear => {
            let x = layout.x_min + u * (layout.x_max - layout.x_min);
            x.is_finite().then_some(x)
        }
        ScaleMode::Log10 => {
            if layout.x_min <= 0.0 || layout.x_max <= 0.0 {
                return None;
            }
            let lmin = layout.x_min.log10();
            let lmax = layout.x_max.log10();
            let x = 10_f64.powf(lmin + u * (lmax - lmin));
            x.is_finite().then_some(x)
        }
    }
}

/// The X-Y pane whose own horizontal axis is at `pos`: over the pane or over the labels under it.
pub fn xy_pane_at(pos: Pos2, origin: Pos2, layout: &PlotLayout) -> Option<usize> {
    let local = pos - origin.to_vec2();
    let idx = layout.panes.iter().rposition(|p| local.y >= p.rect.y)?;
    let pane = layout.panes.get(idx)?;
    (pane.own_x.is_some() && local.x >= pane.rect.x && local.x <= pane.rect.right()).then_some(idx)
}

/// How far the pointer may be from an X-Y curve to read it.
pub(crate) const CURVE_REACH: f32 = 30.0;

/// The place on the shared X axis under `pos`. In an X-Y pane that is where the curve next to the
/// pointer is at that time, and nothing away from every curve.
pub fn shared_x_at(pos: Pos2, origin: Pos2, layout: &PlotLayout) -> Option<f64> {
    let Some(idx) = xy_pane_at(pos, origin, layout) else {
        return domain_x_at_screen(pos.x, origin.x, layout);
    };
    let local = pos - origin.to_vec2();
    let hit = layout
        .panes
        .get(idx)?
        .nearest_on_curve(local.x, local.y, CURVE_REACH)?;
    Some(hit.point.x)
}

/// The value along an X-Y pane's own axis at `screen_x`.
pub(crate) fn own_x_at_screen(screen_x: f32, origin_x: f32, pane: &LayoutPane) -> Option<f64> {
    let own = pane.own_x.as_ref()?;
    if pane.rect.w <= 1.0 || !screen_x.is_finite() {
        return None;
    }
    let u = f64::from((screen_x - origin_x - pane.rect.x) / pane.rect.w).clamp(0.0, 1.0);
    Some(own.min + u * (own.max - own.min))
}

/// Show `lo` to `hi` of the own axis of X-Y pane `lp_idx`, unless that is too narrow to tell apart.
fn set_own_x_range(
    state: &mut WaveformUiState,
    mappings: &[PaneMapping],
    lp_idx: usize,
    lo: f64,
    hi: f64,
) {
    let narrowest = lo.abs().max(hi.abs()) * 1e-12;
    if let Some(range) = clamp_axis_range(lo, hi, ScaleMode::Linear)
        && hi - lo > narrowest.max(1e-18)
        && let Some(pane) = mappings
            .get(lp_idx)
            .and_then(|m| state.panes.get_mut(m.ui_pane_idx))
    {
        pane.own_x_range = Some(range);
    }
}

/// Zoom the own axis of X-Y pane `lp_idx` around `u`, a share of its width.
pub(crate) fn zoom_own_x(
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    lp_idx: usize,
    u: f64,
    factor: f64,
) {
    if let Some(own) = layout.panes.get(lp_idx).and_then(|p| p.own_x.as_ref()) {
        let span = own.max - own.min;
        let anchor = own.min + u.clamp(0.0, 1.0) * span;
        let lo = anchor - (anchor - own.min) * factor;
        let hi = anchor + (own.max - anchor) * factor;
        set_own_x_range(state, mappings, lp_idx, lo, hi);
    }
}

/// Move the view of the own axis of X-Y pane `lp_idx` by `share` of its width.
pub(crate) fn pan_own_x(
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    lp_idx: usize,
    share: f64,
) {
    if let Some(own) = layout.panes.get(lp_idx).and_then(|p| p.own_x.as_ref()) {
        let shift = (own.max - own.min) * share;
        set_own_x_range(state, mappings, lp_idx, own.min + shift, own.max + shift);
    }
}

fn domain_y_at_screen(
    screen_y: f32,
    pane_rect: Rect,
    y_min: f64,
    y_max: f64,
    scale: ScaleMode,
) -> Option<f64> {
    if pane_rect.height() <= 1.0 || !screen_y.is_finite() {
        return None;
    }
    let v = f64::from((pane_rect.bottom() - screen_y) / pane_rect.height()).clamp(0.0, 1.0);
    match scale {
        ScaleMode::Linear => {
            let y = y_min + v * (y_max - y_min);
            y.is_finite().then_some(y)
        }
        ScaleMode::Log10 => {
            if y_min <= 0.0 || y_max <= 0.0 {
                return None;
            }
            let lmin = y_min.log10();
            let lmax = y_max.log10();
            let y = 10_f64.powf(lmin + v * (lmax - lmin));
            y.is_finite().then_some(y)
        }
    }
}

fn clamp_axis_range(lo: f64, hi: f64, scale: ScaleMode) -> Option<(f64, f64)> {
    if !lo.is_finite() || !hi.is_finite() || hi <= lo {
        return None;
    }
    if scale == ScaleMode::Log10 && (lo <= 0.0 || hi <= 0.0) {
        return None;
    }
    Some((lo, hi))
}

/// Determine which semantic zone (`Pane`, `LeftYAxis`, `RightYAxis`, `XAxis`, `TraceChip`)
/// sits under `pos` for context-menu dispatch.
pub fn detect_context_zone(
    pos: Pos2,
    origin: Pos2,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    regions: &PaintHitRegions,
) -> ContextZone {
    for &(chip_rect, ui_pane_idx, trace_idx) in &regions.legend_chips {
        if chip_rect.contains(pos) {
            return ContextZone::TraceChip {
                pane_idx: ui_pane_idx,
                trace_idx,
            };
        }
    }

    if let Some(last) = layout.panes.last() {
        let last_rect = to_egui_rect(origin, last.rect);
        if pos.y > last_rect.bottom()
            && pos.x >= last_rect.left() - 10.0
            && pos.x <= last_rect.right() + 10.0
        {
            return ContextZone::XAxis;
        }
    }

    for (lp_idx, pane) in layout.panes.iter().enumerate() {
        let pr = to_egui_rect(origin, pane.rect);
        if pos.y >= pr.top() - 12.0 && pos.y <= pr.bottom() + 8.0 {
            let ui_pane_idx = mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx);
            if pos.x < pr.left() {
                return ContextZone::LeftYAxis(ui_pane_idx);
            }
            if pos.x > pr.right() && pane.right_y.is_some() {
                return ContextZone::RightYAxis(ui_pane_idx);
            }
            return ContextZone::Pane(ui_pane_idx);
        }
    }

    ContextZone::Pane(0)
}

#[allow(clippy::too_many_arguments)]
pub fn process_waveform_interactions(
    ui: &egui::Ui,
    response: &egui::Response,
    origin: Pos2,
    plot: &Plot,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    regions: &PaintHitRegions,
) {
    if state.phone.on {
        process_phone_touch(ui, response, origin, plot, state, layout, mappings, regions);
        return;
    }
    let wants_kb = ui.ctx().wants_keyboard_input();
    let (shift_held, alt_held, space_down, primary_down, esc_pressed) = ui.input(|i| {
        (
            i.modifiers.shift,
            i.modifiers.alt,
            i.key_down(Key::Space),
            i.pointer.primary_down(),
            i.key_pressed(Key::Escape),
        )
    });
    let space_held = !wants_kb && space_down;
    let pan_mod_held = alt_held || space_held;
    if !primary_down {
        state.extras.box_zoom_cancelled = false;
    }
    let pointer_pos = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos());

    if response.double_clicked() {
        if let Some(pos) = pointer_pos {
            // On the labels of an X-Y pane's own axis: show all of that axis.
            if let Some(idx) = xy_pane_at(pos, origin, layout)
                && let Some(pane) = layout.panes.get(idx)
                && pos.y > origin.y + pane.rect.bottom()
            {
                state.push_undo_snapshot();
                if let Some(p) = mappings
                    .get(idx)
                    .and_then(|m| state.panes.get_mut(m.ui_pane_idx))
                {
                    p.own_x_range = None;
                }
                return;
            }
            match detect_context_zone(pos, origin, layout, mappings, regions) {
                ContextZone::TraceChip {
                    pane_idx,
                    trace_idx,
                } => {
                    if let Some(trace) = state
                        .panes
                        .get(pane_idx)
                        .and_then(|p| p.traces.get(trace_idx))
                    {
                        state.axis_dialog =
                            Some(AxisEditDialog::for_edit_trace(pane_idx, trace_idx, trace));
                    }
                    return;
                }
                ContextZone::XAxis => {
                    let eff_scale = state.x_scale_override.unwrap_or(plot.default_x_scale);
                    state.axis_dialog = Some(AxisEditDialog::for_x_axis(
                        state.x_range,
                        state.x_tick_step,
                        eff_scale,
                    ));
                    return;
                }
                ContextZone::LeftYAxis(pane_idx) => {
                    let is_lanes = state
                        .panes
                        .get(pane_idx)
                        .is_some_and(|p| matches!(p.mode, lunarwave::PaneMode::Lanes { .. }));
                    if shift_held || is_lanes {
                        state.push_undo_snapshot();
                        if let Some(p) = state.panes.get_mut(pane_idx) {
                            p.y_range = None;
                            p.y_tick_step = None;
                        }
                    } else if let Some(pane) = state.panes.get(pane_idx) {
                        state.axis_dialog = Some(AxisEditDialog::for_left_y(
                            pane_idx,
                            pane.y_range,
                            pane.y_tick_step,
                            pane.y_scale,
                        ));
                    }
                    return;
                }
                ContextZone::RightYAxis(pane_idx) => {
                    if shift_held {
                        state.push_undo_snapshot();
                        if let Some(p) = state.panes.get_mut(pane_idx) {
                            p.right_y_range = None;
                            p.right_y_tick_step = None;
                        }
                    } else if let Some(pane) = state.panes.get(pane_idx) {
                        state.axis_dialog = Some(AxisEditDialog::for_right_y(
                            pane_idx,
                            pane.right_y_range,
                            pane.right_y_tick_step,
                        ));
                    }
                    return;
                }
                ContextZone::Pane(_) => {}
            }
        }
        state.reset_all_zoom();
        state.box_zoom_start = None;
        state.dragging_cursor = None;
        return;
    }

    // Middle-click on a legend chip solos/unsolos that trace.
    if response.middle_clicked()
        && let Some(pos) = pointer_pos
        && let Some(&(_, ui_pane_idx, trace_idx)) = regions
            .legend_chips
            .iter()
            .find(|(chip_rect, _, _)| chip_rect.contains(pos))
    {
        state.solo_trace(ui_pane_idx, trace_idx);
        return;
    }

    // 1. Primary click without drag: select active pane, legend chip swatch/solo/cursor attach, or cursor jump.
    if response.clicked_by(PointerButton::Primary)
        && let Some(pos) = pointer_pos
    {
        if let Some(lp_idx) = layout
            .panes
            .iter()
            .position(|p| to_egui_rect(origin, p.rect).contains(pos))
        {
            let ui_pane_idx = mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx);
            state.select_pane(ui_pane_idx);
            // Notes sit at a place on the shared X axis, which an X-Y pane does not show.
            if state.analysis.placing_note
                && layout.panes.get(lp_idx).is_some_and(|p| p.own_x.is_some())
            {
                return;
            }
            if state.analysis.placing_note
                && let Some(pane) = layout.panes.get(lp_idx)
                && let Some(x_val) = domain_x_at_screen(pos.x, origin.x, layout)
                && let Some(y_val) = domain_y_at_screen(
                    pos.y,
                    to_egui_rect(origin, pane.rect),
                    pane.y_min,
                    pane.y_max,
                    pane.y_scale,
                )
            {
                place_note(state, lp_idx, ui_pane_idx, x_val, y_val);
                return;
            }
        }

        for &(chip_rect, ui_pane_idx, trace_idx) in &regions.legend_chips {
            if chip_rect.contains(pos) {
                if alt_held {
                    state.solo_trace(ui_pane_idx, trace_idx);
                    return;
                }
                if !shift_held && pos.x <= chip_rect.left() + 14.0 {
                    state.toggle_trace_visibility(ui_pane_idx, trace_idx);
                    return;
                }
                state.extras.selected_trace = Some((ui_pane_idx, trace_idx));
                if let Some(expr) = state
                    .panes
                    .get(ui_pane_idx)
                    .and_then(|p| p.traces.get(trace_idx))
                    .map(|t| t.expr.clone())
                {
                    let cursor_lbl = if shift_held { "B" } else { "A" };
                    if !state.cursors_enabled {
                        state.enable_cursors(plot);
                    }
                    state.attach_cursor(cursor_lbl, &expr);
                    return;
                }
            }
        }
        state.extras.selected_trace = None;

        if state.cursors_enabled
            && !regions.interactive_rects.iter().any(|r| r.contains(pos))
            && let Some(x_val) = shared_x_at(pos, origin, layout)
        {
            state.push_undo_snapshot();
            let label = if shift_held {
                state.cursor_b = x_val;
                "B"
            } else {
                let da = (x_val - state.cursor_a).abs();
                let db = (x_val - state.cursor_b).abs();
                if da <= db {
                    state.cursor_a = x_val;
                    "A"
                } else {
                    state.cursor_b = x_val;
                    "B"
                }
            };
            snap_cursor(state, plot, label);
            return;
        }
    }

    // 2. Drag start: cursor handle within ±10px, or 2D box-zoom on primary drag.
    // Test where the press was, not where the pointer is once egui calls it a
    // drag: a quick pull is well past a cursor line by then.
    let press_origin = ui.input(|i| i.pointer.press_origin()).or(pointer_pos);
    let cursor_grab_px = if state.large_targets { 16.0 } else { 10.0 };
    if response.drag_started_by(PointerButton::Primary)
        && let Some(pos) = press_origin
        && !regions.interactive_rects.iter().any(|r| r.contains(pos))
    {
        if !pan_mod_held
            && state.cursors_enabled
            && xy_pane_at(pos, origin, layout).is_none()
            && let Some(hit_cursor) = layout.cursors.iter().find_map(|c| {
                let cx = origin.x + c.x_px;
                ((pos.x - cx).abs() <= cursor_grab_px).then_some(c.label)
            })
        {
            state.begin_drag_undo();
            state.dragging_cursor = Some(hit_cursor);
        } else if !pan_mod_held
            && !state.extras.box_zoom_cancelled
            && let Some(lp_idx) = layout
                .panes
                .iter()
                .position(|p| to_egui_rect(origin, p.rect).contains(pos))
        {
            state.box_zoom_start = Some((lp_idx, pos));
        }
    }

    if let Some(label) = state.dragging_cursor {
        if response.dragged_by(PointerButton::Primary)
            && let Some(pos) = pointer_pos
            && let Some(x_val) = domain_x_at_screen(pos.x, origin.x, layout)
        {
            if label == "A" {
                state.cursor_a = x_val;
            } else {
                state.cursor_b = x_val;
            }
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if response.drag_stopped() {
            state.dragging_cursor = None;
            snap_cursor(state, plot, label);
            state.end_drag_undo();
        }
        return;
    }

    // 3. 2D Box Zoom (X + Y on the started pane); Esc cancels, holding Space/Alt switches to pan.
    if let Some((lp_idx, start)) = state.box_zoom_start {
        if esc_pressed {
            state.box_zoom_start = None;
            state.extras.box_zoom_cancelled = true;
            return;
        }
        if pan_mod_held && response.dragged_by(PointerButton::Primary) {
            state.box_zoom_start = None;
            state.extras.pan_pane = Some(lp_idx);
        } else {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            if response.drag_stopped() {
                if let Some(end) = pointer_pos
                    && let Some(pane) = layout.panes.get(lp_idx)
                {
                    let pane_rect = to_egui_rect(origin, pane.rect);
                    let dx = (end.x - start.x).abs();
                    let dy = (end.y - start.y).abs();
                    if dx >= 6.0 || dy >= 6.0 {
                        state.push_zoom_snapshot();
                        if pane.own_x.is_some() {
                            if dx >= 6.0
                                && let (Some(x0), Some(x1)) = (
                                    own_x_at_screen(start.x, origin.x, pane),
                                    own_x_at_screen(end.x, origin.x, pane),
                                )
                            {
                                set_own_x_range(state, mappings, lp_idx, x0.min(x1), x0.max(x1));
                            }
                        } else if dx >= 6.0
                            && let (Some(x0), Some(x1)) = (
                                domain_x_at_screen(start.x, origin.x, layout),
                                domain_x_at_screen(end.x, origin.x, layout),
                            )
                        {
                            let (lo, hi) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
                            if let Some(range) = clamp_axis_range(lo, hi, layout.x_scale) {
                                state.x_range = Some(range);
                            }
                        }
                        if dy >= 6.0
                            && let Some(map) = mappings.get(lp_idx)
                            && let Some(ui_pane) = state.panes.get_mut(map.ui_pane_idx)
                        {
                            let y0 = domain_y_at_screen(
                                start.y,
                                pane_rect,
                                pane.y_min,
                                pane.y_max,
                                pane.y_scale,
                            );
                            let y1 = domain_y_at_screen(
                                end.y,
                                pane_rect,
                                pane.y_min,
                                pane.y_max,
                                pane.y_scale,
                            );
                            if let (Some(a), Some(b)) = (y0, y1) {
                                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                                if let Some(yr) = clamp_axis_range(lo, hi, pane.y_scale) {
                                    if map.is_phase_pane {
                                        ui_pane.right_y_range = Some(yr);
                                    } else {
                                        ui_pane.y_range = Some(yr);
                                    }
                                }
                            }
                            if map.is_bode_overlay
                                && let Some(ra) = &pane.right_y
                            {
                                let r0 = domain_y_at_screen(
                                    start.y, pane_rect, ra.y_min, ra.y_max, ra.y_scale,
                                );
                                let r1 = domain_y_at_screen(
                                    end.y, pane_rect, ra.y_min, ra.y_max, ra.y_scale,
                                );
                                if let (Some(a), Some(b)) = (r0, r1) {
                                    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                                    if let Some(rr) = clamp_axis_range(lo, hi, ra.y_scale) {
                                        ui_pane.right_y_range = Some(rr);
                                    }
                                }
                            }
                        }
                    }
                }
                state.box_zoom_start = None;
            }
            return;
        }
    }

    // 4. Right-drag, Middle-drag, Space+Primary-drag, or Alt+Primary-drag = pan X and Y freely.
    // Right-click without dragging still opens the zone-aware context menu.
    let pan_active = response.dragged_by(PointerButton::Secondary)
        || response.dragged_by(PointerButton::Middle)
        || (response.dragged_by(PointerButton::Primary) && pan_mod_held);
    if pan_active {
        if state.extras.pan_pane.is_none() {
            state.extras.pan_pane = press_origin.and_then(|pos| {
                layout
                    .panes
                    .iter()
                    .position(|p| to_egui_rect(origin, p.rect).contains(pos))
            });
        }
        state.begin_drag_undo();
        let delta = response.drag_delta();
        let xy = state
            .extras
            .pan_pane
            .filter(|&idx| layout.panes.get(idx).is_some_and(|p| p.own_x.is_some()));
        pan_x_by_pixels(delta.x, xy, state, layout, mappings);
        if delta.y.abs() > 0.0
            && let Some(lp_idx) = state.extras.pan_pane
        {
            pan_y_by_pixels(delta.y, lp_idx, state, layout, mappings);
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else {
        if response.drag_stopped() {
            state.extras.pan_pane = None;
            state.end_drag_undo();
        } else if !response.dragged() {
            state.extras.pan_pane = None;
        }
        if response.hovered() && pan_mod_held {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }

    // 5. Scroll / Pinch = X-zoom (Shift+Scroll = Y-zoom, horizontal trackpad scroll = X-pan).
    scroll_zoom(ui, response, origin, state, layout, mappings, shift_held);
}

/// Wheel and trackpad zoom and pan: X zoom at the pointer (Shift for Y), sideways scroll pans X.
#[allow(clippy::too_many_arguments)]
fn scroll_zoom(
    ui: &egui::Ui,
    response: &egui::Response,
    origin: Pos2,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    shift_held: bool,
) {
    if response.hovered()
        && let Some(first_pane) = layout.panes.first()
        && let Some(hover) = response.hover_pos()
    {
        let (scroll_delta, pinch, now_secs) =
            ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.time));
        let pinching = (pinch - 1.0).abs() > 0.002;
        // Dominant-axis lock: a mostly-horizontal two-finger swipe pans X without letting
        // minor vertical finger wobble overwrite the pan with a simultaneous X-zoom.
        if !pinching
            && !shift_held
            && scroll_delta.x.abs() > 1.0
            && scroll_delta.x.abs() >= scroll_delta.y.abs()
        {
            state.push_gesture_snapshot(now_secs);
            let xy = xy_pane_at(hover, origin, layout);
            pan_x_by_pixels(scroll_delta.x, xy, state, layout, mappings);
            return;
        }

        let zoom_factor = if pinching {
            Some((1.0 / f64::from(pinch)).clamp(0.4, 2.5))
        } else if scroll_delta.y.abs() > 0.5 {
            Some((f64::from(-scroll_delta.y) * 0.0025).exp().clamp(0.5, 2.0))
        } else {
            None
        };

        if let Some(factor) = zoom_factor {
            let left_y_pane = layout.panes.iter().position(|p| {
                let pr = to_egui_rect(origin, p.rect);
                hover.x < pr.left() && hover.y >= pr.top() && hover.y <= pr.bottom()
            });
            let right_y_pane = layout.panes.iter().position(|p| {
                let pr = to_egui_rect(origin, p.rect);
                p.right_y.is_some()
                    && hover.x > pr.right()
                    && hover.y >= pr.top()
                    && hover.y <= pr.bottom()
            });
            if let Some(lp_idx) = right_y_pane {
                state.push_gesture_snapshot(now_secs);
                zoom_right_y_at_cursor(hover.y, factor, origin, lp_idx, state, layout, mappings);
            } else if let Some(lp_idx) = left_y_pane {
                state.push_gesture_snapshot(now_secs);
                zoom_y_at_cursor(hover.y, factor, origin, lp_idx, state, layout, mappings);
            } else if shift_held {
                if let Some(lp_idx) = layout
                    .panes
                    .iter()
                    .position(|p| to_egui_rect(origin, p.rect).contains(hover))
                {
                    state.push_gesture_snapshot(now_secs);
                    zoom_y_at_cursor(hover.y, factor, origin, lp_idx, state, layout, mappings);
                }
            } else if first_pane.rect.w > 1.0 {
                state.push_gesture_snapshot(now_secs);
                zoom_x_at_cursor(
                    hover,
                    factor,
                    origin,
                    first_pane.rect,
                    state,
                    layout,
                    mappings,
                );
            }
        }
    }
}

/// A phone's plot gestures: two fingers pinch to zoom X and pan it, one finger pans or drags a
/// cursor by its 44 pt handle, and taps place cursor A, then B. A long press opens the trace or
/// pane menu (see `paint`), and wheel zoom still works for a narrow desktop window.
#[allow(clippy::too_many_arguments)]
fn process_phone_touch(
    ui: &egui::Ui,
    response: &egui::Response,
    origin: Pos2,
    plot: &Plot,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    regions: &PaintHitRegions,
) {
    let (multi, pressed) = ui.input(|i| (i.multi_touch(), i.pointer.any_pressed()));
    // A new press starts a new gesture.
    if pressed && multi.is_none() {
        state.phone.two_fingers = false;
    }
    if let Some(multi) = multi
        && (state.phone.two_fingers || response.rect.contains(multi.center_pos))
    {
        if !state.phone.two_fingers {
            // Drop what the first finger started.
            state.phone.two_fingers = true;
            state.phone.panning = false;
            state.dragging_cursor = None;
        }
        state.push_gesture_snapshot(ui.input(|i| i.time));
        if multi.translation_delta.x.abs() > 0.0 {
            let xy = xy_pane_at(multi.center_pos, origin, layout);
            pan_x_by_pixels(multi.translation_delta.x, xy, state, layout, mappings);
        }
        if (multi.zoom_delta - 1.0).abs() > 0.0001
            && let Some(first) = layout.panes.first()
            && first.rect.w > 1.0
        {
            let factor = (1.0 / f64::from(multi.zoom_delta)).clamp(0.4, 2.5);
            zoom_x_at_cursor(
                multi.center_pos,
                factor,
                origin,
                first.rect,
                state,
                layout,
                mappings,
            );
        }
        return;
    }
    // The fingers are lifting after a pinch: that is no tap and no drag.
    if state.phone.two_fingers {
        return;
    }

    let pointer_pos = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos());
    if response.clicked_by(PointerButton::Primary)
        && let Some(pos) = pointer_pos
    {
        phone_tap(pos, origin, plot, state, layout, mappings, regions);
        return;
    }

    let press_origin = ui.input(|i| i.pointer.press_origin()).or(pointer_pos);
    if response.drag_started_by(PointerButton::Primary)
        && let Some(pos) = press_origin
        && !regions.interactive_rects.iter().any(|r| r.contains(pos))
    {
        let grabbed = (state.cursors_enabled && xy_pane_at(pos, origin, layout).is_none())
            .then(|| {
                layout
                    .cursors
                    .iter()
                    .map(|c| (c.label, (pos.x - (origin.x + c.x_px)).abs()))
                    .filter(|(_, d)| *d <= CURSOR_GRAB)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(label, _)| label)
            })
            .flatten();
        if let Some(label) = grabbed {
            state.begin_drag_undo();
            state.dragging_cursor = Some(label);
        } else {
            state.begin_drag_undo();
            state.phone.panning = true;
        }
    }

    if let Some(label) = state.dragging_cursor {
        if response.dragged_by(PointerButton::Primary)
            && let Some(pos) = pointer_pos
            && let Some(x_val) = domain_x_at_screen(pos.x, origin.x, layout)
        {
            if label == "A" {
                state.cursor_a = x_val;
            } else {
                state.cursor_b = x_val;
            }
        }
        if response.drag_stopped() {
            state.dragging_cursor = None;
            snap_cursor(state, plot, label);
            state.end_drag_undo();
        }
        return;
    }

    if state.phone.panning {
        if response.dragged_by(PointerButton::Primary) {
            let xy = press_origin.and_then(|pos| xy_pane_at(pos, origin, layout));
            pan_x_by_pixels(response.drag_delta().x, xy, state, layout, mappings);
        }
        if response.drag_stopped() || !response.dragged() {
            state.phone.panning = false;
            state.end_drag_undo();
        }
        return;
    }

    let shift_held = ui.input(|i| i.modifiers.shift);
    scroll_zoom(ui, response, origin, state, layout, mappings, shift_held);
}

/// A tap on a phone's plot: a note being placed, a trace's legend chip, or the next cursor.
fn phone_tap(
    pos: Pos2,
    origin: Pos2,
    plot: &Plot,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    regions: &PaintHitRegions,
) {
    if let Some(lp_idx) = layout
        .panes
        .iter()
        .position(|p| to_egui_rect(origin, p.rect).contains(pos))
    {
        let ui_pane_idx = mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx);
        state.select_pane(ui_pane_idx);
        if state.analysis.placing_note
            && layout.panes.get(lp_idx).is_some_and(|p| p.own_x.is_some())
        {
            return;
        }
        if state.analysis.placing_note
            && let Some(pane) = layout.panes.get(lp_idx)
            && let Some(x_val) = domain_x_at_screen(pos.x, origin.x, layout)
            && let Some(y_val) = domain_y_at_screen(
                pos.y,
                to_egui_rect(origin, pane.rect),
                pane.y_min,
                pane.y_max,
                pane.y_scale,
            )
        {
            place_note(state, lp_idx, ui_pane_idx, x_val, y_val);
            return;
        }
    }
    let next = if state.phone.next_is_b { "B" } else { "A" };
    for &(chip_rect, ui_pane_idx, trace_idx) in &regions.legend_chips {
        if chip_rect.contains(pos)
            && let Some(expr) = state
                .panes
                .get(ui_pane_idx)
                .and_then(|p| p.traces.get(trace_idx))
                .map(|t| t.expr.clone())
        {
            state.attach_cursor(next, &expr);
            return;
        }
    }
    if regions.interactive_rects.iter().any(|r| r.contains(pos)) {
        return;
    }
    let Some(x_val) = shared_x_at(pos, origin, layout) else {
        return;
    };
    state.push_undo_snapshot();
    let label = if state.cursors_enabled {
        next
    } else {
        state.cursors_enabled = true;
        state.reset_cursors_to_plot(plot);
        "A"
    };
    if label == "A" {
        state.cursor_a = x_val;
        state.analysis.active_cursor = ActiveCursor::A;
    } else {
        state.cursor_b = x_val;
        state.analysis.active_cursor = ActiveCursor::B;
    }
    state.phone.next_is_b = label == "A";
    snap_cursor(state, plot, label);
}

/// Pan the X axis: the own axis of X-Y pane `xy`, otherwise the shared one.
fn pan_x_by_pixels(
    dx_px: f32,
    xy: Option<usize>,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
) {
    let Some(first_pane) = layout.panes.first() else {
        return;
    };
    let w = first_pane.rect.w;
    if dx_px.abs() <= 0.0 || w <= 1.0 {
        return;
    }
    let frac = f64::from(-dx_px / w);
    if let Some(lp_idx) = xy {
        pan_own_x(state, layout, mappings, lp_idx, frac);
        return;
    }
    match layout.x_scale {
        ScaleMode::Linear => {
            let span = layout.x_max - layout.x_min;
            let shift = frac * span;
            let lo = layout.x_min + shift;
            let hi = layout.x_max + shift;
            if let Some(range) = clamp_axis_range(lo, hi, ScaleMode::Linear) {
                state.x_range = Some(range);
            }
        }
        ScaleMode::Log10 if layout.x_min > 0.0 && layout.x_max > 0.0 => {
            let lmin = layout.x_min.log10();
            let lmax = layout.x_max.log10();
            let shift = frac * (lmax - lmin);
            let lo = 10_f64.powf(lmin + shift);
            let hi = 10_f64.powf(lmax + shift);
            if let Some(range) = clamp_axis_range(lo, hi, ScaleMode::Log10) {
                state.x_range = Some(range);
            }
        }
        ScaleMode::Log10 => {}
    }
}

fn pan_y_by_pixels(
    dy_px: f32,
    lp_idx: usize,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
) {
    let (Some(pane), Some(map)) = (layout.panes.get(lp_idx), mappings.get(lp_idx)) else {
        return;
    };
    let Some(ui_pane) = state.panes.get_mut(map.ui_pane_idx) else {
        return;
    };
    if pane.rect.h <= 1.0 {
        return;
    }
    let frac = f64::from(dy_px / pane.rect.h);
    let new_range = pan_axis_range(pane.y_min, pane.y_max, pane.y_scale, frac);
    if let Some(r) = new_range {
        if map.is_phase_pane {
            ui_pane.right_y_range = Some(r);
        } else {
            ui_pane.y_range = Some(r);
        }
    }
    if map.is_bode_overlay
        && let Some(ra) = &pane.right_y
        && let Some(rr) = pan_axis_range(ra.y_min, ra.y_max, ra.y_scale, frac)
    {
        ui_pane.right_y_range = Some(rr);
    }
}

fn pan_axis_range(y_min: f64, y_max: f64, scale: ScaleMode, frac: f64) -> Option<(f64, f64)> {
    match scale {
        ScaleMode::Linear => {
            let shift = frac * (y_max - y_min);
            clamp_axis_range(y_min + shift, y_max + shift, ScaleMode::Linear)
        }
        ScaleMode::Log10 if y_min > 0.0 && y_max > 0.0 => {
            let l0 = y_min.log10();
            let l1 = y_max.log10();
            let shift = frac * (l1 - l0);
            clamp_axis_range(
                10_f64.powf(l0 + shift),
                10_f64.powf(l1 + shift),
                ScaleMode::Log10,
            )
        }
        ScaleMode::Log10 => None,
    }
}

/// Zoom the X axis under the pointer: an X-Y pane's own axis, otherwise the shared one.
fn zoom_x_at_cursor(
    hover: Pos2,
    factor: f64,
    origin: Pos2,
    pane_rect: PlotRect,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
) {
    let u = f64::from((hover.x - (origin.x + pane_rect.x)) / pane_rect.w).clamp(0.0, 1.0);
    if let Some(lp_idx) = xy_pane_at(hover, origin, layout) {
        zoom_own_x(state, layout, mappings, lp_idx, u, factor);
        return;
    }
    match layout.x_scale {
        ScaleMode::Linear => {
            let anchor = layout.x_min + u * (layout.x_max - layout.x_min);
            let new_span = (layout.x_max - layout.x_min) * factor;
            if new_span > 1e-18
                && let Some(range) = clamp_axis_range(
                    anchor - u * new_span,
                    anchor + (1.0 - u) * new_span,
                    ScaleMode::Linear,
                )
            {
                state.x_range = Some(range);
            }
        }
        ScaleMode::Log10 if layout.x_min > 0.0 && layout.x_max > 0.0 => {
            let lmin = layout.x_min.log10();
            let lmax = layout.x_max.log10();
            let anchor = lmin + u * (lmax - lmin);
            let new_span = (lmax - lmin) * factor;
            if new_span > 1e-6 {
                let lo = 10_f64.powf(anchor - u * new_span);
                let hi = 10_f64.powf(anchor + (1.0 - u) * new_span);
                if let Some(range) = clamp_axis_range(lo, hi, ScaleMode::Log10) {
                    state.x_range = Some(range);
                }
            }
        }
        ScaleMode::Log10 => {}
    }
}

fn zoom_y_at_cursor(
    hover_y: f32,
    factor: f64,
    origin: Pos2,
    lp_idx: usize,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
) {
    let (Some(pane), Some(map)) = (layout.panes.get(lp_idx), mappings.get(lp_idx)) else {
        return;
    };
    let Some(ui_pane) = state.panes.get_mut(map.ui_pane_idx) else {
        return;
    };
    let pr = to_egui_rect(origin, pane.rect);
    if pr.height() <= 1.0 {
        return;
    }
    let v = f64::from((pr.bottom() - hover_y) / pr.height()).clamp(0.0, 1.0);
    let new_range = match pane.y_scale {
        ScaleMode::Linear => {
            let anchor = pane.y_min + v * (pane.y_max - pane.y_min);
            let new_span = (pane.y_max - pane.y_min) * factor;
            if new_span > 1e-18 {
                clamp_axis_range(
                    anchor - v * new_span,
                    anchor + (1.0 - v) * new_span,
                    ScaleMode::Linear,
                )
            } else {
                None
            }
        }
        ScaleMode::Log10 if pane.y_min > 0.0 && pane.y_max > 0.0 => {
            let l0 = pane.y_min.log10();
            let l1 = pane.y_max.log10();
            let anchor = l0 + v * (l1 - l0);
            let new_span = (l1 - l0) * factor;
            if new_span > 1e-6 {
                clamp_axis_range(
                    10_f64.powf(anchor - v * new_span),
                    10_f64.powf(anchor + (1.0 - v) * new_span),
                    ScaleMode::Log10,
                )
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

fn zoom_right_y_at_cursor(
    hover_y: f32,
    factor: f64,
    origin: Pos2,
    lp_idx: usize,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
) {
    let (Some(pane), Some(map)) = (layout.panes.get(lp_idx), mappings.get(lp_idx)) else {
        return;
    };
    let Some(ra) = &pane.right_y else {
        return;
    };
    let Some(ui_pane) = state.panes.get_mut(map.ui_pane_idx) else {
        return;
    };
    let pr = to_egui_rect(origin, pane.rect);
    if pr.height() <= 1.0 {
        return;
    }
    let v = f64::from((pr.bottom() - hover_y) / pr.height()).clamp(0.0, 1.0);
    let new_range = match ra.y_scale {
        ScaleMode::Linear => {
            let anchor = ra.y_min + v * (ra.y_max - ra.y_min);
            let new_span = (ra.y_max - ra.y_min) * factor;
            if new_span > 1e-18 {
                clamp_axis_range(
                    anchor - v * new_span,
                    anchor + (1.0 - v) * new_span,
                    ScaleMode::Linear,
                )
            } else {
                None
            }
        }
        ScaleMode::Log10 if ra.y_min > 0.0 && ra.y_max > 0.0 => {
            let l0 = ra.y_min.log10();
            let l1 = ra.y_max.log10();
            let anchor = l0 + v * (l1 - l0);
            let new_span = (l1 - l0) * factor;
            if new_span > 1e-6 {
                clamp_axis_range(
                    10_f64.powf(anchor - v * new_span),
                    10_f64.powf(anchor + (1.0 - v) * new_span),
                    ScaleMode::Log10,
                )
            } else {
                None
            }
        }
        ScaleMode::Log10 => None,
    };
    if let Some(r) = new_range {
        ui_pane.right_y_range = Some(r);
    }
}
