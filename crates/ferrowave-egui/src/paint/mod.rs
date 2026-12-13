// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive `egui::Painter` renderer, inline pane controls, legend chips,
//! and hover crosshair backed by [`ferrowave::PlotLayout`].

pub mod lanes;
pub mod overview;
pub mod text;

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, PointerButton, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, Vec2,
};
use ferrowave::{
    LayoutTick, LineStyle, MAX_PLOT_DIM, MIN_PLOT_DIM, PlotColor, PlotLayout, PlotTheme,
    SignalData, WaveformDataset, build_layout_with_extra, format_si, resolve_trace_signal,
    value_at_x,
};

use crate::interact::drag::{process_extra_interactions, show_note_editor};
use crate::interact::keys::handle_plot_keys;
use crate::interact::{
    PaintHitRegions, PaneMapping, detect_context_zone, domain_x_at_screen,
    process_waveform_interactions, to_egui_rect,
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
    let response = ui.allocate_rect(rect, Sense::click_and_drag());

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
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(4), ui_theme.surface_elevated);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Select a signal in Panel -> Signals (or click a net with Probe [P]) to plot.",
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
        in_any
            .then(|| domain_x_at_screen(pos.x, origin.x, &layout))
            .flatten()
    });

    let mut regions = PaintHitRegions::default();
    let mut header_buttons: Vec<(Rect, HeaderAction)> = Vec::new();
    collect_hit_regions(
        origin,
        &layout,
        state,
        &mappings,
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
                if let Some(p) = state.panes.get_mut(idx) {
                    p.bode_mode = p.bode_mode.cycle();
                    p.y_range = None;
                    p.right_y_range = None;
                }
            }
        }
        handled_header = true;
    }

    let axis_sz = egui::TextStyle::Small.resolve(ui.style()).size;
    if !handled_header
        && !process_extra_interactions(
            ui, &response, origin, dataset, state, &layout, &mappings, &regions, axis_sz,
        )
    {
        process_waveform_interactions(
            ui, &response, origin, plot, state, &layout, &mappings, &regions,
        );
    }
    handle_plot_keys(ui, response.hovered(), state, plot);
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

    let painter = ui.painter_at(rect);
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
    );
    show_note_editor(ui, &response, origin, state, &layout, axis_sz);

    WaveformCanvasOutput {
        canvas_rect: rect,
        hovered_x,
    }
}

fn collect_hit_regions(
    origin: Pos2,
    layout: &PlotLayout,
    state: &WaveformUiState,
    mappings: &[PaneMapping],
    regions: &mut PaintHitRegions,
    header_buttons: &mut Vec<(Rect, HeaderAction)>,
) {
    let mut seen_ui_panes = Vec::new();
    for (lp_idx, pane) in layout.panes.iter().enumerate() {
        let pane_rect = to_egui_rect(origin, pane.rect);
        let map = mappings.get(lp_idx);
        let ui_pane_idx = map.map_or(lp_idx, |m| m.ui_pane_idx);

        // Header action buttons once per UI pane
        if !seen_ui_panes.contains(&ui_pane_idx) {
            seen_ui_panes.push(ui_pane_idx);
            let mut bx = pane_rect.right() - 20.0;
            let by = pane_rect.top() - 16.0;
            let del_r = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(16.0, 14.0));
            header_buttons.push((del_r, HeaderAction::DeletePane(ui_pane_idx)));
            regions.interactive_rects.push(del_r);
            bx -= 18.0;

            if state.panes.len() > 1 {
                if ui_pane_idx + 1 < state.panes.len() {
                    let down_r = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(15.0, 14.0));
                    header_buttons.push((down_r, HeaderAction::MovePane(ui_pane_idx, 1)));
                    regions.interactive_rects.push(down_r);
                    bx -= 17.0;
                }
                if ui_pane_idx > 0 {
                    let up_r = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(15.0, 14.0));
                    header_buttons.push((up_r, HeaderAction::MovePane(ui_pane_idx, -1)));
                    regions.interactive_rects.push(up_r);
                    bx -= 17.0;
                }
            }
            if map.is_some_and(|m| m.has_complex) {
                let bode_r = Rect::from_min_size(Pos2::new(bx - 52.0, by), Vec2::new(66.0, 14.0));
                header_buttons.push((bode_r, HeaderAction::CycleBode(ui_pane_idx)));
                regions.interactive_rects.push(bode_r);
            }
        }

        // Legend chip hit rects
        if layout.show_legend {
            let mut lx = pane_rect.right() - 8.0;
            let ly = pane_rect.top() + 8.0;
            for (poly_idx, poly) in pane.polylines.iter().enumerate().rev() {
                let w = (poly.label.chars().count() as f32) * 6.2 + 20.0;
                lx -= w;
                if lx < pane_rect.left() + 60.0 {
                    break;
                }
                let chip = Rect::from_min_size(Pos2::new(lx, ly - 2.0), Vec2::new(w, 16.0));
                let t_idx = map
                    .and_then(|m| m.trace_indices.get(poly_idx).copied())
                    .unwrap_or(poly_idx);
                regions.legend_chips.push((chip, ui_pane_idx, t_idx));
                regions.interactive_rects.push(chip);
                lx -= 6.0;
            }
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

    if !layout.title.is_empty() {
        // With the labels inside, the strip above the plot is short, so the
        // title is set at the axis size.
        let (pos, size) = if layout.labels_inside {
            (Pos2::new(origin.x + 6.0, origin.y + 4.0), plot_axis_sz)
        } else {
            (Pos2::new(origin.x + 14.0, origin.y + 6.0), plot_title_sz)
        };
        painter.text(
            pos,
            Align2::LEFT_TOP,
            &layout.title,
            FontId::proportional(size),
            to_color32(pal.text),
        );
    }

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
        if layout.labels_inside {
            // Inside the left and right edges, clear of the top and of the X
            // labels along the bottom.
            let clear = |y: f32| {
                y > pane_rect.top() + plot_axis_sz && y < pane_rect.bottom() - plot_axis_sz * 2.0
            };
            for yt in pane.y_ticks.iter().filter(|t| clear(origin.y + t.pos)) {
                painter.text(
                    Pos2::new(pane_rect.left() + 4.0, origin.y + yt.pos - 1.0),
                    Align2::LEFT_BOTTOM,
                    &yt.label,
                    axis_font.clone(),
                    muted,
                );
            }
            if let Some(right) = &pane.right_y {
                for yt in right.y_ticks.iter().filter(|t| clear(origin.y + t.pos)) {
                    painter.text(
                        Pos2::new(pane_rect.right() - 4.0, origin.y + yt.pos - 1.0),
                        Align2::RIGHT_BOTTOM,
                        &yt.label,
                        axis_font.clone(),
                        muted,
                    );
                }
            }
        } else {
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

        if let Some(title) = &pane.title {
            let y = if layout.labels_inside {
                pane_rect.top() + 4.0
            } else {
                pane_rect.top() - 15.0
            };
            painter.text(
                Pos2::new(pane_rect.left() + 6.0, y),
                Align2::LEFT_TOP,
                title,
                FontId::proportional(plot_pane_title_sz),
                to_color32(pal.text_muted),
            );
        }

        let pane_painter = painter.with_clip_rect(pane_rect);
        for poly in &pane.polylines {
            if poly.points.len() < 2 {
                continue;
            }
            let pts: Vec<Pos2> = poly
                .points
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

        if layout.show_legend {
            let ui_pane_idx = mappings.get(lp_idx).map_or(lp_idx, |m| m.ui_pane_idx);
            let mut lx = pane_rect.right() - 8.0;
            let ly = pane_rect.top() + 8.0;
            for (poly_idx, poly) in pane.polylines.iter().enumerate().rev() {
                let col = to_color32(poly.color);
                let galley = painter.layout_no_wrap(
                    poly.label.clone(),
                    FontId::monospace(plot_axis_sz),
                    to_color32(pal.text),
                );
                let w = galley.size().x + 18.0;
                lx -= w;
                if lx < pane_rect.left() + 60.0 {
                    break;
                }
                let chip = Rect::from_min_size(Pos2::new(lx, ly - 2.0), Vec2::new(w, 16.0));
                let hovered = hovered_pos.is_some_and(|p| chip.contains(p));
                let attached_expr = mappings
                    .get(lp_idx)
                    .and_then(|m| m.trace_indices.get(poly_idx).copied())
                    .and_then(|ti| state.panes.get(ui_pane_idx).and_then(|p| p.traces.get(ti)))
                    .map(|t| t.expr.as_str());
                let is_attached = attached_expr.is_some_and(|e| {
                    state
                        .cursor_a_trace
                        .as_deref()
                        .is_some_and(|a| a.eq_ignore_ascii_case(e))
                        || state
                            .cursor_b_trace
                            .as_deref()
                            .is_some_and(|b| b.eq_ignore_ascii_case(e))
                });
                painter.rect(
                    chip,
                    CornerRadius::same(3),
                    to_color32(pal.background).linear_multiply(if hovered { 0.96 } else { 0.85 }),
                    Stroke::new(
                        if is_attached { 1.2_f32 } else { 0.5_f32 },
                        if is_attached {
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
                paint_styled_polyline(painter, &swatch, Stroke::new(2.0_f32, col), poly.line_style);
                painter.galley(
                    Pos2::new(chip.left() + 15.0, ly),
                    galley,
                    to_color32(pal.text),
                );
                lx -= 6.0;
            }
        }

        if pane.polylines.is_empty() && pane.lanes.is_empty() {
            let wrap_w = (pane_rect.width() - 24.0).max(120.0);
            let galley = painter.layout(
                "Empty pane: click a signal, probe a net, or right-click to add a trace".to_owned(),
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

    paint_pane_extras(painter, origin, layout, hovered_pos, plot_axis_sz);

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
                painter.text(
                    Pos2::new(x, bottom_y - 5.0),
                    Align2::CENTER_BOTTOM,
                    &xt.label,
                    FontId::monospace(plot_axis_sz),
                    to_color32(pal.text_muted),
                );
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

    if let (Some(first), Some(last)) = (layout.panes.first(), layout.panes.last()) {
        let top_y = origin.y + first.rect.y;
        let bot_y = origin.y + last.rect.bottom();
        for cursor in &layout.cursors {
            let cx = origin.x + cursor.x_px;
            let col = to_color32(cursor.color);
            painter.line_segment(
                [Pos2::new(cx, top_y), Pos2::new(cx, bot_y)],
                Stroke::new(1.5_f32, col),
            );
            let pill = Rect::from_center_size(Pos2::new(cx, top_y - 8.0), Vec2::new(18.0, 14.0));
            painter.rect_filled(pill, CornerRadius::same(3), col);
            painter.text(
                pill.center(),
                Align2::CENTER_CENTER,
                cursor.label,
                FontId::monospace(plot_axis_sz),
                Color32::from_rgb(16, 18, 24),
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
    if let Some((lp_idx, start)) = state.box_zoom_start
        && let (Some(cur), Some(pane)) = (hovered_pos, layout.panes.get(lp_idx))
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

    // Hover crosshair + interpolated value readout
    let over_interactive =
        hovered_pos.is_some_and(|pos| regions.interactive_rects.iter().any(|r| r.contains(pos)));
    if !over_interactive
        && state.box_zoom_start.is_none()
        && let (Some(hx), Some(pos)) = (hovered_x, hovered_pos)
        && let (Some(first), Some(last)) = (layout.panes.first(), layout.panes.last())
    {
        let top_y = origin.y + first.rect.y;
        let bot_y = origin.y + last.rect.bottom();
        painter.line_segment(
            [Pos2::new(pos.x, top_y), Pos2::new(pos.x, bot_y)],
            Stroke::new(1.0_f32, to_color32(pal.text_muted).linear_multiply(0.6)),
        );
        let overlay_plots = state.effective_overlay_plots(dataset);
        let multi_corner = overlay_plots.len() > 1;
        let mut lines = vec![format!("x = {}", format_si(hx, &layout.x_unit, 3))];
        let mut entry_count = 0usize;
        'outer: for pane in &state.panes {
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
                                lines.push(format!("{name} = {}", format_si(v, &sig.unit, 3)));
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
            let tip_text = lines.join("\n");
            let galley = painter.layout(
                tip_text,
                FontId::monospace(plot_axis_sz),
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
    }
}

fn paint_styled_polyline(painter: &Painter, pts: &[Pos2], stroke: Stroke, style: LineStyle) {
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
