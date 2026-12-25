// SPDX-License-Identifier: GPL-3.0-or-later
//! Drag-and-drop of waveform traces (from legend chips, logic lane labels, or the signal browser)
//! between panes, within a pane to reorder, or into gaps to create new panes.

use egui::{CursorIcon, PointerButton, Pos2, Rect};
use ferrosignal::{PaneMode, PlotLayout};

use crate::interact::{PaintHitRegions, PaneMapping, to_egui_rect};
use crate::state::WaveformUiState;
use crate::state::overlays::{TraceDrag, TraceDragSource};

/// Minimum pointer travel in points before a chip press becomes an active trace drag.
const DRAG_THRESHOLD_PX: f32 = 5.0;
/// Half-height around a pane boundary where dropping opens a new pane.
const GAP_DROP_MARGIN_PX: f32 = 9.0;

/// Resolved drop destination for a dragged trace or signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceDropTarget {
    InPane {
        ui_pane_idx: usize,
        insert_at: Option<usize>,
    },
    NewPaneAt {
        insert_pane_idx: usize,
    },
}

/// Drop target plus visual geometry to highlight in the plot painter.
#[derive(Debug, Clone, Copy)]
pub struct TraceDropVisual {
    pub target: TraceDropTarget,
    pub highlight_rect: Option<Rect>,
    pub insert_line: Option<(Pos2, Pos2)>,
    pub new_pane_bar: Option<Rect>,
}

/// Handle pane divider height resizing and pane header drag-to-reorder.
/// Returns `(handled, optional_pane_reorder_insert_line)`.
#[allow(clippy::too_many_arguments)]
pub fn process_pane_resize_and_reorder(
    ui: &egui::Ui,
    response: &egui::Response,
    origin: Pos2,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
) -> (bool, Option<(Pos2, Pos2)>) {
    let pointer_pos = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos());

    // 1. Active divider drag.
    if let Some((top_ui, bot_ui, start_y, start_top_w, start_bot_w)) = state.extras.resizing_divider
    {
        let primary_down = ui.input(|i| i.pointer.primary_down());
        if !primary_down || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            state.extras.resizing_divider = None;
            state.end_drag_undo();
            return (true, None);
        }
        if let Some(pos) = pointer_pos {
            let top_h = layout
                .panes
                .iter()
                .zip(mappings)
                .filter(|(_, m)| m.ui_pane_idx == top_ui)
                .map(|(p, _)| p.rect.h)
                .sum::<f32>();
            let bot_h = layout
                .panes
                .iter()
                .zip(mappings)
                .filter(|(_, m)| m.ui_pane_idx == bot_ui)
                .map(|(p, _)| p.rect.h)
                .sum::<f32>();
            let combined_px = (top_h + bot_h).max(24.0);
            let combined_w = (start_top_w + start_bot_w).max(0.4);
            let min_w = 0.2_f32.min(combined_w * 0.45);
            let delta_w = ((pos.y - start_y) / combined_px) * combined_w;
            let new_top = (start_top_w + delta_w).clamp(min_w, combined_w - min_w);
            let new_bot = (combined_w - new_top).clamp(min_w, combined_w - min_w);
            if let Some(tp) = state.panes.get_mut(top_ui) {
                tp.height_weight = new_top;
            }
            if let Some(bp) = state.panes.get_mut(bot_ui) {
                bp.height_weight = new_bot;
            }
        }
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        return (true, None);
    }

    // 2. Active pane header drag-to-reorder.
    if let Some((from_ui, start_pos, mut active)) = state.extras.dragging_pane.take() {
        let cancelled =
            ui.input(|i| i.key_pressed(egui::Key::Escape)) || response.secondary_clicked();
        if cancelled {
            return (true, None);
        }
        let (pos, primary_down) = ui.input(|i| {
            (
                i.pointer.interact_pos().or(i.pointer.hover_pos()),
                i.pointer.primary_down(),
            )
        });
        if !active && pos.is_some_and(|p| (p - start_pos).length() >= DRAG_THRESHOLD_PX) {
            active = true;
        }
        let target = if active {
            pos.and_then(|p| pane_reorder_target(p, origin, layout, mappings))
        } else {
            None
        };
        if !primary_down {
            if active && let Some((to_ui, _)) = target {
                state.move_pane_to(from_ui, to_ui);
            }
            return (active, None);
        }
        state.extras.dragging_pane = Some((from_ui, start_pos, active));
        if active {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        return (active, target.map(|(_, line)| line));
    }

    // 3. Hover / press detection on divider gaps and pane header strips.
    let wants_kb = ui.ctx().wants_keyboard_input();
    let pan_mod_held = ui.input(|i| i.modifiers.alt || (!wants_kb && i.key_down(egui::Key::Space)));
    if pan_mod_held {
        return (false, None);
    }
    let Some(pos) = pointer_pos else {
        return (false, None);
    };
    let divider_tol = if state.large_targets { 8.0 } else { 4.0 };
    if let Some((top_ui, bot_ui)) = hit_pane_divider(pos, origin, layout, mappings, divider_tol) {
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if response.double_clicked() {
            state.reset_pane_heights();
            return (true, None);
        }
        if response.drag_started_by(PointerButton::Primary)
            && let (Some(tp), Some(bp)) = (state.panes.get(top_ui), state.panes.get(bot_ui))
        {
            let (tw, bw) = (tp.height_weight, bp.height_weight);
            let press_y = ui
                .input(|i| i.pointer.press_origin())
                .map_or(pos.y, |p| p.y);
            state.begin_drag_undo();
            state.extras.resizing_divider = Some((top_ui, bot_ui, press_y, tw, bw));
            return (true, None);
        }
    }
    let cursor_grab_px = if state.large_targets { 16.0 } else { 10.0 };
    let over_cursor_pill = state.cursors_enabled
        && layout
            .cursors
            .iter()
            .any(|c| (pos.x - (origin.x + c.x_px)).abs() <= cursor_grab_px);
    if !over_cursor_pill
        && state.panes.len() > 1
        && let Some(ui_pane_idx) = hit_pane_header_strip(pos, origin, layout, mappings)
    {
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if response.drag_started_by(PointerButton::Primary) {
            let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
            state.extras.dragging_pane = Some((ui_pane_idx, press, false));
            return (true, None);
        }
    }
    (false, None)
}

fn hit_pane_divider(
    pos: Pos2,
    origin: Pos2,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    tol: f32,
) -> Option<(usize, usize)> {
    for (pair_idx, pair) in layout.panes.windows(2).enumerate() {
        let [top_pane, bot_pane] = pair else {
            continue;
        };
        let top_ui = mappings.get(pair_idx).map_or(pair_idx, |m| m.ui_pane_idx);
        let bot_ui = mappings
            .get(pair_idx + 1)
            .map_or(pair_idx + 1, |m| m.ui_pane_idx);
        if top_ui == bot_ui {
            continue;
        }
        let top_pr = to_egui_rect(origin, top_pane.rect);
        let bot_pr = to_egui_rect(origin, bot_pane.rect);
        if pos.x >= top_pr.left()
            && pos.x <= top_pr.right()
            && pos.y >= top_pr.bottom() - tol
            && pos.y <= bot_pr.top() + tol
        {
            return Some((top_ui, bot_ui));
        }
    }
    None
}

fn hit_pane_header_strip(
    pos: Pos2,
    origin: Pos2,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
) -> Option<usize> {
    for (lp_idx, pane) in layout.panes.iter().enumerate() {
        let pr = to_egui_rect(origin, pane.rect);
        if pos.x >= pr.left()
            && pos.x <= pr.right() - 88.0
            && pos.y >= pr.top() - 16.0
            && pos.y <= pr.top() + 2.0
        {
            return Some(mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx));
        }
    }
    None
}

fn pane_reorder_target(
    pos: Pos2,
    origin: Pos2,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
) -> Option<(usize, (Pos2, Pos2))> {
    let first = layout.panes.first()?;
    let left = origin.x + first.rect.x;
    let right = left + first.rect.w;
    for (lp_idx, pane) in layout.panes.iter().enumerate() {
        let pr = to_egui_rect(origin, pane.rect);
        let ui_idx = mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx);
        if pos.y < pr.center().y {
            return Some((
                ui_idx,
                (Pos2::new(left, pr.top()), Pos2::new(right, pr.top())),
            ));
        }
    }
    let last = layout.panes.last()?;
    let last_pr = to_egui_rect(origin, last.rect);
    let last_ui = mappings
        .last()
        .map_or(layout.panes.len().saturating_sub(1), |m| m.ui_pane_idx);
    Some((
        last_ui,
        (
            Pos2::new(left, last_pr.bottom()),
            Pos2::new(right, last_pr.bottom()),
        ),
    ))
}

/// Handle starting, updating, cancelling, or committing a trace drag-and-drop operation.
/// Returns `(active_drag_handled, optional_drop_visual)`.
#[allow(clippy::too_many_arguments)]
pub fn process_trace_drag(
    ui: &egui::Ui,
    response: &egui::Response,
    origin: Pos2,
    canvas_rect: Rect,
    state: &mut WaveformUiState,
    layout: &PlotLayout,
    mappings: &[PaneMapping],
    regions: &PaintHitRegions,
) -> (bool, Option<TraceDropVisual>) {
    if state.extras.dragging_trace.is_none() {
        if response.drag_started_by(PointerButton::Primary)
            && let Some(press) = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos())
            && let Some(drag) = hit_drag_source(press, state, regions)
        {
            state.extras.dragging_trace = Some(drag);
        } else {
            return (false, None);
        }
    }

    let Some(mut drag) = state.extras.dragging_trace.take() else {
        return (false, None);
    };

    let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape)) || response.secondary_clicked();
    if cancelled {
        return (true, None);
    }

    let (pointer_pos, primary_down, copy_mod) = ui.input(|i| {
        (
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
            i.pointer.primary_down(),
            i.modifiers.ctrl || i.modifiers.alt || i.modifiers.command,
        )
    });

    if !drag.active
        && let Some(pos) = pointer_pos
        && (pos - drag.start_pos).length() >= DRAG_THRESHOLD_PX
    {
        drag.active = true;
    }

    let drop_visual = if drag.active {
        pointer_pos.and_then(|pos| {
            resolve_trace_drop_target(pos, origin, canvas_rect, layout, state, mappings, regions)
        })
    } else {
        None
    };

    if !primary_down {
        let was_active = drag.active;
        if was_active && let Some(vis) = drop_visual {
            apply_trace_drop(state, &drag, vis.target, copy_mod);
        }
        return (was_active, None);
    }

    let is_active = drag.active;
    if is_active {
        ui.ctx().set_cursor_icon(if copy_mod {
            CursorIcon::Copy
        } else {
            CursorIcon::Grabbing
        });
    }
    state.extras.dragging_trace = Some(drag);
    (is_active, drop_visual)
}

fn hit_drag_source(
    press: Pos2,
    state: &WaveformUiState,
    regions: &PaintHitRegions,
) -> Option<TraceDrag> {
    let hit = regions
        .legend_chips
        .iter()
        .find(|(rect, _, _)| rect.contains(press))
        .or_else(|| {
            regions
                .lane_labels
                .iter()
                .find(|(rect, _, _)| rect.contains(press))
        })?;
    let (_, ui_pane_idx, trace_idx) = *hit;
    let pane = state.panes.get(ui_pane_idx)?;
    let trace = pane.traces.get(trace_idx)?;
    let digital = matches!(pane.mode, PaneMode::Lanes { .. });
    Some(TraceDrag {
        source: TraceDragSource::Pane {
            pane_idx: ui_pane_idx,
            trace_idx,
        },
        expr: trace.expr.clone(),
        label: trace.display_name().to_owned(),
        digital,
        start_pos: press,
        active: false,
    })
}

fn apply_trace_drop(
    state: &mut WaveformUiState,
    drag: &TraceDrag,
    target: TraceDropTarget,
    copy: bool,
) {
    match (&drag.source, target) {
        (
            TraceDragSource::Pane {
                pane_idx,
                trace_idx,
            },
            TraceDropTarget::InPane {
                ui_pane_idx,
                insert_at,
            },
        ) => {
            if copy {
                state.copy_trace(*pane_idx, *trace_idx, ui_pane_idx, insert_at);
            } else {
                state.move_trace(*pane_idx, *trace_idx, ui_pane_idx, insert_at);
            }
        }
        (
            TraceDragSource::Pane {
                pane_idx,
                trace_idx,
            },
            TraceDropTarget::NewPaneAt { insert_pane_idx },
        ) => {
            state.move_trace_to_new_pane(*pane_idx, *trace_idx, insert_pane_idx, copy);
        }
        (
            TraceDragSource::Browser,
            TraceDropTarget::InPane {
                ui_pane_idx,
                insert_at,
            },
        ) => {
            state.drop_signal_on_pane(&drag.expr, drag.digital, ui_pane_idx, insert_at);
        }
        (TraceDragSource::Browser, TraceDropTarget::NewPaneAt { insert_pane_idx }) => {
            state.drop_signal_in_new_pane(&drag.expr, drag.digital, insert_pane_idx);
        }
    }
}

/// Determine what pane or inter-pane gap sits under `pos` for dropping a trace.
pub fn resolve_trace_drop_target(
    pos: Pos2,
    origin: Pos2,
    canvas_rect: Rect,
    layout: &PlotLayout,
    state: &WaveformUiState,
    mappings: &[PaneMapping],
    regions: &PaintHitRegions,
) -> Option<TraceDropVisual> {
    if !canvas_rect.expand(10.0).contains(pos) || layout.panes.is_empty() {
        return None;
    }

    let first_rect = to_egui_rect(origin, layout.panes.first()?.rect);
    let last_rect = to_egui_rect(origin, layout.panes.last()?.rect);
    let bar_x = first_rect.left()..=first_rect.right();

    // Top edge: insert as new pane 0.
    if pos.y < first_rect.top() + GAP_DROP_MARGIN_PX {
        let bar_y = first_rect.top() - 2.0;
        return Some(TraceDropVisual {
            target: TraceDropTarget::NewPaneAt { insert_pane_idx: 0 },
            highlight_rect: None,
            insert_line: None,
            new_pane_bar: Some(Rect::from_x_y_ranges(bar_x, (bar_y - 3.0)..=(bar_y + 3.0))),
        });
    }

    // Gaps between distinct UI panes.
    for (pair_idx, pair) in layout.panes.windows(2).enumerate() {
        let [top_pane, bot_pane] = pair else {
            continue;
        };
        let top_pr = to_egui_rect(origin, top_pane.rect);
        let bot_pr = to_egui_rect(origin, bot_pane.rect);
        let top_ui = mappings.get(pair_idx).map_or(pair_idx, |m| m.ui_pane_idx);
        let bot_ui = mappings
            .get(pair_idx + 1)
            .map_or(pair_idx + 1, |m| m.ui_pane_idx);
        if top_ui == bot_ui {
            continue;
        }
        if pos.y >= top_pr.bottom() - GAP_DROP_MARGIN_PX
            && pos.y <= bot_pr.top() + GAP_DROP_MARGIN_PX
        {
            let mid_y = (top_pr.bottom() + bot_pr.top()) * 0.5;
            return Some(TraceDropVisual {
                target: TraceDropTarget::NewPaneAt {
                    insert_pane_idx: top_ui + 1,
                },
                highlight_rect: None,
                insert_line: None,
                new_pane_bar: Some(Rect::from_x_y_ranges(bar_x, (mid_y - 3.0)..=(mid_y + 3.0))),
            });
        }
    }

    // Bottom edge: append as a new pane.
    if pos.y > last_rect.bottom() - GAP_DROP_MARGIN_PX {
        let bar_y = last_rect.bottom() + 2.0;
        return Some(TraceDropVisual {
            target: TraceDropTarget::NewPaneAt {
                insert_pane_idx: state.panes.len(),
            },
            highlight_rect: None,
            insert_line: None,
            new_pane_bar: Some(Rect::from_x_y_ranges(bar_x, (bar_y - 3.0)..=(bar_y + 3.0))),
        });
    }

    // Inside a pane.
    for (lp_idx, pane) in layout.panes.iter().enumerate() {
        let pr = to_egui_rect(origin, pane.rect);
        if pos.y < pr.top() - GAP_DROP_MARGIN_PX || pos.y > pr.bottom() + GAP_DROP_MARGIN_PX {
            continue;
        }
        let ui_pane_idx = mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx);

        // If hovering in this pane's legend chip strip, compute insertion index for reordering.
        let chips: Vec<(Rect, usize)> = regions
            .legend_chips
            .iter()
            .filter(|(_, p_idx, _)| *p_idx == ui_pane_idx)
            .map(|(r, _, t_idx)| (*r, *t_idx))
            .collect();
        if let Some(first_chip) = chips.first()
            && pos.y >= first_chip.0.top() - 4.0
            && pos.y <= first_chip.0.bottom() + 4.0
        {
            // Chips are collected right-to-left (rev order); sort left-to-right for visual order.
            let mut ordered = chips;
            ordered.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
            for (chip_r, t_idx) in &ordered {
                if pos.x < chip_r.center().x {
                    return Some(TraceDropVisual {
                        target: TraceDropTarget::InPane {
                            ui_pane_idx,
                            insert_at: Some(*t_idx),
                        },
                        highlight_rect: Some(pr),
                        insert_line: Some((
                            Pos2::new(chip_r.left() - 2.0, chip_r.top()),
                            Pos2::new(chip_r.left() - 2.0, chip_r.bottom()),
                        )),
                        new_pane_bar: None,
                    });
                }
            }
            if let Some((last_r, last_t)) = ordered.last() {
                return Some(TraceDropVisual {
                    target: TraceDropTarget::InPane {
                        ui_pane_idx,
                        insert_at: Some(last_t + 1),
                    },
                    highlight_rect: Some(pr),
                    insert_line: Some((
                        Pos2::new(last_r.right() + 2.0, last_r.top()),
                        Pos2::new(last_r.right() + 2.0, last_r.bottom()),
                    )),
                    new_pane_bar: None,
                });
            }
        }

        // If this is a logic lanes pane, allow vertical lane reordering by midpoint.
        if !pane.lanes.is_empty() {
            let map = mappings.get(lp_idx);
            for (lane_idx, lane) in pane.lanes.iter().enumerate() {
                let top = origin.y + lane.top;
                let mid = top + lane.height * 0.5;
                let t_idx = map
                    .and_then(|m| m.trace_indices.get(lane_idx).copied())
                    .unwrap_or(lane_idx);
                if pos.y < mid {
                    return Some(TraceDropVisual {
                        target: TraceDropTarget::InPane {
                            ui_pane_idx,
                            insert_at: Some(t_idx),
                        },
                        highlight_rect: Some(pr),
                        insert_line: Some((Pos2::new(pr.left(), top), Pos2::new(pr.right(), top))),
                        new_pane_bar: None,
                    });
                }
            }
            if let Some(last_lane) = pane.lanes.last() {
                let bot = origin.y + last_lane.top + last_lane.height;
                let last_t = map
                    .and_then(|m| m.trace_indices.last().copied())
                    .map_or(pane.lanes.len(), |t| t + 1);
                return Some(TraceDropVisual {
                    target: TraceDropTarget::InPane {
                        ui_pane_idx,
                        insert_at: Some(last_t),
                    },
                    highlight_rect: Some(pr),
                    insert_line: Some((Pos2::new(pr.left(), bot), Pos2::new(pr.right(), bot))),
                    new_pane_bar: None,
                });
            }
        }

        return Some(TraceDropVisual {
            target: TraceDropTarget::InPane {
                ui_pane_idx,
                insert_at: None,
            },
            highlight_rect: Some(pr),
            insert_line: None,
            new_pane_bar: None,
        });
    }

    None
}
