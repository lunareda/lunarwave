// SPDX-License-Identifier: GPL-3.0-or-later
//! SVG and PNG drawing of logic lanes, an X-Y pane's own axis and horizontal cursors.

use std::fmt::Write as _;

use tiny_skia::{Pixmap, Rect as SkiaRect, Stroke, StrokeDash};

use crate::layout::{LaneLevel, LayoutLane, LayoutPane, PlotLayout, elide_middle};
use crate::render::{draw_stroke_text, make_paint, stroke_line, xml_escape};
use crate::spec::PlotColor;

/// How much of a lane's name there is room for beside its pane.
fn max_chars(pane: &LayoutPane, char_width: f32) -> usize {
    ((pane.rect.x - 8.0) / char_width).floor().max(5.0) as usize
}

/// Where the high and low lines of a lane sit, and its middle.
fn lane_rows(lane: &LayoutLane) -> (f32, f32, f32) {
    let pad = (lane.height * 0.18).max(2.0);
    let high = lane.top + pad;
    let low = lane.top + lane.height - pad;
    (high, low, (high + low) * 0.5)
}

/// The row a single-bit level is drawn on, or `None` for a bus box.
fn single_row(level: LaneLevel, high: f32, low: f32, mid: f32) -> Option<f32> {
    match level {
        LaneLevel::High => Some(high),
        LaneLevel::Low => Some(low),
        LaneLevel::Unknown | LaneLevel::HighZ => Some(mid),
        LaneLevel::Value | LaneLevel::Busy => None,
    }
}

fn level_color(level: LaneLevel, lane: PlotColor, layout: &PlotLayout) -> PlotColor {
    match level {
        LaneLevel::Unknown => layout.palette.trace_colors[3],
        LaneLevel::HighZ => layout.palette.trace_colors[5],
        _ => lane,
    }
}

/// Write the extras of `pane` as SVG.
pub(crate) fn write_svg_pane_extras(svg: &mut String, layout: &PlotLayout, pane: &LayoutPane) {
    let muted = layout.palette.text_muted.to_hex_rgb();
    for lane in &pane.lanes {
        if lane.top + lane.height <= pane.rect.y || lane.top >= pane.rect.bottom() {
            continue;
        }
        let (high, low, mid) = lane_rows(lane);
        let _ = writeln!(
            svg,
            r#"  <text x="{:.2}" y="{:.2}" text-anchor="end" font-family="ui-monospace, monospace" font-size="10" fill="{muted}">{}</text>"#,
            pane.rect.x - 6.0,
            mid + 3.0,
            xml_escape(&elide_middle(&lane.label, max_chars(pane, 6.0)).0)
        );
        let mut previous: Option<f32> = None;
        for seg in &lane.segments {
            let color = level_color(seg.level, lane.color, layout).to_hex_rgb();
            let row = single_row(seg.level, high, low, mid);
            if let (Some(prev), Some(now)) = (previous, row)
                && (prev - now).abs() > 0.5
            {
                let _ = writeln!(
                    svg,
                    r#"  <line x1="{x:.2}" y1="{prev:.2}" x2="{x:.2}" y2="{now:.2}" stroke="{color}" stroke-width="1.2" />"#,
                    x = seg.x0
                );
            }
            previous = row;
            match seg.level {
                LaneLevel::High => {
                    let path = format!("M{:.2} {high:.2} H{:.2}", seg.x0, seg.x1);
                    let _ = writeln!(
                        svg,
                        r#"  <path d="{path}" fill="none" stroke="{color}" stroke-width="1.2" />"#
                    );
                }
                LaneLevel::Low => {
                    let path = format!("M{:.2} {low:.2} H{:.2}", seg.x0, seg.x1);
                    let _ = writeln!(
                        svg,
                        r#"  <path d="{path}" fill="none" stroke="{color}" stroke-width="1.2" />"#
                    );
                }
                LaneLevel::Unknown => {
                    let path = format!(
                        "M{:.2} {high:.2} H{:.2} V{low:.2} H{:.2} Z",
                        seg.x0, seg.x1, seg.x0
                    );
                    let _ = writeln!(
                        svg,
                        r#"  <path d="{path}" fill="{color}" fill-opacity="0.22" stroke="{color}" stroke-width="1.1" stroke-dasharray="3 2" />"#
                    );
                    if seg.x1 - seg.x0 > 12.0 {
                        let _ = writeln!(
                            svg,
                            r#"  <text x="{:.2}" y="{:.2}" text-anchor="middle" font-family="ui-monospace, monospace" font-size="10" fill="{color}">X</text>"#,
                            (seg.x0 + seg.x1) * 0.5,
                            mid + 3.5,
                        );
                    }
                }
                LaneLevel::HighZ => {
                    let path = format!("M{:.2} {mid:.2} H{:.2}", seg.x0, seg.x1);
                    let _ = writeln!(
                        svg,
                        r#"  <path d="{path}" fill="none" stroke="{color}" stroke-width="1.2" stroke-dasharray="4 3" />"#
                    );
                    if seg.x1 - seg.x0 > 12.0 {
                        let _ = writeln!(
                            svg,
                            r#"  <text x="{:.2}" y="{:.2}" text-anchor="middle" font-family="ui-monospace, monospace" font-size="10" fill="{color}">Z</text>"#,
                            (seg.x0 + seg.x1) * 0.5,
                            mid + 3.5,
                        );
                    }
                }
                LaneLevel::Value | LaneLevel::Busy => {
                    let path = format!(
                        "M{x0:.2} {mid:.2} L{a:.2} {high:.2} H{b:.2} L{x1:.2} {mid:.2} L{b:.2} {low:.2} H{a:.2} Z",
                        x0 = seg.x0,
                        x1 = seg.x1,
                        a = (seg.x0 + 2.0).min(seg.x1),
                        b = (seg.x1 - 2.0).max(seg.x0),
                    );
                    let fill = if seg.level == LaneLevel::Busy {
                        color.clone()
                    } else {
                        "none".to_owned()
                    };
                    let _ = writeln!(
                        svg,
                        r#"  <path d="{path}" fill="{fill}" fill-opacity="0.35" stroke="{color}" stroke-width="1.2" />"#
                    );
                    if seg.level == LaneLevel::Value
                        && seg.x1 - seg.x0 > 6.0 * seg.text.len() as f32 + 6.0
                    {
                        let _ = writeln!(
                            svg,
                            r#"  <text x="{:.2}" y="{:.2}" text-anchor="middle" font-family="ui-monospace, monospace" font-size="10" fill="{color}">{}</text>"#,
                            (seg.x0 + seg.x1) * 0.5,
                            mid + 3.5,
                            xml_escape(&seg.text)
                        );
                    }
                }
            }
        }
    }
    if let Some(own) = &pane.own_x {
        for tick in &own.ticks {
            let _ = writeln!(
                svg,
                r#"  <text x="{:.2}" y="{:.2}" text-anchor="middle" font-family="ui-monospace, monospace" font-size="10" fill="{muted}">{}</text>"#,
                tick.pos,
                pane.rect.bottom() + 13.0,
                xml_escape(&tick.label)
            );
        }
        let _ = writeln!(
            svg,
            r#"  <text x="{:.2}" y="{:.2}" text-anchor="end" font-family="ui-monospace, monospace" font-size="10" fill="{muted}">{}</text>"#,
            pane.rect.right(),
            pane.rect.y - 4.0,
            xml_escape(&format!("X: {}", own.label))
        );
    }
    for cursor in &pane.y_cursors {
        let color = cursor.color.to_hex_rgb();
        let _ = writeln!(
            svg,
            r#"  <line x1="{:.2}" y1="{y:.2}" x2="{:.2}" y2="{y:.2}" stroke="{color}" stroke-width="1.2" stroke-dasharray="4 3" />"#,
            pane.rect.x,
            pane.rect.right(),
            y = cursor.y_px
        );
        let _ = writeln!(
            svg,
            r#"  <text x="{:.2}" y="{:.2}" font-family="ui-monospace, monospace" font-size="10" fill="{color}">{}</text>"#,
            pane.rect.x + 4.0,
            cursor.y_px - 3.0,
            cursor.label
        );
    }
}

/// Draw the extras of `pane` into a PNG pixmap.
pub(crate) fn render_png_pane_extras(pixmap: &mut Pixmap, layout: &PlotLayout, pane: &LayoutPane) {
    let line = Stroke {
        width: 1.2,
        ..Stroke::default()
    };
    let dashed = Stroke {
        width: 1.2,
        dash: StrokeDash::new(vec![4.0, 3.0], 0.0),
        ..Stroke::default()
    };
    for lane in &pane.lanes {
        if lane.top + lane.height <= pane.rect.y || lane.top >= pane.rect.bottom() {
            continue;
        }
        let (high, low, mid) = lane_rows(lane);
        let char_w = crate::render::stroke_text::measure_text_width("n", 9.0);
        let (label, _) = elide_middle(&lane.label, max_chars(pane, char_w));
        let label_w = crate::render::stroke_text::measure_text_width(&label, 9.0);
        draw_stroke_text(
            pixmap,
            &label,
            pane.rect.x - 6.0 - label_w,
            mid + 3.0,
            9.0,
            layout.palette.text_muted,
        );
        let mut previous: Option<f32> = None;
        for seg in &lane.segments {
            let seg_color = level_color(seg.level, lane.color, layout);
            let paint = make_paint(seg_color);
            let row = single_row(seg.level, high, low, mid);
            if let (Some(prev), Some(now)) = (previous, row)
                && (prev - now).abs() > 0.5
            {
                stroke_line(pixmap, seg.x0, prev, seg.x0, now, &paint, &line);
            }
            previous = row;
            match seg.level {
                LaneLevel::High => stroke_line(pixmap, seg.x0, high, seg.x1, high, &paint, &line),
                LaneLevel::Low => stroke_line(pixmap, seg.x0, low, seg.x1, low, &paint, &line),
                LaneLevel::Unknown => {
                    stroke_line(pixmap, seg.x0, high, seg.x1, high, &paint, &line);
                    stroke_line(pixmap, seg.x0, low, seg.x1, low, &paint, &line);
                    let steps =
                        ((seg.x1 - seg.x0).max(0.0) / 6.0).floor().clamp(0.0, 180.0) as usize;
                    for s in 0..=steps {
                        let hx = seg.x0 + s as f32 * 6.0;
                        let hx2 = (hx + 5.0).min(seg.x1);
                        if hx2 > hx + 0.5 {
                            stroke_line(pixmap, hx, low, hx2, high, &paint, &line);
                        }
                    }
                    if seg.x1 - seg.x0 > 12.0 {
                        let tw = crate::render::stroke_text::measure_text_width("X", 9.0);
                        draw_stroke_text(
                            pixmap,
                            "X",
                            (seg.x0 + seg.x1 - tw) * 0.5,
                            mid + 3.5,
                            9.0,
                            seg_color,
                        );
                    }
                }
                LaneLevel::HighZ => {
                    stroke_line(pixmap, seg.x0, mid, seg.x1, mid, &paint, &dashed);
                    if seg.x1 - seg.x0 > 12.0 {
                        let tw = crate::render::stroke_text::measure_text_width("Z", 9.0);
                        draw_stroke_text(
                            pixmap,
                            "Z",
                            (seg.x0 + seg.x1 - tw) * 0.5,
                            mid + 3.5,
                            9.0,
                            seg_color,
                        );
                    }
                }
                LaneLevel::Value | LaneLevel::Busy => {
                    stroke_line(pixmap, seg.x0, high, seg.x1, high, &paint, &line);
                    stroke_line(pixmap, seg.x0, low, seg.x1, low, &paint, &line);
                    stroke_line(pixmap, seg.x0, high, seg.x0, low, &paint, &line);
                    if seg.level == LaneLevel::Busy
                        && let Some(rect) =
                            SkiaRect::from_ltrb(seg.x0, high, seg.x1.max(seg.x0 + 1.0), low)
                    {
                        pixmap.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
                    }
                    let text_w = crate::render::stroke_text::measure_text_width(&seg.text, 9.0);
                    if seg.level == LaneLevel::Value && seg.x1 - seg.x0 > text_w + 6.0 {
                        draw_stroke_text(
                            pixmap,
                            &seg.text,
                            (seg.x0 + seg.x1 - text_w) * 0.5,
                            mid + 3.5,
                            9.0,
                            seg_color,
                        );
                    }
                }
            }
        }
    }
    if let Some(own) = &pane.own_x {
        for tick in &own.ticks {
            let w = crate::render::stroke_text::measure_text_width(&tick.label, 9.0);
            draw_stroke_text(
                pixmap,
                &tick.label,
                tick.pos - w * 0.5,
                pane.rect.bottom() + 13.0,
                9.0,
                layout.palette.text_muted,
            );
        }
    }
    for cursor in &pane.y_cursors {
        let paint = make_paint(cursor.color);
        stroke_line(
            pixmap,
            pane.rect.x,
            cursor.y_px,
            pane.rect.right(),
            cursor.y_px,
            &paint,
            &dashed,
        );
        draw_stroke_text(
            pixmap,
            cursor.label,
            pane.rect.x + 4.0,
            cursor.y_px - 3.0,
            9.0,
            cursor.color,
        );
    }
}
