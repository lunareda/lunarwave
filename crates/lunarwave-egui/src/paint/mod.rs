// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive `egui::Painter` renderer, inline pane controls, legend chips,
//! and hover crosshair backed by [`lunarwave::PlotLayout`].

pub mod lanes;
pub mod overview;
pub mod text;

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, LayerId, Order, Painter, PointerButton,
    Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2,
};
use lunarwave::{
    LayoutPane, LayoutTick, LineStyle, MAX_PLOT_DIM, MIN_PLOT_DIM, PlotColor, PlotLayout,
    PlotTheme, SignalData, ThemePalette, WaveformDataset, build_layout_with_extra, elide_middle,
    figures_between, format_si, pane_value_at, resolve_trace_signal, value_at_x,
};

use crate::interact::drag::{process_extra_interactions, show_note_editor};
use crate::interact::keys::handle_plot_keys_with_layout;
use crate::interact::trace_drag::{
    TraceDropVisual, process_pane_resize_and_reorder, process_trace_drag,
};
use crate::interact::{
    CURVE_REACH, PaintHitRegions, PaneMapping, detect_context_zone, own_x_at_screen,
    process_waveform_interactions, shared_x_at, to_egui_rect, xy_pane_at,
};
use crate::menus::chrome::WaveChrome;
use crate::menus::controls::mark_menu_open;
use crate::menus::{ContextZone, show_waveform_context_menu};
use crate::paint::lanes::paint_pane_extras;
use crate::paint::text::{panel_title_style, section_heading_style, style_size};
pub use crate::spec::build_active_plot_spec;
use crate::spec::build_active_plot_spec_with_map;
use crate::state::WaveformUiState;

/// Frame-by-frame output from [`paint_waveform_canvas`].
#[derive(Debug, Clone, Copy)]
pub struct WaveformCanvasOutput {
    pub canvas_rect: Rect,
    pub hovered_x: Option<f64>,
}

#[inline]
pub fn to_color32(c: PlotColor) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

#[derive(Debug, Clone, Copy)]
enum HeaderAction {
    DeletePane(usize),
    MovePane(usize, isize),
    CycleBode(usize),
}

/// Paint an interactive waveform plot inside the available `ui` area and process
/// 2D box-zoom, pan, scroll zoom, cursor dragging, inline pane controls, and
/// zone-aware right-click context menus.
pub fn paint_waveform_canvas(
    ui: &mut egui::Ui,
    dataset: &WaveformDataset,
    state: &mut WaveformUiState,
    plot_theme: PlotTheme,
    ui_theme: &WaveChrome,
) -> WaveformCanvasOutput {
    crate::paint::text::ensure_text_styles(ui);
    let avail = ui.available_rect_before_wrap();
    let rect = Rect::from_min_size(
        avail.min,
        Vec2::new(avail.width().max(120.0), avail.height().max(100.0)),
    );
    let response = ui.allocate_rect(
        rect,
        Sense::click_and_drag() | Sense::focusable_noninteractive(),
    );
    let focus_id = response.id.with("wf_plot_focused");
    if response.clicked() || response.secondary_clicked() || response.drag_started() {
        ui.ctx().data_mut(|d| d.insert_temp(focus_id, true));
    } else if ui.ctx().wants_keyboard_input() && !response.has_focus() {
        ui.ctx().data_mut(|d| d.insert_temp(focus_id, false));
    } else if ui.input(|i| i.pointer.any_pressed())
        && ui
            .input(|i| i.pointer.press_origin())
            .is_some_and(|p| !rect.contains(p))
    {
        ui.ctx().data_mut(|d| d.insert_temp(focus_id, false));
    }
    let plot_focused = response.has_focus()
        || ui
            .ctx()
            .data(|d| d.get_temp::<bool>(focus_id))
            .unwrap_or(false);

    let active_idx = state
        .active_plot_idx
        .min(dataset.plots.len().saturating_sub(1));
    let Some(plot) = dataset.plots.get(active_idx) else {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(4), ui_theme.surface_elevated);
        return WaveformCanvasOutput {
            canvas_rect: rect,
            hovered_x: None,
        };
    };

    let width_px = (rect.width().round() as u32).clamp(MIN_PLOT_DIM, MAX_PLOT_DIM);
    let height_px = (rect.height().round() as u32).clamp(MIN_PLOT_DIM, MAX_PLOT_DIM);

    let body_sz = egui::TextStyle::Body.resolve(ui.style()).size;

    let Some((spec, mappings)) =
        build_active_plot_spec_with_map(dataset, state, width_px, height_px, plot_theme)
    else {
        if let Some(drag) = state.extras.dragging_trace.clone()
            && drag.active
        {
            let (pos, primary_down) = ui.input(|i| {
                (
                    i.pointer.interact_pos().or(i.pointer.hover_pos()),
                    i.pointer.primary_down(),
                )
            });
            let over = pos.is_some_and(|p| rect.contains(p));
            if !primary_down {
                state.extras.dragging_trace = None;
                if over {
                    state.drop_signal_in_new_pane(&drag.expr, drag.digital, 0);
                }
            } else {
                let painter = ui.painter_at(rect);
                painter.rect(
                    rect,
                    CornerRadius::same(4),
                    ui_theme.surface_elevated,
                    Stroke::new(2.0_f32, ui_theme.accent),
                    StrokeKind::Inside,
                );
                if let Some(p) = pos {
                    paint_drag_ghost(
                        ui,
                        &drag.label,
                        false,
                        p,
                        ui_theme.accent,
                        ui_theme.surface_elevated,
                        ui_theme.text_primary,
                    );
                }
                return WaveformCanvasOutput {
                    canvas_rect: rect,
                    hovered_x: None,
                };
            }
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(4), ui_theme.surface_elevated);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Select a signal in Panel -> Signals to plot.",
            FontId::proportional(body_sz),
            ui_theme.text_muted,
        );
        return WaveformCanvasOutput {
            canvas_rect: rect,
            hovered_x: None,
        };
    };

    let layout = match build_layout_with_extra(
        dataset,
        state.analysis.reference.as_ref(),
        active_idx,
        &spec,
    ) {
        Ok(l) => l,
        Err(err) => {
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, CornerRadius::same(4), ui_theme.surface_elevated);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                format!("Unable to lay out plot: {err}"),
                FontId::proportional(body_sz * 0.92),
                ui_theme.danger,
            );
            // Keep shortcuts alive so L, F or Undo can recover from a layout error (e.g. Log X).
            handle_plot_keys_with_layout(
                ui,
                response.hovered() || plot_focused,
                state,
                plot,
                None,
                &[],
            );
            // Keep the pane menu so the pane can still be cleared or deleted.
            let pane = state.active_pane_idx.unwrap_or(0);
            if state.phone.on && response.secondary_clicked() {
                state.phone.menu = Some(ContextZone::Pane(pane));
            }
            response.context_menu(|ui| {
                mark_menu_open(ui.ctx());
                show_waveform_context_menu(ui, state, plot, ContextZone::Pane(pane));
            });
            return WaveformCanvasOutput {
                canvas_rect: rect,
                hovered_x: None,
            };
        }
    };

    let origin = rect.min;
    let hovered_pos = response.hover_pos();
    let hovered_x = hovered_pos.and_then(|pos| {
        let in_any = layout
            .panes
            .iter()
            .any(|p| to_egui_rect(origin, p.rect).contains(pos));
        in_any.then(|| shared_x_at(pos, origin, &layout)).flatten()
    });

    let painter = ui.painter_at(rect);
    let plot_axis_sz = style_size(ui.style(), &egui::TextStyle::Small, 11.0);
    let mut regions = PaintHitRegions::default();
    let mut header_buttons: Vec<(Rect, HeaderAction)> = Vec::new();
    collect_hit_regions(
        &painter,
        origin,
        &layout,
        state,
        &mappings,
        plot_axis_sz,
        &mut regions,
        &mut header_buttons,
    );

    let mut handled_header = false;
    if response.clicked_by(PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos().or(hovered_pos)
        && let Some(&(_, action)) = header_buttons.iter().find(|(r, _)| r.contains(pos))
    {
        match action {
            HeaderAction::DeletePane(idx) => state.delete_pane(idx),
            HeaderAction::MovePane(idx, delta) => state.move_pane(idx, delta),
            HeaderAction::CycleBode(idx) => {
                state.push_undo_snapshot();
                if let Some(p) = state.panes.get_mut(idx) {
                    p.bode_mode = p.bode_mode.cycle();
                    p.y_range = None;
                    p.right_y_range = None;
                }
            }
        }
        handled_header = true;
    }

    let (handled_pane_drag, pane_reorder_line) = if !handled_header && !state.phone.on {
        process_pane_resize_and_reorder(ui, &response, origin, state, &layout, &mappings)
    } else {
        (false, None)
    };

    let (handled_drag, drop_visual) = if !handled_header && !handled_pane_drag && !state.phone.on {
        process_trace_drag(
            ui, &response, origin, rect, state, &layout, &mappings, &regions,
        )
    } else {
        (false, None)
    };

    let axis_sz = egui::TextStyle::Small.resolve(ui.style()).size;
    if !handled_header
        && !handled_pane_drag
        && !handled_drag
        && !process_extra_interactions(
            ui, &response, origin, dataset, state, &layout, &mappings, &regions, axis_sz,
        )
    {
        process_waveform_interactions(
            ui, &response, origin, plot, state, &layout, &mappings, &regions,
        );
    }
    handle_plot_keys_with_layout(
        ui,
        response.hovered() || plot_focused,
        state,
        plot,
        Some(&layout),
        &mappings,
    );
    if state.analysis.placing_note && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }

    let zone_id = response.id.with("wf_ctx_zone");
    if response.secondary_clicked()
        && let Some(pos) = response.interact_pointer_pos().or(hovered_pos)
    {
        let zone = detect_context_zone(pos, origin, &layout, &mappings, &regions);
        match zone {
            ContextZone::Pane(idx)
            | ContextZone::LeftYAxis(idx)
            | ContextZone::RightYAxis(idx)
            | ContextZone::TraceChip { pane_idx: idx, .. } => {
                state.select_pane(idx);
            }
            ContextZone::XAxis => {}
        }
        if state.phone.on {
            // A long press on a phone opens the menu as an action sheet.
            state.phone.menu = Some(zone);
            state.phone.sheet = None;
        } else {
            ui.ctx().data_mut(|d| d.insert_temp(zone_id, zone));
        }
    }
    if !state.phone.on {
        response.context_menu(|ui| {
            mark_menu_open(ui.ctx());
            let zone = ui
                .ctx()
                .data(|d| d.get_temp::<ContextZone>(zone_id))
                .unwrap_or(ContextZone::Pane(0));
            show_waveform_context_menu(ui, state, plot, zone);
        });
    }

    if response.hovered()
        && state.box_zoom_start.is_none()
        && state.dragging_cursor.is_none()
        && let Some(pos) = hovered_pos
        && regions.interactive_rects.iter().any(|r| r.contains(pos))
    {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    paint_layout_into_egui(
        &painter,
        origin,
        &layout,
        state,
        &mappings,
        &regions,
        &header_buttons,
        hovered_pos,
        hovered_x,
        dataset,
        drop_visual,
    );
    let visible_traces: usize = state
        .panes
        .iter()
        .flat_map(|p| p.traces.iter())
        .filter(|t| t.visible)
        .count();
    let plot_label = if layout.title.is_empty() {
        plot.plot_name.as_str()
    } else {
        layout.title.as_str()
    };
    let cursor_summary = if state.cursors_enabled {
        let figs = figures_between(state.cursor_a, state.cursor_b, 3);
        let a = format_si(state.cursor_a, &layout.x_unit, figs);
        let b = format_si(state.cursor_b, &layout.x_unit, figs);
        let dx = format_si(state.cursor_b - state.cursor_a, &layout.x_unit, 3);
        format!(", cursor A {a}, cursor B {b}, delta {dx}")
    } else {
        String::new()
    };
    let a11y_label = format!(
        "Waveform plot {plot_label}: {} panes, {visible_traces} visible traces{cursor_summary}",
        state.panes.len()
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, &a11y_label));
    if let Some((a, b)) = pane_reorder_line {
        painter.line_segment([a, b], Stroke::new(2.5_f32, ui_theme.accent));
    }
    if plot_focused {
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.5_f32, ui_theme.accent.linear_multiply(0.55)),
            StrokeKind::Inside,
        );
    }
    if let Some(drag) = state.extras.dragging_trace.as_ref().filter(|d| d.active)
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()))
    {
        let copy = ui.input(|i| i.modifiers.ctrl || i.modifiers.alt || i.modifiers.command);
        paint_drag_ghost(
            ui,
            &drag.label,
            copy,
            pos,
            ui_theme.accent,
            to_color32(layout.palette.background),
            to_color32(layout.palette.text),
        );
    }
    show_note_editor(ui, &response, origin, state, &layout, axis_sz);

    WaveformCanvasOutput {
        canvas_rect: rect,
        hovered_x,
    }
}

/// One legend chip: where it is, which trace it names, and the text shown (a long name is
/// shortened in the middle; `full` keeps it for the hover text).
struct LegendChip {
    rect: Rect,
    ui_pane_idx: usize,
    trace_idx: usize,
    poly_idx: Option<usize>,
    text: String,
    full: Option<String>,
    visible: bool,
}

/// Chips for a pane's traces, right-aligned from the top-right corner and wrapping onto more
/// rows, so that every trace keeps a chip even with long names across many corners
/// (issue #18: a single row dropped the first entries off the left edge), and hidden traces stay
/// clickable to show again.
fn compute_legend_chips(
    painter: &Painter,
    pane_rect: Rect,
    pane: &LayoutPane,
    ui_pane_idx: usize,
    state: &WaveformUiState,
    map: Option<&PaneMapping>,
    plot_axis_sz: f32,
) -> Vec<LegendChip> {
    let chip_h = (plot_axis_sz + if state.large_targets { 10.0 } else { 6.0 }).max(16.0);
    let extra_w = if state.large_targets { 22.0 } else { 18.0 };
    let char_w = painter
        .layout_no_wrap(
            "n".to_owned(),
            FontId::monospace(plot_axis_sz),
            Color32::TRANSPARENT,
        )
        .size()
        .x
        .max(1.0);
    let mut items: Vec<(&str, usize, Option<usize>, bool)> = pane
        .polylines
        .iter()
        .enumerate()
        .map(|(poly_idx, p)| {
            let trace_idx = map
                .and_then(|m| m.trace_indices.get(poly_idx).copied())
                .unwrap_or(poly_idx);
            (p.label.as_str(), trace_idx, Some(poly_idx), true)
        })
        .collect();
    if let Some(ui_pane) = state.panes.get(ui_pane_idx)
        && !map.is_some_and(|m| m.is_phase_pane)
    {
        for (trace_idx, tr) in ui_pane.traces.iter().enumerate() {
            if !tr.visible {
                items.push((tr.display_name(), trace_idx, None, false));
            }
        }
    }
    let labels: Vec<&str> = items.iter().map(|(label, _, _, _)| *label).collect();
    layout_legend(&labels, pane_rect, char_w, chip_h, extra_w)
        .into_iter()
        .filter_map(|(rect, item_idx, text, full)| {
            let &(_, trace_idx, poly_idx, visible) = items.get(item_idx)?;
            Some(LegendChip {
                rect,
                ui_pane_idx,
                trace_idx,
                poly_idx,
                text,
                full,
                visible,
            })
        })
        .collect()
}

/// Where each label's chip goes: `(rect, label index, text shown, full text if shortened)`,
/// laid out from the right, last label first, wrapping to new rows; the legend stops at half
/// the pane's height.
fn layout_legend(
    labels: &[&str],
    pane_rect: Rect,
    char_w: f32,
    chip_h: f32,
    extra_w: f32,
) -> Vec<(Rect, usize, String, Option<String>)> {
    let mut out = Vec::new();
    let right = pane_rect.right() - 8.0;
    let left = pane_rect.left() + 8.0;
    let mut lx = right;
    let mut ly = pane_rect.top() + 8.0;
    // A chip is at most most of the pane wide.
    let max_chars = (((right - left) * 0.8 - extra_w) / char_w).floor().max(8.0) as usize;
    let bottom = pane_rect.top() + (pane_rect.height() * 0.5).max(chip_h + 8.0);
    for (idx, label) in labels.iter().enumerate().rev() {
        let (text, full) = elide_middle(label, max_chars);
        let w = text.chars().count() as f32 * char_w + extra_w;
        if lx - w < left && lx < right {
            lx = right;
            ly += chip_h + 4.0;
        }
        if ly + chip_h > bottom {
            break;
        }
        lx -= w;
        out.push((
            Rect::from_min_size(Pos2::new(lx, ly - 2.0), Vec2::new(w, chip_h)),
            idx,
            text,
            full,
        ));
        lx -= 6.0;
    }
    out
}

/// A full name under the shortened one that the pointer is on. `left` gives the left edge from
/// the width.
pub(crate) fn paint_tip(
    painter: &Painter,
    text: String,
    font_size: f32,
    pal: &ThemePalette,
    left: impl Fn(f32) -> f32,
    top: f32,
) {
    let font = FontId::monospace(font_size);
    let tip = painter.layout_no_wrap(text, font, to_color32(pal.text));
    let size = tip.size() + Vec2::new(6.0, 4.0);
    let rect = Rect::from_min_size(Pos2::new(left(size.x), top), size);
    painter.rect(
        rect,
        CornerRadius::same(3),
        to_color32(pal.background),
        Stroke::new(0.5_f32, to_color32(pal.border)),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + Vec2::new(3.0, 2.0), tip, to_color32(pal.text));
}

#[allow(clippy::too_many_arguments)]
fn collect_hit_regions(
    painter: &Painter,
    origin: Pos2,
    layout: &PlotLayout,
    state: &WaveformUiState,
    mappings: &[PaneMapping],
    plot_axis_sz: f32,
    regions: &mut PaintHitRegions,
    header_buttons: &mut Vec<(Rect, HeaderAction)>,
) {
    let mut seen_ui_panes = Vec::new();
    for (lp_idx, pane) in layout.panes.iter().enumerate() {
        let pane_rect = to_egui_rect(origin, pane.rect);
        let map = mappings.get(lp_idx);
        let ui_pane_idx = map.map_or(lp_idx, |m| m.ui_pane_idx);

        // Header action buttons once per UI pane (phone manages panes via bottom bar & sheets)
        if !state.phone.on && !seen_ui_panes.contains(&ui_pane_idx) {
            seen_ui_panes.push(ui_pane_idx);
            let pad = if state.large_targets { 4.0 } else { 0.0 };
            let btn_h = 14.0 + pad;
            let del_w = 16.0 + pad;
            let arrow_w = 15.0 + pad;
            let bode_w = 66.0 + pad;
            let mut bx = pane_rect.right() - 4.0 - del_w;
            let by = pane_rect.top() - btn_h - 2.0;
            let del_r = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(del_w, btn_h));
            header_buttons.push((del_r, HeaderAction::DeletePane(ui_pane_idx)));
            regions.interactive_rects.push(del_r);
            bx -= arrow_w + 3.0;

            if state.panes.len() > 1 {
                if ui_pane_idx + 1 < state.panes.len() {
                    let down_r = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(arrow_w, btn_h));
                    header_buttons.push((down_r, HeaderAction::MovePane(ui_pane_idx, 1)));
                    regions.interactive_rects.push(down_r);
                    bx -= arrow_w + 2.0;
                }
                if ui_pane_idx > 0 {
                    let up_r = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(arrow_w, btn_h));
                    header_buttons.push((up_r, HeaderAction::MovePane(ui_pane_idx, -1)));
                    regions.interactive_rects.push(up_r);
                    bx -= arrow_w + 2.0;
                }
            }
            if map.is_some_and(|m| m.has_complex) {
                let bode_r = Rect::from_min_size(
                    Pos2::new(bx - (bode_w - arrow_w), by),
                    Vec2::new(bode_w, btn_h),
                );
                header_buttons.push((bode_r, HeaderAction::CycleBode(ui_pane_idx)));
                regions.interactive_rects.push(bode_r);
            }
        }

        // Legend chip hit rects
        if layout.show_legend {
            for chip in compute_legend_chips(
                painter,
                pane_rect,
                pane,
                ui_pane_idx,
                state,
                map,
                plot_axis_sz,
            ) {
                regions
                    .legend_chips
                    .push((chip.rect, chip.ui_pane_idx, chip.trace_idx));
                regions.interactive_rects.push(chip.rect);
            }
        }

        // Logic lane label hit rects for drag-reordering
        let label_left = origin.x;
        for (lane_idx, lane) in pane.lanes.iter().enumerate() {
            let top = (origin.y + lane.top).max(pane_rect.top());
            let bottom = (origin.y + lane.top + lane.height).min(pane_rect.bottom());
            if bottom <= top {
                continue;
            }
            let t_idx = map
                .and_then(|m| m.trace_indices.get(lane_idx).copied())
                .unwrap_or(lane_idx);
            let lr = Rect::from_min_max(
                Pos2::new(label_left, top),
                Pos2::new(pane_rect.left(), bottom),
            );
            regions.lane_labels.push((lr, ui_pane_idx, t_idx));
            regions.interactive_rects.push(lr);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_layout_into_egui(
    painter: &Painter,
    origin: Pos2,
    layout: &PlotLayout,
    state: &WaveformUiState,
    mappings: &[PaneMapping],
    regions: &PaintHitRegions,
    header_buttons: &[(Rect, HeaderAction)],
    hovered_pos: Option<Pos2>,
    hovered_x: Option<f64>,
    dataset: &WaveformDataset,
    drop_visual: Option<TraceDropVisual>,
) {
    let style = painter.ctx().style();
    // Shared size roles (phase 9): header for the plot title, sub-header for pane titles,
    // label for axes and legend chips.
    let plot_axis_sz = style_size(&style, &egui::TextStyle::Small, 11.0);
    let plot_title_sz = style_size(&style, &panel_title_style(), plot_axis_sz * 1.3);
    let plot_pane_title_sz = style_size(&style, &section_heading_style(), plot_axis_sz * 1.2);
    let plot_chip_sz = plot_axis_sz;

    let pal = layout.palette;
    let outer = Rect::from_min_size(origin, Vec2::new(layout.width as f32, layout.height as f32));
    painter.rect_filled(outer, CornerRadius::same(4), to_color32(pal.background));

    let title_rect = if layout.title.is_empty() {
        None
    } else {
        // With the labels inside, the strip above the plot is short, so the
        // title is set at the axis size.
        let (pos, size) = if layout.labels_inside {
            (Pos2::new(origin.x + 6.0, origin.y + 4.0), plot_axis_sz)
        } else {
            (Pos2::new(origin.x + 14.0, origin.y + 6.0), plot_title_sz)
        };
        let galley = painter.layout_no_wrap(
            layout.title.clone(),
            FontId::proportional(size),
            to_color32(pal.text),
        );
        let rect = Rect::from_min_size(pos, galley.size());
        painter.galley(pos, galley, to_color32(pal.text));
        Some(rect)
    };

    for (lp_idx, pane) in layout.panes.iter().enumerate() {
        let pane_rect = to_egui_rect(origin, pane.rect);
        painter.rect_filled(pane_rect, CornerRadius::ZERO, to_color32(pal.plot_bg));
        // An X-Y pane draws its grid from its own horizontal axis.
        let (x_ticks, x_minor): (&[LayoutTick], &[f32]) = match &pane.own_x {
            Some(own) => (&own.ticks, &[]),
            None => (&layout.x_ticks, &layout.x_minor_ticks),
        };

        if layout.show_grid {
            if layout.show_minor_grid {
                let minor_stroke = Stroke::new(0.75_f32, to_color32(pal.grid_minor));
                for &mx in x_minor {
                    let x = origin.x + mx;
                    if x >= pane_rect.left() && x <= pane_rect.right() {
                        painter.line_segment(
                            [
                                Pos2::new(x, pane_rect.top()),
                                Pos2::new(x, pane_rect.bottom()),
                            ],
                            minor_stroke,
                        );
                    }
                }
                for &my in &pane.y_minor_ticks {
                    let y = origin.y + my;
                    if y >= pane_rect.top() && y <= pane_rect.bottom() {
                        painter.line_segment(
                            [
                                Pos2::new(pane_rect.left(), y),
                                Pos2::new(pane_rect.right(), y),
                            ],
                            minor_stroke,
                        );
                    }
                }
            }
            let grid_stroke = Stroke::new(1.0_f32, to_color32(pal.grid));
            for xt in x_ticks {
                let x = origin.x + xt.pos;
                if x >= pane_rect.left() && x <= pane_rect.right() {
                    painter.line_segment(
                        [
                            Pos2::new(x, pane_rect.top()),
                            Pos2::new(x, pane_rect.bottom()),
                        ],
                        grid_stroke,
                    );
                }
            }
            for yt in &pane.y_ticks {
                let y = origin.y + yt.pos;
                if y >= pane_rect.top() && y <= pane_rect.bottom() {
                    painter.line_segment(
                        [
                            Pos2::new(pane_rect.left(), y),
                            Pos2::new(pane_rect.right(), y),
                        ],
                        grid_stroke,
                    );
                }
            }
        }

        let axis_font = FontId::monospace(plot_axis_sz);
        let muted = to_color32(pal.text_muted);
        if !layout.labels_inside {
            for yt in &pane.y_ticks {
                let y = origin.y + yt.pos;
                painter.text(
                    Pos2::new(pane_rect.left() - 6.0, y),
                    Align2::RIGHT_CENTER,
                    &yt.label,
                    axis_font.clone(),
                    muted,
                );
            }
            if let Some(right) = &pane.right_y {
                for yt in &right.y_ticks {
                    let y = origin.y + yt.pos;
                    painter.text(
                        Pos2::new(pane_rect.right() + 6.0, y),
                        Align2::LEFT_CENTER,
                        &yt.label,
                        axis_font.clone(),
                        muted,
                    );
                }
            }
        }

        // With the labels inside the pane, the legend chips, then the title, then the tick
        // labels have first call on the room, so that none is drawn over another.
        let mut taken: Vec<Rect> = if layout.labels_inside && layout.show_legend {
            let ui_pane_idx = mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx);
            regions
                .legend_chips
                .iter()
                .filter(|(_, pane_idx, _)| *pane_idx == ui_pane_idx)
                .map(|(rect, ..)| *rect)
                .collect()
        } else {
            Vec::new()
        };
        if let Some(title) = &pane.title {
            let y = if layout.labels_inside {
                pane_rect.top() + 4.0
            } else {
                pane_rect.top() - 15.0
            };
            let galley = painter.layout_no_wrap(
                title.clone(),
                FontId::proportional(plot_pane_title_sz),
                muted,
            );
            let rect = Rect::from_min_size(Pos2::new(pane_rect.left() + 6.0, y), galley.size());
            if !taken.iter().any(|t| t.intersects(rect)) {
                painter.galley(rect.min, galley, muted);
                if layout.labels_inside {
                    taken.push(rect);
                }
            }
        }

        let pane_painter = painter.with_clip_rect(pane_rect);
        for poly in &pane.polylines {
            for line in poly.lines().filter(|line| line.len() > 1) {
                let pts: Vec<Pos2> = line
                    .iter()
                    .map(|pt| Pos2::new(origin.x + pt.x, origin.y + pt.y))
                    .collect();
                paint_styled_polyline(
                    &pane_painter,
                    &pts,
                    Stroke::new(poly.line_width.clamp(0.5, 6.0), to_color32(poly.color)),
                    poly.line_style,
                );
            }
        }

        if layout.labels_inside {
            let tick_bg = to_color32(pal.plot_bg).linear_multiply(0.84);
            let clear = |y: f32| {
                y > pane_rect.top() + plot_axis_sz && y < pane_rect.bottom() - plot_axis_sz * 2.0
            };
            for yt in pane.y_ticks.iter().filter(|t| clear(origin.y + t.pos)) {
                let galley = painter.layout_no_wrap(yt.label.clone(), axis_font.clone(), muted);
                let sz = galley.size();
                let pos = Pos2::new(pane_rect.left() + 4.0, origin.y + yt.pos - 1.0 - sz.y);
                let pill = Rect::from_min_size(pos - Vec2::new(2.0, 1.0), sz + Vec2::new(4.0, 2.0));
                if taken.iter().any(|t| t.intersects(pill)) {
                    continue;
                }
                painter.rect_filled(pill, CornerRadius::same(2), tick_bg);
                painter.galley(pos, galley, muted);
            }
            if let Some(right) = &pane.right_y {
                for yt in right.y_ticks.iter().filter(|t| clear(origin.y + t.pos)) {
                    let galley = painter.layout_no_wrap(yt.label.clone(), axis_font.clone(), muted);
                    let sz = galley.size();
                    let pos = Pos2::new(
                        pane_rect.right() - 4.0 - sz.x,
                        origin.y + yt.pos - 1.0 - sz.y,
                    );
                    let pill =
                        Rect::from_min_size(pos - Vec2::new(2.0, 1.0), sz + Vec2::new(4.0, 2.0));
                    if taken.iter().any(|t| t.intersects(pill)) {
                        continue;
                    }
                    painter.rect_filled(pill, CornerRadius::same(2), tick_bg);
                    painter.galley(pos, galley, muted);
                }
            }
        }

        if layout.show_legend {
            let ui_pane_idx = mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx);
            let chips = compute_legend_chips(
                painter,
                pane_rect,
                pane,
                ui_pane_idx,
                state,
                mappings.get(lp_idx),
                plot_axis_sz,
            );
            for legend_chip in chips {
                let LegendChip {
                    rect: chip,
                    trace_idx: t_idx,
                    poly_idx,
                    text,
                    full,
                    visible,
                    ..
                } = legend_chip;
                let (col, line_style) = match poly_idx.and_then(|i| pane.polylines.get(i)) {
                    Some(poly) => (to_color32(poly.color), poly.line_style),
                    None => (to_color32(pal.text_muted), LineStyle::Dashed),
                };
                let text_col = if visible {
                    to_color32(pal.text)
                } else {
                    to_color32(pal.text_muted)
                };
                let galley =
                    painter.layout_no_wrap(text, FontId::monospace(plot_axis_sz), text_col);
                let hovered = hovered_pos.is_some_and(|p| chip.contains(p));
                let attached_expr = state
                    .panes
                    .get(ui_pane_idx)
                    .and_then(|p| p.traces.get(t_idx))
                    .map(|t| t.expr.as_str());
                let is_attached = visible
                    && attached_expr.is_some_and(|e| {
                        state
                            .cursor_a_trace
                            .as_deref()
                            .is_some_and(|a| a.eq_ignore_ascii_case(e))
                            || state
                                .cursor_b_trace
                                .as_deref()
                                .is_some_and(|b| b.eq_ignore_ascii_case(e))
                    });
                let is_selected = state.extras.selected_trace == Some((ui_pane_idx, t_idx));
                let highlight_chip = is_selected || is_attached;
                painter.rect(
                    chip,
                    CornerRadius::same(3),
                    to_color32(pal.background).linear_multiply(if hovered {
                        0.96
                    } else if visible {
                        0.85
                    } else {
                        0.55
                    }),
                    Stroke::new(
                        if is_selected {
                            1.5_f32
                        } else if is_attached {
                            1.2_f32
                        } else {
                            0.5_f32
                        },
                        if highlight_chip {
                            to_color32(pal.cursor_a)
                        } else {
                            to_color32(pal.border)
                        },
                    ),
                    StrokeKind::Inside,
                );
                let swatch = [
                    Pos2::new(chip.left() + 4.0, chip.center().y),
                    Pos2::new(chip.left() + 12.0, chip.center().y),
                ];
                paint_styled_polyline(
                    painter,
                    &swatch,
                    Stroke::new(if visible { 2.0_f32 } else { 1.2_f32 }, col),
                    line_style,
                );
                painter.galley(
                    Pos2::new(chip.left() + 15.0, chip.top() + 2.0),
                    galley,
                    text_col,
                );
                if !visible {
                    painter.line_segment(
                        [
                            Pos2::new(chip.left() + 15.0, chip.center().y),
                            Pos2::new(chip.right() - 4.0, chip.center().y),
                        ],
                        Stroke::new(1.0_f32, text_col.linear_multiply(0.7)),
                    );
                }
                // The whole name of a shortened chip while the pointer is on it.
                if hovered && let Some(full) = full {
                    paint_tip(
                        painter,
                        full,
                        plot_axis_sz,
                        &pal,
                        |w| (chip.right() - w).max(pane_rect.left() + 2.0),
                        chip.bottom() + 2.0,
                    );
                }
            }
        }

        if pane.polylines.is_empty() && pane.lanes.is_empty() {
            let ui_pane_idx = mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx);
            let all_hidden = state
                .panes
                .get(ui_pane_idx)
                .is_some_and(|p| !p.traces.is_empty());
            let empty_msg = if all_hidden {
                "All traces in this pane are hidden — click a legend chip to show them"
            } else {
                "Empty pane: pick a signal in Signals or right-click to add a trace"
            };
            let wrap_w = (pane_rect.width() - 24.0).max(120.0);
            let galley = painter.layout(
                empty_msg.to_owned(),
                FontId::proportional(plot_axis_sz),
                to_color32(pal.text_muted),
                wrap_w,
            );
            let pos = Pos2::new(
                pane_rect.center().x - galley.size().x * 0.5,
                pane_rect.center().y - galley.size().y * 0.5,
            );
            pane_painter.galley(pos, galley, to_color32(pal.text_muted));
        }

        let ui_pane_idx = mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx);
        let is_active = state.active_pane_idx == Some(ui_pane_idx)
            && (state.panes.len() > 1 || pane.polylines.is_empty());
        let border_stroke = if is_active {
            Stroke::new(1.5_f32, to_color32(pal.cursor_b))
        } else {
            Stroke::new(1.0_f32, to_color32(pal.border))
        };
        painter.rect_stroke(
            pane_rect,
            CornerRadius::ZERO,
            border_stroke,
            StrokeKind::Inside,
        );
    }

    // Inline pane header action pills (Delete, Up/Down, Bode mode)
    for &(btn_rect, action) in header_buttons {
        let hovered = hovered_pos.is_some_and(|p| btn_rect.contains(p));
        let label = match action {
            HeaderAction::DeletePane(_) => "×".to_owned(),
            HeaderAction::MovePane(_, d) if d < 0 => "↑".to_owned(),
            HeaderAction::MovePane(_, _) => "↓".to_owned(),
            HeaderAction::CycleBode(idx) => state
                .panes
                .get(idx)
                .map_or("Bode", |p| p.bode_mode.label())
                .to_owned(),
        };
        painter.rect(
            btn_rect,
            CornerRadius::same(3),
            if hovered {
                to_color32(pal.border)
            } else {
                to_color32(pal.plot_bg)
            },
            Stroke::new(0.8_f32, to_color32(pal.border)),
            StrokeKind::Inside,
        );
        painter.text(
            btn_rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::monospace(plot_chip_sz),
            to_color32(pal.text),
        );
    }

    paint_pane_extras(
        painter,
        origin,
        layout,
        hovered_pos,
        plot_axis_sz,
        state.thick_traces,
        state.large_targets,
    );

    if let Some(last_pane) = layout.panes.last().filter(|p| p.own_x.is_none()) {
        let bottom_y = origin.y + last_pane.rect.bottom();
        let left = origin.x + last_pane.rect.x;
        let right = left + last_pane.rect.w;
        for xt in &layout.x_ticks {
            let x = origin.x + xt.pos;
            if layout.labels_inside {
                // Above the bottom edge, leaving the corners to the Y labels.
                if x < left + plot_axis_sz * 3.0 || x > right - plot_axis_sz * 2.0 {
                    continue;
                }
                painter.line_segment(
                    [Pos2::new(x, bottom_y), Pos2::new(x, bottom_y - 4.0)],
                    Stroke::new(1.0_f32, to_color32(pal.axis)),
                );
                let tick_bg = to_color32(pal.plot_bg).linear_multiply(0.84);
                let galley = painter.layout_no_wrap(
                    xt.label.clone(),
                    FontId::monospace(plot_axis_sz),
                    to_color32(pal.text_muted),
                );
                let sz = galley.size();
                let pos = Pos2::new(x - sz.x * 0.5, bottom_y - 5.0 - sz.y);
                let pill = Rect::from_min_size(pos - Vec2::new(3.0, 1.0), sz + Vec2::new(6.0, 2.0));
                painter.rect_filled(pill, CornerRadius::same(2), tick_bg);
                painter.galley(pos, galley, to_color32(pal.text_muted));
                continue;
            }
            painter.line_segment(
                [Pos2::new(x, bottom_y), Pos2::new(x, bottom_y + 4.0)],
                Stroke::new(1.0_f32, to_color32(pal.axis)),
            );
            painter.text(
                Pos2::new(x, bottom_y + 6.0),
                Align2::CENTER_TOP,
                &xt.label,
                FontId::monospace(plot_axis_sz),
                to_color32(pal.text_muted),
            );
        }
    }

    let spans = layout.shared_x_spans();
    if let Some(first) = layout.panes.iter().find(|p| p.own_x.is_none()) {
        let top_y = origin.y + first.rect.y;
        let first_left = origin.x + first.rect.x;
        let first_right = first_left + first.rect.w;
        let first_bot = origin.y + first.rect.bottom();
        let pill_h = (plot_axis_sz + if state.large_targets { 8.0 } else { 4.0 }).max(14.0);
        let pill_w = (pill_h * 1.3).max(18.0);
        let header_rects: Vec<Rect> = header_buttons
            .iter()
            .map(|(r, _)| *r)
            .filter(|r| r.bottom() <= top_y + 4.0 && r.top() >= top_y - 32.0)
            .collect();
        let top_chips: Vec<Rect> = regions
            .legend_chips
            .iter()
            .map(|(r, _, _)| *r)
            .filter(|r| r.top() < top_y + 40.0)
            .collect();
        let inside_y_guard = layout.labels_inside.then(|| {
            Rect::from_min_size(
                Pos2::new(first_left + 1.0, top_y + 1.0),
                Vec2::new(46.0, 30.0),
            )
        });
        let mut placed_pills: Vec<Rect> = Vec::new();
        for cursor in &layout.cursors {
            let cx = origin.x + cursor.x_px;
            let col = to_color32(cursor.color);
            for &(top, bottom) in &spans {
                painter.line_segment(
                    [
                        Pos2::new(cx, origin.y + top),
                        Pos2::new(cx, origin.y + bottom),
                    ],
                    Stroke::new(1.5_f32, col),
                );
            }
            let px = cx.clamp(
                first_left + pill_w * 0.5 + 1.0,
                first_right - pill_w * 0.5 - 1.0,
            );
            let above_y = (top_y - pill_h * 0.5 - 1.0).max(origin.y + pill_h * 0.5 + 1.0);
            let cand_above =
                Rect::from_center_size(Pos2::new(px, above_y), Vec2::new(pill_w, pill_h));
            let hits_above = header_rects
                .iter()
                .any(|r| r.expand(2.0).intersects(cand_above))
                || title_rect.is_some_and(|t| t.expand(0.5).intersects(cand_above))
                || placed_pills
                    .iter()
                    .any(|p| p.expand(2.0).intersects(cand_above));
            let pill = if hits_above {
                let mut py = top_y + pill_h * 0.5 + 4.0;
                loop {
                    let cand = Rect::from_center_size(Pos2::new(px, py), Vec2::new(pill_w, pill_h));
                    let hits_inside = top_chips.iter().any(|c| c.expand(2.0).intersects(cand))
                        || inside_y_guard.is_some_and(|g| g.intersects(cand))
                        || placed_pills.iter().any(|p| p.expand(2.0).intersects(cand));
                    if !hits_inside || py + pill_h * 1.5 + 4.0 >= first_bot {
                        break cand;
                    }
                    py += pill_h + 3.0;
                }
            } else {
                cand_above
            };
            placed_pills.push(pill);
            painter.rect_filled(pill, CornerRadius::same(3), col);
            painter.text(
                pill.center(),
                Align2::CENTER_CENTER,
                cursor.label,
                FontId::monospace(plot_axis_sz),
                to_color32(cursor.color.contrasting_text()),
            );
        }
    }

    for note in &layout.notes {
        let col = to_color32(pal.text);
        let point = Pos2::new(origin.x + note.x_px, origin.y + note.y_px);
        let text_pos = Pos2::new(origin.x + note.text_x, origin.y + note.text_y);
        if note.arrow {
            painter.line_segment([text_pos, point], Stroke::new(1.0_f32, col));
            painter.circle_filled(point, 2.5, col);
        }
        painter.text(
            text_pos,
            Align2::LEFT_BOTTOM,
            &note.text,
            FontId::proportional(plot_axis_sz + 1.0),
            col,
        );
    }

    // 2D Box-zoom overlay (X + Y clamped inside the started pane)
    let box_zoom_cur = painter
        .ctx()
        .input(|i| i.pointer.interact_pos())
        .or(hovered_pos);
    if let Some((lp_idx, start)) = state.box_zoom_start
        && let (Some(cur), Some(pane)) = (box_zoom_cur, layout.panes.get(lp_idx))
    {
        let pr = to_egui_rect(origin, pane.rect);
        let clamped_cur = Pos2::new(
            cur.x.clamp(pr.left(), pr.right()),
            cur.y.clamp(pr.top(), pr.bottom()),
        );
        let clamped_start = Pos2::new(
            start.x.clamp(pr.left(), pr.right()),
            start.y.clamp(pr.top(), pr.bottom()),
        );
        let zrect = Rect::from_two_pos(clamped_start, clamped_cur);
        painter.rect(
            zrect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(56, 189, 248, 36),
            Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)),
            StrokeKind::Inside,
        );
    }

    if let Some(vis) = drop_visual {
        let accent = to_color32(pal.cursor_b);
        if let Some(hr) = vis.highlight_rect {
            painter.rect(
                hr,
                CornerRadius::ZERO,
                accent.linear_multiply(0.08),
                Stroke::new(2.5_f32, accent),
                StrokeKind::Inside,
            );
        }
        if let Some((a, b)) = vis.insert_line {
            painter.line_segment([a, b], Stroke::new(2.5_f32, accent));
        }
        if let Some(bar) = vis.new_pane_bar {
            painter.rect_filled(bar, CornerRadius::same(2), accent);
            let badge_galley = painter.layout_no_wrap(
                "Drop for new pane".to_owned(),
                FontId::proportional(plot_axis_sz),
                to_color32(pal.background),
            );
            let pill =
                Rect::from_center_size(bar.center(), badge_galley.size() + Vec2::new(12.0, 4.0));
            painter.rect_filled(pill, CornerRadius::same(4), accent);
            painter.galley(
                pill.min + Vec2::new(6.0, 2.0),
                badge_galley,
                to_color32(pal.background),
            );
        }
    }

    // Hover crosshair + interpolated value readout
    let over_interactive =
        hovered_pos.is_some_and(|pos| regions.interactive_rects.iter().any(|r| r.contains(pos)));
    let reading = !over_interactive && drop_visual.is_none() && state.box_zoom_start.is_none();
    let xy_hovered = hovered_pos.and_then(|pos| {
        let pane = layout.panes.get(xy_pane_at(pos, origin, layout)?)?;
        to_egui_rect(origin, pane.rect)
            .contains(pos)
            .then_some((pos, pane))
    });
    if let Some((pos, pane)) = xy_hovered {
        if reading {
            paint_xy_reading(painter, origin, layout, pane, pos, outer, plot_axis_sz);
        }
    } else if reading && let (Some(hx), Some(pos)) = (hovered_x, hovered_pos) {
        for &(top, bottom) in &spans {
            painter.line_segment(
                [
                    Pos2::new(pos.x, origin.y + top),
                    Pos2::new(pos.x, origin.y + bottom),
                ],
                Stroke::new(1.0_f32, to_color32(pal.text_muted).linear_multiply(0.6)),
            );
        }
        let overlay_plots = state.effective_overlay_plots(dataset);
        let multi_corner = overlay_plots.len() > 1;
        let figs = figures_between(layout.x_min, layout.x_max, 3);
        let mut lines = vec![format!("x = {}", format_si(hx, &layout.x_unit, figs))];
        let mut entry_count = 0usize;
        'outer: for (at, pane) in state.panes.iter().enumerate() {
            let shown = layout.panes.get(at);
            let figs = shown.map_or(3, |p| figures_between(p.y_min, p.y_max, 3));
            for tr in pane.traces.iter().filter(|t| t.visible) {
                for &p_idx in &overlay_plots {
                    let Some(src_plot) = dataset.plots.get(p_idx) else {
                        continue;
                    };
                    let Some(xs) = src_plot.x_values() else {
                        continue;
                    };
                    let Ok(sig) = resolve_trace_signal(src_plot, &tr.expr) else {
                        continue;
                    };
                    let name = if multi_corner {
                        format!("{} [{}]", tr.display_name(), src_plot.display_label(p_idx))
                    } else {
                        tr.display_name().to_owned()
                    };
                    match &sig.data {
                        SignalData::Real(ys) => {
                            if let Some(v) = value_at_x(&xs, ys, hx) {
                                lines.push(format!("{name} = {}", format_si(v, &sig.unit, figs)));
                                entry_count += 1;
                            }
                        }
                        SignalData::Complex(cs) => {
                            let mags: Vec<f64> = cs.iter().map(|c| c.magnitude_db()).collect();
                            let phs: Vec<f64> = cs.iter().map(|c| c.phase_deg()).collect();
                            if let (Some(db), Some(deg)) =
                                (value_at_x(&xs, &mags, hx), value_at_x(&xs, &phs, hx))
                            {
                                lines.push(format!("|{name}| = {db:.2} dB  ({deg:.1}°)"));
                                entry_count += 1;
                            }
                        }
                        SignalData::Digital(_) => {}
                    }
                    if entry_count >= 6 {
                        break 'outer;
                    }
                }
            }
        }
        if lines.len() > 1 {
            paint_reading(painter, layout, &lines, pos, outer, plot_axis_sz);
        }
    }
}

/// The values under the pointer in a box beside it.
fn paint_reading(
    painter: &Painter,
    layout: &PlotLayout,
    lines: &[String],
    pos: Pos2,
    outer: Rect,
    font_size: f32,
) {
    let pal = layout.palette;
    let galley = painter.layout(
        lines.join("\n"),
        FontId::monospace(font_size),
        to_color32(pal.text),
        280.0,
    );
    let pad = Vec2::new(8.0, 6.0);
    let mut tip_min = Pos2::new(pos.x + 12.0, pos.y - galley.size().y - 12.0);
    if tip_min.x + galley.size().x + pad.x * 2.0 > outer.right() {
        tip_min.x = (pos.x - galley.size().x - pad.x * 2.0 - 12.0).max(outer.left() + 4.0);
    }
    if tip_min.y < outer.top() {
        tip_min.y = pos.y + 12.0;
    }
    let tip_rect = Rect::from_min_size(tip_min, galley.size() + pad * 2.0);
    painter.rect(
        tip_rect,
        CornerRadius::same(4),
        to_color32(pal.background).linear_multiply(0.94),
        Stroke::new(1.0_f32, to_color32(pal.border)),
        StrokeKind::Inside,
    );
    painter.galley(tip_min + pad, galley, to_color32(pal.text));
}

/// Crosshair and values in an X-Y pane: of the curve next to the pointer with a dot on it, or of the
/// pointer itself away from every curve.
fn paint_xy_reading(
    painter: &Painter,
    origin: Pos2,
    layout: &PlotLayout,
    pane: &LayoutPane,
    pos: Pos2,
    outer: Rect,
    font_size: f32,
) {
    let Some(own) = &pane.own_x else {
        return;
    };
    let pal = layout.palette;
    let rect = to_egui_rect(origin, pane.rect);
    let local = pos - origin.to_vec2();
    let hit = pane.nearest_on_curve(local.x, local.y, CURVE_REACH);
    let at = hit.map_or(pos, |h| origin + Vec2::new(h.pixel.x, h.pixel.y));
    let line = Stroke::new(1.0_f32, to_color32(pal.text_muted).linear_multiply(0.6));
    painter.line_segment(
        [Pos2::new(at.x, rect.top()), Pos2::new(at.x, rect.bottom())],
        line,
    );
    painter.line_segment(
        [Pos2::new(rect.left(), at.y), Pos2::new(rect.right(), at.y)],
        line,
    );
    let h_figs = figures_between(own.min, own.max, 3);
    let v_figs = figures_between(pane.y_min, pane.y_max, 3);
    let mut lines = Vec::new();
    if let Some(hit) = hit
        && let Some(curve) = pane.polylines.get(hit.polyline)
    {
        painter.circle_filled(at, 3.5, to_color32(curve.color));
        let name = curve
            .label
            .strip_suffix(&format!(" vs {}", own.label))
            .unwrap_or(&curve.label);
        let point = hit.point;
        lines.push(format!(
            "{} = {}",
            own.label,
            format_si(point.horizontal, &own.unit, h_figs)
        ));
        lines.push(format!(
            "{name} = {}",
            format_si(point.vertical, &curve.unit, v_figs)
        ));
        let x_figs = figures_between(layout.x_min, layout.x_max, 3);
        lines.push(format!("at {}", format_si(point.x, &layout.x_unit, x_figs)));
    } else if let (Some(h), Some(v)) = (
        own_x_at_screen(pos.x, origin.x, pane),
        pane_value_at(pane, local.y),
    ) {
        lines.push(format!(
            "{} = {}",
            own.label,
            format_si(h, &own.unit, h_figs)
        ));
        lines.push(format!("Y = {}", format_si(v, &pane.y_unit, v_figs)));
    }
    if !lines.is_empty() {
        paint_reading(painter, layout, &lines, pos, outer, font_size);
    }
}

fn paint_drag_ghost(
    ui: &egui::Ui,
    label: &str,
    copy: bool,
    pos: Pos2,
    accent: Color32,
    bg: Color32,
    fg: Color32,
) {
    let painter = ui.ctx().layer_painter(LayerId::new(
        Order::Foreground,
        egui::Id::new("wf_trace_drag_ghost"),
    ));
    let sz = style_size(ui.style(), &egui::TextStyle::Small, 11.0);
    let text = if copy {
        format!("+ {label}")
    } else {
        label.to_owned()
    };
    let galley = painter.layout_no_wrap(text, FontId::monospace(sz), fg);
    let rect = Rect::from_min_size(
        pos + Vec2::new(14.0, 14.0),
        galley.size() + Vec2::new(14.0, 8.0),
    );
    painter.rect(
        rect,
        CornerRadius::same(4),
        bg.linear_multiply(0.95),
        Stroke::new(1.5_f32, accent),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + Vec2::new(7.0, 4.0), galley, fg);
}

/// A dashed line longer than this, in points, is drawn solid. That many dashes run into each other
/// (a thousand pulses in one view), and drawing each of them makes the viewer slow.
const LONGEST_DASHED: f32 = 60_000.0;

fn paint_styled_polyline(painter: &Painter, pts: &[Pos2], stroke: Stroke, style: LineStyle) {
    let length = || -> f32 { pts.windows(2).map(|pair| pair[0].distance(pair[1])).sum() };
    let style = if style != LineStyle::Solid && length() > LONGEST_DASHED {
        LineStyle::Solid
    } else {
        style
    };
    match style {
        LineStyle::Solid => {
            painter.add(Shape::line(pts.to_vec(), stroke));
        }
        LineStyle::Dashed | LineStyle::Dotted => {
            let (dash_len, gap_len) = match style {
                LineStyle::Dashed => (6.0_f32, 4.0_f32),
                LineStyle::Dotted => (2.0_f32, 3.0_f32),
                LineStyle::Solid => return,
            };
            let cycle = dash_len + gap_len;
            let mut dist = 0.0_f32;
            for win in pts.windows(2) {
                let (a, b) = (win[0], win[1]);
                let delta = b - a;
                let seg_len = delta.length();
                if seg_len <= 1e-4 {
                    continue;
                }
                let dir = delta / seg_len;
                let mut walked = 0.0_f32;
                while walked < seg_len {
                    let phase = (dist + walked) % cycle;
                    if phase < dash_len {
                        let draw_end = (walked + (dash_len - phase)).min(seg_len);
                        painter.line_segment([a + dir * walked, a + dir * draw_end], stroke);
                        walked = draw_end;
                    } else {
                        walked = (walked + (cycle - phase)).min(seg_len);
                    }
                }
                dist += seg_len;
            }
        }
    }
}

#[cfg(test)]
mod legend_tests {
    use super::*;

    /// Issue #18: six long PDK current names across three corners all keep a chip inside the
    /// pane, on several rows, the longest shortened in the middle.
    #[test]
    fn long_legend_entries_wrap_and_stay_inside_the_pane() {
        let names: Vec<String> = ["tt", "ff", "ss"]
            .iter()
            .flat_map(|c| {
                [
                    format!("i(@m.xm1.msky130_fd_pr__nfet_g5v0d10v5[id]) [{c}]"),
                    format!("-i(v1) [{c}]"),
                ]
            })
            .collect();
        let labels: Vec<&str> = names.iter().map(String::as_str).collect();
        let pane = Rect::from_min_size(Pos2::new(60.0, 20.0), Vec2::new(520.0, 400.0));
        let chips = layout_legend(&labels, pane, 7.0, 16.0, 18.0);
        assert_eq!(chips.len(), labels.len());
        assert!(chips.iter().all(|(r, ..)| pane.contains_rect(*r)));
        let rows: std::collections::BTreeSet<i32> =
            chips.iter().map(|(r, ..)| r.top() as i32).collect();
        assert!(rows.len() > 1);

        let narrow = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 400.0));
        let one = layout_legend(&labels[..1], narrow, 7.0, 16.0, 18.0);
        let (rect, _, text, full) =
            one.first()
                .cloned()
                .unwrap_or((Rect::NOTHING, 0, String::new(), None));
        assert!(narrow.contains_rect(rect));
        assert!(text.contains('…'));
        assert_eq!(full.as_deref(), labels.first().copied());
    }
}
