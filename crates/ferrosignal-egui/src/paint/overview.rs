// SPDX-License-Identifier: GPL-3.0-or-later
//! Overview strip: the whole run of the first visible trace, with the zoomed range shaded.
//! Drag inside the box to pan, drag its left/right edges to resize, drag outside to pick a new
//! range, or click to jump there.

use egui::{CursorIcon, Sense, Stroke, Vec2};
use ferrosignal::{ScaleMode, WaveformDataset};

use crate::analysis::real_trace;
use crate::menus::chrome::ControlSink;
use crate::menus::chrome::WaveChrome;
use crate::state::WaveformUiState;

const STRIP_H: f32 = 34.0;
const EDGE_GRAB_PX: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum OverviewDrag {
    #[default]
    None,
    LeftEdge,
    RightEdge,
    Window,
    NewRange,
}

fn to_axis(x: f64, log: bool) -> f64 {
    if log {
        x.max(f64::MIN_POSITIVE).log10()
    } else {
        x
    }
}

fn from_axis(u: f64, log: bool) -> f64 {
    if log { 10_f64.powf(u) } else { u }
}

pub fn show_overview_strip(
    wf: &mut WaveformUiState,
    ui: &mut egui::Ui,
    theme: &WaveChrome,
    layout: &mut dyn ControlSink,
    dataset: &WaveformDataset,
) {
    crate::paint::text::ensure_text_styles(ui);
    let Some(plot) = dataset.plots.get(wf.active_plot_idx) else {
        return;
    };
    let Some(expr) = wf
        .panes
        .iter()
        .flat_map(|p| p.traces.iter())
        .find(|t| t.visible)
        .map(|t| t.expr.clone())
    else {
        return;
    };
    let Some((xs, ys, _)) = real_trace(plot, &expr) else {
        return;
    };
    let log = match wf.x_scale_override {
        Some(mode) => mode == ScaleMode::Log10,
        None => plot.default_x_scale == ScaleMode::Log10,
    };
    let (Some(&first), Some(&last)) = (xs.first(), xs.last()) else {
        return;
    };
    let (a0, a1) = (to_axis(first, log), to_axis(last, log));
    if !(a1 - a0).is_finite() || a1 <= a0 {
        return;
    }
    let width = ui.available_width().max(80.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, STRIP_H), Sense::click_and_drag());
    layout.register_rect("waveform.overview", rect);
    let painter = ui.painter_at(rect);
    painter.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0_f32, theme.border_subtle),
        egui::StrokeKind::Inside,
    );
    let (lo, hi) = ys
        .iter()
        .filter(|y| y.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &y| {
            (lo.min(y), hi.max(y))
        });
    let span = if hi > lo { hi - lo } else { 1.0 };
    let step = (xs.len() / (width as usize).max(1)).max(1);
    let points: Vec<egui::Pos2> = xs
        .iter()
        .zip(&ys)
        .step_by(step)
        .filter(|(_, y)| y.is_finite())
        .map(|(&x, &y)| {
            let u = ((to_axis(x, log) - a0) / (a1 - a0)) as f32;
            let v = ((y - lo) / span) as f32;
            egui::pos2(
                rect.left() + u * rect.width(),
                rect.bottom() - 3.0 - v * (rect.height() - 6.0),
            )
        })
        .collect();
    painter.add(egui::Shape::line(
        points,
        Stroke::new(1.0_f32, theme.text_muted),
    ));
    let x_at = |px: f32| {
        from_axis(
            a0 + f64::from((px - rect.left()) / rect.width()).clamp(0.0, 1.0) * (a1 - a0),
            log,
        )
    };
    let px_at = |x: f64| {
        rect.left() + (((to_axis(x, log) - a0) / (a1 - a0)) as f32).clamp(0.0, 1.0) * rect.width()
    };
    if let Some((r0, r1)) = wf.x_range {
        let left_px = px_at(r0.min(r1));
        let right_px = px_at(r0.max(r1));
        let shade = egui::Rect::from_x_y_ranges(left_px..=right_px, rect.y_range());
        painter.rect_filled(shade, 0.0, theme.accent.gamma_multiply(0.18));
        painter.rect_stroke(
            shade,
            0.0,
            Stroke::new(1.0_f32, theme.accent),
            egui::StrokeKind::Inside,
        );
        // Edge resize handles.
        let handle_stroke = Stroke::new(2.5_f32, theme.accent);
        painter.line_segment(
            [
                egui::pos2(left_px, rect.top() + 3.0),
                egui::pos2(left_px, rect.bottom() - 3.0),
            ],
            handle_stroke,
        );
        painter.line_segment(
            [
                egui::pos2(right_px, rect.top() + 3.0),
                egui::pos2(right_px, rect.bottom() - 3.0),
            ],
            handle_stroke,
        );
    }

    let drag_id = resp.id.with("overview_drag");
    let anchor_id = resp.id.with("overview_anchor");

    if resp.hovered()
        && let Some(hover) = resp.hover_pos()
        && let Some((r0, r1)) = wf.x_range
    {
        let left_px = px_at(r0.min(r1));
        let right_px = px_at(r0.max(r1));
        if (hover.x - left_px).abs() <= EDGE_GRAB_PX || (hover.x - right_px).abs() <= EDGE_GRAB_PX {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        } else if hover.x > left_px && hover.x < right_px {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }

    if resp.drag_started()
        && let Some(start) = ui.input(|i| i.pointer.press_origin())
    {
        let kind = if let Some((r0, r1)) = wf.x_range {
            let left_px = px_at(r0.min(r1));
            let right_px = px_at(r0.max(r1));
            if (start.x - left_px).abs() <= EDGE_GRAB_PX {
                OverviewDrag::LeftEdge
            } else if (start.x - right_px).abs() <= EDGE_GRAB_PX {
                OverviewDrag::RightEdge
            } else if start.x > left_px && start.x < right_px {
                ui.data_mut(|d| {
                    d.insert_temp(
                        anchor_id,
                        (to_axis(r0.min(r1), log), to_axis(r0.max(r1), log)),
                    );
                });
                OverviewDrag::Window
            } else {
                OverviewDrag::NewRange
            }
        } else {
            OverviewDrag::NewRange
        };
        ui.data_mut(|d| d.insert_temp(drag_id, kind));
        wf.begin_drag_undo();
    }

    let min_axis_span = (a1 - a0) * 0.005;
    if resp.dragged()
        && let (Some(start), Some(now)) = (
            ui.input(|i| i.pointer.press_origin()),
            resp.interact_pointer_pos(),
        )
    {
        let kind = ui
            .data(|d| d.get_temp::<OverviewDrag>(drag_id))
            .unwrap_or(OverviewDrag::NewRange);
        match kind {
            OverviewDrag::LeftEdge => {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                if let Some((r0, r1)) = wf.x_range {
                    let hi = to_axis(r0.max(r1), log);
                    let lo = to_axis(x_at(now.x), log).clamp(a0, (hi - min_axis_span).max(a0));
                    wf.x_range = Some((from_axis(lo, log), from_axis(hi, log)));
                }
            }
            OverviewDrag::RightEdge => {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                if let Some((r0, r1)) = wf.x_range {
                    let lo = to_axis(r0.min(r1), log);
                    let hi = to_axis(x_at(now.x), log).clamp((lo + min_axis_span).min(a1), a1);
                    wf.x_range = Some((from_axis(lo, log), from_axis(hi, log)));
                }
            }
            OverviewDrag::Window => {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                if let Some((orig_lo, orig_hi)) = ui.data(|d| d.get_temp::<(f64, f64)>(anchor_id)) {
                    let delta_axis = to_axis(x_at(now.x), log) - to_axis(x_at(start.x), log);
                    let win_w = (orig_hi - orig_lo).abs();
                    let lo = (orig_lo + delta_axis).clamp(a0, (a1 - win_w).max(a0));
                    wf.x_range = Some((from_axis(lo, log), from_axis((lo + win_w).min(a1), log)));
                }
            }
            OverviewDrag::NewRange | OverviewDrag::None => {
                if (now.x - start.x).abs() > 3.0 {
                    let (x0, x1) = (x_at(start.x.min(now.x)), x_at(start.x.max(now.x)));
                    wf.x_range = Some((x0, x1));
                }
            }
        }
    } else if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
        && let Some((r0, r1)) = wf.x_range
    {
        wf.push_undo_snapshot();
        let half = (to_axis(r1, log) - to_axis(r0, log)).abs() / 2.0;
        let centre = to_axis(x_at(pos.x), log).clamp(a0 + half, a1 - half);
        wf.x_range = Some((from_axis(centre - half, log), from_axis(centre + half, log)));
    }
    if resp.drag_stopped() {
        ui.data_mut(|d| d.remove::<OverviewDrag>(drag_id));
        ui.data_mut(|d| d.remove::<(f64, f64)>(anchor_id));
        wf.end_drag_undo();
    }
}
