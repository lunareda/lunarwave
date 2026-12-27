// SPDX-License-Identifier: GPL-3.0-or-later
//! Viewer drawing of logic lanes, an X-Y pane's own axis and horizontal cursors. The
//! geometry comes from the waveform crate; this file only paints it with egui.

use egui::{Align2, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use lunarwave::{
    LaneLevel, LayoutLane, LayoutPane, PlotColor, PlotLayout, elide_middle, figures_between,
    format_si,
};

use crate::interact::to_egui_rect;
use crate::paint::{paint_tip, to_color32};

/// Where the high and low lines of a lane sit, and its middle, in screen pixels.
fn lane_rows(origin: Pos2, lane: &LayoutLane) -> (f32, f32, f32) {
    let pad = (lane.height * 0.18).max(2.0);
    let high = origin.y + lane.top + pad;
    let low = origin.y + lane.top + lane.height - pad;
    (high, low, (high + low) * 0.5)
}

fn level_color(level: LaneLevel, lane: PlotColor, layout: &PlotLayout) -> PlotColor {
    match level {
        LaneLevel::Unknown => layout.palette.trace_colors[3],
        LaneLevel::HighZ => layout.palette.trace_colors[5],
        _ => lane,
    }
}

/// Paint the extras of every pane: lanes, own X axes and horizontal cursors.
pub fn paint_pane_extras(
    painter: &Painter,
    origin: Pos2,
    layout: &PlotLayout,
    hovered_pos: Option<Pos2>,
    font_size: f32,
    thick_traces: bool,
    large_targets: bool,
) {
    for pane in &layout.panes {
        let pane_rect = to_egui_rect(origin, pane.rect);
        paint_lanes(
            painter,
            origin,
            layout,
            pane,
            pane_rect,
            font_size,
            thick_traces,
            hovered_pos,
        );
        paint_own_x(painter, origin, layout, pane, pane_rect, font_size);
        paint_y_cursors(
            painter,
            origin,
            layout,
            pane,
            pane_rect,
            font_size,
            large_targets,
        );
        if let Some(pos) = hovered_pos.filter(|p| pane_rect.contains(*p))
            && !pane.lanes.is_empty()
        {
            paint_lane_readout(painter, origin, layout, pane, pane_rect, pos, font_size);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_lanes(
    painter: &Painter,
    origin: Pos2,
    layout: &PlotLayout,
    pane: &LayoutPane,
    pane_rect: Rect,
    font_size: f32,
    thick_traces: bool,
    hovered_pos: Option<Pos2>,
) {
    let char_w = painter.fonts(|f| f.glyph_width(&FontId::monospace(font_size), 'n'));
    let char_w = char_w.max(1.0);
    let muted = to_color32(layout.palette.text_muted);
    // Beside the lanes, or above the wave when there is no room beside it.
    let names = if layout.labels_inside {
        pane_rect.width() * 0.5
    } else {
        pane_rect.left() - origin.x - 8.0
    };
    let max_chars = (names / char_w).floor().max(5.0) as usize;
    let mut tip = None;
    let mut names_to_draw = Vec::new();
    let stroke_w = if thick_traces { 2.0_f32 } else { 1.3_f32 };
    let plot_painter = painter.with_clip_rect(pane_rect.intersect(painter.clip_rect()));
    let label_clip = if layout.labels_inside {
        pane_rect
    } else {
        Rect::from_min_max(
            Pos2::new(origin.x, pane_rect.top()),
            Pos2::new(pane_rect.left(), pane_rect.bottom()),
        )
    }
    .intersect(painter.clip_rect());
    let label_painter = painter.with_clip_rect(label_clip);
    for lane in &pane.lanes {
        let lane_top = origin.y + lane.top;
        let lane_bottom = lane_top + lane.height;
        if lane_bottom <= pane_rect.top() || lane_top >= pane_rect.bottom() {
            continue;
        }
        let (high, low, mid) = lane_rows(origin, lane);
        let (label, full) = elide_middle(&lane.label, max_chars);
        let (at, align) = if layout.labels_inside {
            (Pos2::new(pane_rect.left() + 4.0, mid), Align2::LEFT_CENTER)
        } else {
            (Pos2::new(pane_rect.left() - 6.0, mid), Align2::RIGHT_CENTER)
        };
        let galley = label_painter.layout_no_wrap(label, FontId::monospace(font_size), muted);
        let label_rect = align.anchor_size(at, galley.size());
        if let (Some(full), Some(pos)) = (full, hovered_pos)
            && label_rect.intersect(label_clip).contains(pos)
        {
            tip = Some((full, label_rect));
        }
        names_to_draw.push((label_rect, galley));
        let mut previous: Option<LaneLevel> = None;
        for seg in &lane.segments {
            let color = to_color32(level_color(seg.level, lane.color, layout));
            let stroke = Stroke::new(stroke_w, color);
            let (x0, x1) = (origin.x + seg.x0, origin.x + seg.x1);
            let row = |level: LaneLevel| match level {
                LaneLevel::High => Some(high),
                LaneLevel::Low => Some(low),
                LaneLevel::Unknown | LaneLevel::HighZ => Some(mid),
                LaneLevel::Value | LaneLevel::Busy => None,
            };
            // The edge between two single-bit levels.
            if let (Some(prev), Some(now)) = (previous.and_then(row), row(seg.level))
                && (prev - now).abs() > 0.5
            {
                plot_painter.line_segment([Pos2::new(x0, prev), Pos2::new(x0, now)], stroke);
            }
            match seg.level {
                LaneLevel::High => {
                    plot_painter.line_segment([Pos2::new(x0, high), Pos2::new(x1, high)], stroke);
                }
                LaneLevel::Low => {
                    plot_painter.line_segment([Pos2::new(x0, low), Pos2::new(x1, low)], stroke);
                }
                LaneLevel::Unknown => {
                    plot_painter.line_segment([Pos2::new(x0, high), Pos2::new(x1, high)], stroke);
                    plot_painter.line_segment([Pos2::new(x0, low), Pos2::new(x1, low)], stroke);
                    let hatch_stroke =
                        Stroke::new((stroke_w * 0.8).max(1.0), color.gamma_multiply(0.7));
                    let seg_w = (x1 - x0).max(0.0);
                    let steps = (seg_w / 6.0).floor().clamp(0.0, 180.0) as usize;
                    for s in 0..=steps {
                        let hx = x0 + s as f32 * 6.0;
                        let hx2 = (hx + 5.0).min(x1);
                        if hx2 > hx + 0.5 {
                            plot_painter.line_segment(
                                [Pos2::new(hx, low), Pos2::new(hx2, high)],
                                hatch_stroke,
                            );
                        }
                    }
                    if seg_w >= char_w + 8.0 {
                        let badge = Rect::from_center_size(
                            Pos2::new((x0 + x1) * 0.5, mid),
                            Vec2::new(char_w + 4.0, font_size + 2.0),
                        );
                        plot_painter.rect_filled(
                            badge,
                            CornerRadius::same(2),
                            to_color32(layout.palette.plot_bg),
                        );
                        plot_painter.text(
                            badge.center(),
                            Align2::CENTER_CENTER,
                            "X",
                            FontId::monospace(font_size),
                            color,
                        );
                    }
                }
                LaneLevel::HighZ => {
                    plot_painter.extend(Shape::dashed_line(
                        &[Pos2::new(x0, mid), Pos2::new(x1, mid)],
                        stroke,
                        4.0,
                        3.0,
                    ));
                    if x1 - x0 >= char_w + 8.0 {
                        let badge = Rect::from_center_size(
                            Pos2::new((x0 + x1) * 0.5, mid),
                            Vec2::new(char_w + 4.0, font_size + 2.0),
                        );
                        plot_painter.rect_filled(
                            badge,
                            CornerRadius::same(2),
                            to_color32(layout.palette.plot_bg),
                        );
                        plot_painter.text(
                            badge.center(),
                            Align2::CENTER_CENTER,
                            "Z",
                            FontId::monospace(font_size),
                            color,
                        );
                    }
                }
                LaneLevel::Value | LaneLevel::Busy => {
                    let a = (x0 + 2.0).min(x1);
                    let b = (x1 - 2.0).max(x0);
                    let outline = vec![
                        Pos2::new(x0, mid),
                        Pos2::new(a, high),
                        Pos2::new(b, high),
                        Pos2::new(x1, mid),
                        Pos2::new(b, low),
                        Pos2::new(a, low),
                    ];
                    let fill = if seg.level == LaneLevel::Busy {
                        color.gamma_multiply(0.35)
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    plot_painter.add(Shape::convex_polygon(outline, fill, stroke));
                    let text_w = seg.text.chars().count() as f32 * char_w;
                    if seg.level == LaneLevel::Value && x1 - x0 > text_w + 6.0 {
                        plot_painter.text(
                            Pos2::new((x0 + x1) * 0.5, mid),
                            Align2::CENTER_CENTER,
                            &seg.text,
                            FontId::monospace(font_size),
                            color,
                        );
                    }
                }
            }
            previous = Some(seg.level);
        }
    }
    for (rect, galley) in names_to_draw {
        if layout.labels_inside {
            let ground = to_color32(layout.palette.plot_bg).linear_multiply(0.84);
            label_painter.rect_filled(
                rect.expand2(Vec2::new(2.0, 1.0)),
                CornerRadius::same(2),
                ground,
            );
        }
        label_painter.galley(rect.min, galley, muted);
    }
    if let Some((full, rect)) = tip {
        let pal = &layout.palette;
        paint_tip(
            painter,
            full,
            font_size,
            pal,
            |_| rect.left(),
            rect.bottom() + 2.0,
        );
    }
}

fn paint_own_x(
    painter: &Painter,
    origin: Pos2,
    layout: &PlotLayout,
    pane: &LayoutPane,
    pane_rect: Rect,
    font_size: f32,
) {
    let Some(own) = &pane.own_x else {
        return;
    };
    let muted = to_color32(layout.palette.text_muted);
    let axis = Stroke::new(1.0_f32, to_color32(layout.palette.axis));
    for tick in &own.ticks {
        let x = origin.x + tick.pos;
        painter.line_segment(
            [
                Pos2::new(x, pane_rect.bottom()),
                Pos2::new(x, pane_rect.bottom() + 4.0),
            ],
            axis,
        );
        painter.text(
            Pos2::new(x, pane_rect.bottom() + 6.0),
            Align2::CENTER_TOP,
            &tick.label,
            FontId::monospace(font_size),
            muted,
        );
    }
    painter.text(
        Pos2::new(pane_rect.right() - 4.0, pane_rect.bottom() - 4.0),
        Align2::RIGHT_BOTTOM,
        format!("X: {}", own.label),
        FontId::monospace(font_size),
        muted,
    );
}

fn paint_y_cursors(
    painter: &Painter,
    origin: Pos2,
    layout: &PlotLayout,
    pane: &LayoutPane,
    pane_rect: Rect,
    font_size: f32,
    large_targets: bool,
) {
    let pill_h = (font_size + if large_targets { 6.0 } else { 2.0 }).max(13.0);
    let pill_w = (pill_h * 1.25).max(16.0);
    for cursor in &pane.y_cursors {
        let y = origin.y + cursor.y_px;
        let color = to_color32(cursor.color);
        painter.extend(Shape::dashed_line(
            &[
                Pos2::new(pane_rect.left(), y),
                Pos2::new(pane_rect.right(), y),
            ],
            Stroke::new(1.3_f32, color),
            5.0,
            3.0,
        ));
        let pill = Rect::from_center_size(
            Pos2::new(pane_rect.left() + pill_w * 0.5 + 3.0, y),
            Vec2::new(pill_w, pill_h),
        );
        painter.rect_filled(pill, CornerRadius::same(3), color);
        painter.text(
            pill.center(),
            Align2::CENTER_CENTER,
            cursor.label,
            FontId::monospace(font_size),
            to_color32(cursor.color.contrasting_text()),
        );
    }
    if pane.y_cursors.is_empty() {
        return;
    }
    let unit = pane.y_unit.as_str();
    let figs = figures_between(pane.y_min, pane.y_max, 4);
    let mut parts: Vec<String> = pane
        .y_cursors
        .iter()
        .map(|c| format!("{} {}", c.label, format_si(c.value, unit, figs)))
        .collect();
    if let [a, b] = pane.y_cursors.as_slice() {
        parts.push(format!("dY {}", format_si(b.value - a.value, unit, 4)));
    }
    let text = parts.join("   ");
    let galley = painter.layout_no_wrap(
        text,
        FontId::monospace(font_size),
        to_color32(layout.palette.text),
    );
    let box_size = galley.size() + Vec2::new(10.0, 4.0);
    let left_offset = if layout.labels_inside {
        pill_w + 26.0
    } else {
        pill_w + 8.0
    };
    let box_x = (pane_rect.left() + left_offset)
        .min((pane_rect.right() - box_size.x - 4.0).max(pane_rect.left() + 4.0));
    let box_y = if (layout.labels_inside || pane_rect.width() < 460.0) && layout.show_legend {
        pane_rect.top() + 28.0
    } else {
        pane_rect.top() + 4.0
    };
    let box_rect = Rect::from_min_size(Pos2::new(box_x, box_y), box_size);
    painter.rect(
        box_rect,
        CornerRadius::same(3),
        to_color32(layout.palette.plot_bg),
        Stroke::new(1.0_f32, to_color32(layout.palette.border)),
        StrokeKind::Inside,
    );
    painter.galley(
        box_rect.min + Vec2::new(5.0, 2.0),
        galley,
        to_color32(layout.palette.text),
    );
}

/// Each lane's value at the pointer, beside a thin line under it.
fn paint_lane_readout(
    painter: &Painter,
    origin: Pos2,
    layout: &PlotLayout,
    pane: &LayoutPane,
    pane_rect: Rect,
    pos: Pos2,
    font_size: f32,
) {
    let readout_painter = painter.with_clip_rect(pane_rect.intersect(painter.clip_rect()));
    readout_painter.line_segment(
        [
            Pos2::new(pos.x, pane_rect.top()),
            Pos2::new(pos.x, pane_rect.bottom()),
        ],
        Stroke::new(
            1.0_f32,
            to_color32(layout.palette.text_muted).gamma_multiply(0.6),
        ),
    );
    let local_x = pos.x - origin.x;
    for lane in &pane.lanes {
        let (_, _, mid) = lane_rows(origin, lane);
        if mid < pane_rect.top() || mid > pane_rect.bottom() {
            continue;
        }
        let Some(seg) = lane
            .segments
            .iter()
            .find(|s| local_x >= s.x0 && local_x <= s.x1.max(s.x0 + 1.0))
        else {
            continue;
        };
        let galley = readout_painter.layout_no_wrap(
            seg.text.clone(),
            FontId::monospace(font_size),
            to_color32(level_color(seg.level, lane.color, layout)),
        );
        let box_rect = Rect::from_min_size(
            Pos2::new(pos.x + 4.0, mid - galley.size().y * 0.5 - 1.0),
            galley.size() + Vec2::new(6.0, 2.0),
        );
        readout_painter.rect_filled(
            box_rect,
            CornerRadius::same(2),
            to_color32(layout.palette.plot_bg),
        );
        readout_painter.galley(
            box_rect.min + Vec2::new(3.0, 1.0),
            galley,
            to_color32(layout.palette.text),
        );
    }
}
