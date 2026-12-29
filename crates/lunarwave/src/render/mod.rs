// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure-Rust offscreen SVG and `tiny-skia` PNG waveform plot renderers (`wasm32`-clean).

mod panes;
pub mod stroke_text;

use std::fmt::Write as _;

use tiny_skia::{
    Color as SkiaColor, FillRule, LineCap, LineJoin, Mask, Paint, PathBuilder, Pixmap,
    Rect as SkiaRect, Stroke, StrokeDash,
};

use crate::WaveformError;
use crate::layout::notes::write_svg_notes;
use crate::layout::{LayoutPane, PlotLayout, build_multi_plot_layout, build_plot_layout};
use crate::model::{Plot, WaveformDataset};
use crate::render::panes::{render_png_pane_extras, write_svg_pane_extras};
use crate::render::stroke_text::{layout_text_segments, measure_text_width};
use crate::spec::{LineStyle, MAX_PLOT_DIM, PlotColor, PlotSpec};

/// Render `plot` according to `spec` into a standalone XML `<svg>` string.
pub fn render_plot_svg(plot: &Plot, spec: &PlotSpec) -> Result<String, WaveformError> {
    let layout = build_plot_layout(plot, spec)?;
    Ok(render_layout_svg(&layout))
}

/// Render an overlaid multi-corner / multi-plot [`WaveformDataset`] into `<svg>` text.
pub fn render_multi_plot_svg(
    dataset: &WaveformDataset,
    primary_plot_index: usize,
    spec: &PlotSpec,
) -> Result<String, WaveformError> {
    let layout = build_multi_plot_layout(dataset, primary_plot_index, spec)?;
    Ok(render_layout_svg(&layout))
}

fn render_layout_svg(layout: &PlotLayout) -> String {
    let mut svg = String::with_capacity(4096);
    let pal = &layout.palette;

    let _ = writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#,
        w = layout.width,
        h = layout.height
    );
    let _ = writeln!(
        svg,
        r#"  <rect x="0" y="0" width="{}" height="{}" fill="{}" />"#,
        layout.width,
        layout.height,
        pal.background.to_hex_rgb()
    );

    if !layout.title.is_empty() {
        let _ = writeln!(
            svg,
            r#"  <text x="74" y="21" font-family="ui-monospace, monospace" font-size="13" font-weight="600" fill="{}">{}</text>"#,
            pal.text.to_hex_rgb(),
            xml_escape(&layout.title)
        );
    }

    for (pane_idx, pane) in layout.panes.iter().enumerate() {
        write_svg_pane(&mut svg, layout, pane, pane_idx);
        write_svg_pane_extras(&mut svg, layout, pane);
    }

    for cursor in &layout.cursors {
        let top = layout.panes.first().map_or(34.0, |p| p.rect.y);
        let bottom = layout
            .panes
            .last()
            .map_or(layout.height as f32 - 36.0, |p| p.rect.bottom());
        let _ = writeln!(
            svg,
            r#"  <line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{}" stroke-width="1.2" stroke-dasharray="4 3" />"#,
            cursor.x_px,
            top,
            cursor.x_px,
            bottom,
            cursor.color.to_hex_rgb()
        );
        let _ = writeln!(
            svg,
            r#"  <text x="{:.2}" y="{:.2}" font-family="ui-monospace, monospace" font-size="10" fill="{}">{}</text>"#,
            cursor.x_px + 3.0,
            top + 12.0,
            cursor.color.to_hex_rgb(),
            cursor.label
        );
    }

    write_svg_notes(&mut svg, layout);

    // X-axis tick labels under the bottom pane.
    if let Some(last_pane) = layout.panes.last().filter(|p| p.own_x.is_none()) {
        let label_y = last_pane.rect.bottom() + 16.0;
        for tick in &layout.x_ticks {
            let _ = writeln!(
                svg,
                r#"  <text x="{:.2}" y="{:.2}" text-anchor="middle" font-family="ui-monospace, monospace" font-size="10" fill="{}">{}</text>"#,
                tick.pos,
                label_y,
                pal.text_muted.to_hex_rgb(),
                xml_escape(&tick.label)
            );
        }
    }

    let _ = writeln!(svg, "</svg>");
    svg
}

fn write_svg_pane(svg: &mut String, layout: &PlotLayout, pane: &LayoutPane, pane_idx: usize) {
    let pal = &layout.palette;
    let r = pane.rect;
    // An X-Y pane draws its grid from its own horizontal axis.
    let (x_ticks, x_minor): (&[crate::layout::LayoutTick], &[f32]) = match &pane.own_x {
        Some(own) => (&own.ticks, &[]),
        None => (&layout.x_ticks, &layout.x_minor_ticks),
    };
    let clip_id = format!("pane-clip-{pane_idx}");
    let _ = writeln!(
        svg,
        r#"  <defs><clipPath id="{clip_id}"><rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" /></clipPath></defs>"#,
        r.x, r.y, r.w, r.h
    );
    let _ = writeln!(
        svg,
        r#"  <rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{}" stroke="{}" stroke-width="1" />"#,
        r.x,
        r.y,
        r.w,
        r.h,
        pal.plot_bg.to_hex_rgb(),
        pal.border.to_hex_rgb()
    );

    if layout.show_grid {
        if layout.show_minor_grid {
            let minor_hex = pal.grid_minor.to_hex_rgb();
            let minor_opacity = f32::from(pal.grid_minor.a) / 255.0;
            for &x in x_minor {
                let _ = writeln!(
                    svg,
                    r#"  <line x1="{x:.2}" y1="{:.2}" x2="{x:.2}" y2="{:.2}" stroke="{minor_hex}" stroke-opacity="{minor_opacity:.2}" stroke-width="0.75" />"#,
                    r.y,
                    r.bottom()
                );
            }
            for &y in &pane.y_minor_ticks {
                let _ = writeln!(
                    svg,
                    r#"  <line x1="{:.2}" y1="{y:.2}" x2="{:.2}" y2="{y:.2}" stroke="{minor_hex}" stroke-opacity="{minor_opacity:.2}" stroke-width="0.75" />"#,
                    r.x,
                    r.right()
                );
            }
        }
        let grid_hex = pal.grid.to_hex_rgb();
        let grid_opacity = f32::from(pal.grid.a) / 255.0;
        for tick in x_ticks {
            let _ = writeln!(
                svg,
                r#"  <line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{}" stroke-opacity="{:.2}" stroke-width="1" />"#,
                tick.pos,
                r.y,
                tick.pos,
                r.bottom(),
                grid_hex,
                grid_opacity
            );
        }
        for tick in &pane.y_ticks {
            let _ = writeln!(
                svg,
                r#"  <line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{}" stroke-opacity="{:.2}" stroke-width="1" />"#,
                r.x,
                tick.pos,
                r.right(),
                tick.pos,
                grid_hex,
                grid_opacity
            );
        }
    }

    for tick in &pane.y_ticks {
        let _ = writeln!(
            svg,
            r#"  <text x="{:.2}" y="{:.2}" text-anchor="end" font-family="ui-monospace, monospace" font-size="10" fill="{}">{}</text>"#,
            r.x - 6.0,
            tick.pos + 3.0,
            pal.text_muted.to_hex_rgb(),
            xml_escape(&tick.label)
        );
    }

    if let Some(right) = &pane.right_y {
        for tick in &right.y_ticks {
            let _ = writeln!(
                svg,
                r#"  <text x="{:.2}" y="{:.2}" text-anchor="start" font-family="ui-monospace, monospace" font-size="10" fill="{}">{}</text>"#,
                r.right() + 6.0,
                tick.pos + 3.0,
                pal.text_muted.to_hex_rgb(),
                xml_escape(&tick.label)
            );
        }
    }

    if let Some(title) = &pane.title {
        let _ = writeln!(
            svg,
            r#"  <text x="{:.2}" y="{:.2}" font-family="ui-monospace, monospace" font-size="10" fill="{}">{}</text>"#,
            r.x + 6.0,
            r.y - 5.0,
            pal.text_muted.to_hex_rgb(),
            xml_escape(title)
        );
    }

    let _ = writeln!(svg, r#"  <g clip-path="url(#{clip_id})">"#);
    for line in &pane.polylines {
        let dash_attr = match line.line_style {
            LineStyle::Solid => "",
            LineStyle::Dashed => r#" stroke-dasharray="6 4""#,
            LineStyle::Dotted => r#" stroke-dasharray="2 3""#,
        };
        for points in line.lines() {
            let _ = write!(
                svg,
                r#"    <polyline fill="none" stroke="{}" stroke-width="{:.2}" stroke-linejoin="round"{dash_attr} points=""#,
                line.color.to_hex_rgb(),
                line.line_width.clamp(0.5, 6.0),
            );
            for (i, pt) in points.iter().enumerate() {
                if i > 0 {
                    svg.push(' ');
                }
                let _ = write!(svg, "{:.2},{:.2}", pt.x, pt.y);
            }
            let _ = writeln!(svg, r#"" />"#);
        }
    }
    let _ = writeln!(svg, "  </g>");

    if layout.show_legend {
        let mut lx = r.x + 8.0;
        let ly = r.y + 14.0;
        let max_legend_x = r.right() - 78.0;
        for (idx, line) in pane.polylines.iter().enumerate() {
            let item_w = 20.0 + (line.label.chars().count() as f32) * 6.5;
            if idx > 0 && lx + item_w > max_legend_x {
                let remaining = pane.polylines.len() - idx;
                let _ = writeln!(
                    svg,
                    r#"  <text x="{:.2}" y="{:.2}" font-family="ui-monospace, monospace" font-size="10" fill="{}">+{remaining} more</text>"#,
                    lx,
                    ly,
                    pal.text_muted.to_hex_rgb(),
                );
                break;
            }
            let _ = writeln!(
                svg,
                r#"  <rect x="{:.2}" y="{:.2}" width="8" height="3" fill="{}" />"#,
                lx,
                ly - 5.0,
                line.color.to_hex_rgb()
            );
            let _ = writeln!(
                svg,
                r#"  <text x="{:.2}" y="{:.2}" font-family="ui-monospace, monospace" font-size="10" fill="{}">{}</text>"#,
                lx + 11.0,
                ly,
                pal.text.to_hex_rgb(),
                xml_escape(&line.label)
            );
            lx += item_w;
        }
    }
}

/// Render `plot` according to `spec` into PNG-encoded bytes using `tiny-skia`.
pub fn render_plot_png(plot: &Plot, spec: &PlotSpec) -> Result<Vec<u8>, WaveformError> {
    let layout = build_plot_layout(plot, spec)?;
    render_layout_png(&layout)
}

/// Render an overlaid multi-corner / multi-plot [`WaveformDataset`] into PNG-encoded bytes.
pub fn render_multi_plot_png(
    dataset: &WaveformDataset,
    primary_plot_index: usize,
    spec: &PlotSpec,
) -> Result<Vec<u8>, WaveformError> {
    let layout = build_multi_plot_layout(dataset, primary_plot_index, spec)?;
    render_layout_png(&layout)
}

fn render_layout_png(layout: &PlotLayout) -> Result<Vec<u8>, WaveformError> {
    let Some(mut pixmap) = Pixmap::new(layout.width, layout.height) else {
        return Err(WaveformError::InvalidDimensions {
            width: layout.width,
            height: layout.height,
            max: MAX_PLOT_DIM,
        });
    };

    let pal = &layout.palette;
    pixmap.fill(to_skia_color(pal.background));

    if !layout.title.is_empty() {
        draw_stroke_text(&mut pixmap, &layout.title, 74.0, 12.0, 11.0, pal.text);
    }

    for pane in &layout.panes {
        render_png_pane(&mut pixmap, layout, pane);
        render_png_pane_extras(&mut pixmap, layout, pane);
    }

    for cursor in &layout.cursors {
        let top = layout.panes.first().map_or(34.0, |p| p.rect.y);
        let bottom = layout
            .panes
            .last()
            .map_or(layout.height as f32 - 36.0, |p| p.rect.bottom());
        let paint = make_paint(cursor.color);
        let stroke = Stroke {
            width: 1.3,
            dash: StrokeDash::new(vec![4.0, 3.0], 0.0),
            ..Stroke::default()
        };
        stroke_line(
            &mut pixmap,
            cursor.x_px,
            top,
            cursor.x_px,
            bottom,
            &paint,
            &stroke,
        );
        draw_stroke_text(
            &mut pixmap,
            cursor.label,
            cursor.x_px + 4.0,
            top + 4.0,
            9.0,
            cursor.color,
        );
    }

    for note in &layout.notes {
        if note.arrow {
            let paint = make_paint(layout.palette.text);
            let stroke = Stroke {
                width: 1.0,
                ..Stroke::default()
            };
            stroke_line(
                &mut pixmap,
                note.text_x,
                note.text_y,
                note.x_px,
                note.y_px,
                &paint,
                &stroke,
            );
        }
        draw_stroke_text(
            &mut pixmap,
            &note.text,
            note.text_x,
            note.text_y - 9.0,
            9.5,
            layout.palette.text,
        );
    }

    if let Some(last_pane) = layout.panes.last().filter(|p| p.own_x.is_none()) {
        let label_y = last_pane.rect.bottom() + 10.0;
        for tick in &layout.x_ticks {
            let w = measure_text_width(&tick.label, 8.5);
            draw_stroke_text(
                &mut pixmap,
                &tick.label,
                tick.pos - w * 0.5,
                label_y,
                8.5,
                pal.text_muted,
            );
        }
    }

    pixmap
        .encode_png()
        .map_err(|err| WaveformError::EncodeFailed(err.to_string()))
}

fn render_png_pane(pixmap: &mut Pixmap, layout: &PlotLayout, pane: &LayoutPane) {
    let pal = &layout.palette;
    let r = pane.rect;
    // An X-Y pane draws its grid from its own horizontal axis.
    let (x_ticks, x_minor): (&[crate::layout::LayoutTick], &[f32]) = match &pane.own_x {
        Some(own) => (&own.ticks, &[]),
        None => (&layout.x_ticks, &layout.x_minor_ticks),
    };

    if let Some(fill_rect) = SkiaRect::from_xywh(r.x, r.y, r.w, r.h) {
        let bg_paint = make_paint(pal.plot_bg);
        pixmap.fill_rect(fill_rect, &bg_paint, tiny_skia::Transform::identity(), None);
    }

    if layout.show_grid {
        if layout.show_minor_grid {
            let minor_paint = make_paint(pal.grid_minor);
            let minor_stroke = Stroke {
                width: 0.75,
                ..Stroke::default()
            };
            for &x in x_minor {
                stroke_line(pixmap, x, r.y, x, r.bottom(), &minor_paint, &minor_stroke);
            }
            for &y in &pane.y_minor_ticks {
                stroke_line(pixmap, r.x, y, r.right(), y, &minor_paint, &minor_stroke);
            }
        }
        let grid_paint = make_paint(pal.grid);
        let grid_stroke = Stroke {
            width: 1.0,
            ..Stroke::default()
        };
        for tick in x_ticks {
            stroke_line(
                pixmap,
                tick.pos,
                r.y,
                tick.pos,
                r.bottom(),
                &grid_paint,
                &grid_stroke,
            );
        }
        for tick in &pane.y_ticks {
            stroke_line(
                pixmap,
                r.x,
                tick.pos,
                r.right(),
                tick.pos,
                &grid_paint,
                &grid_stroke,
            );
        }
    }

    // Pane border.
    let border_paint = make_paint(pal.border);
    let border_stroke = Stroke {
        width: 1.0,
        ..Stroke::default()
    };
    stroke_rect(pixmap, r.x, r.y, r.w, r.h, &border_paint, &border_stroke);

    // Left Y ticks.
    for tick in &pane.y_ticks {
        let w = measure_text_width(&tick.label, 8.5);
        draw_stroke_text(
            pixmap,
            &tick.label,
            (r.x - w - 6.0).max(2.0),
            tick.pos - 4.0,
            8.5,
            pal.text_muted,
        );
    }

    // Right Y ticks (when dual-axis pane is active).
    if let Some(right) = &pane.right_y {
        for tick in &right.y_ticks {
            draw_stroke_text(
                pixmap,
                &tick.label,
                r.right() + 6.0,
                tick.pos - 4.0,
                8.5,
                pal.text_muted,
            );
        }
    }

    if let Some(title) = &pane.title {
        draw_stroke_text(pixmap, title, r.x + 4.0, r.y - 12.0, 8.5, pal.text_muted);
    }

    // Trace polylines, clipped to the pane.
    let mut clip = Mask::new(pixmap.width(), pixmap.height());
    if let (Some(mask), Some(area)) = (&mut clip, SkiaRect::from_xywh(r.x, r.y, r.w, r.h)) {
        let area = PathBuilder::from_rect(area);
        mask.fill_path(
            &area,
            FillRule::Winding,
            true,
            tiny_skia::Transform::identity(),
        );
    }
    for line in &pane.polylines {
        let mut pb = PathBuilder::new();
        for points in line.lines() {
            for (i, pt) in points.iter().enumerate() {
                if i == 0 {
                    pb.move_to(pt.x, pt.y);
                } else {
                    pb.line_to(pt.x, pt.y);
                }
            }
        }
        if let Some(path) = pb.finish() {
            let dash = match line.line_style {
                LineStyle::Solid => None,
                LineStyle::Dashed => StrokeDash::new(vec![6.0, 4.0], 0.0),
                LineStyle::Dotted => StrokeDash::new(vec![2.0, 3.0], 0.0),
            };
            let trace_stroke = Stroke {
                width: line.line_width.clamp(0.5, 6.0),
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                dash,
                ..Stroke::default()
            };
            let paint = make_paint(line.color);
            pixmap.stroke_path(
                &path,
                &paint,
                &trace_stroke,
                tiny_skia::Transform::identity(),
                clip.as_ref(),
            );
        }
    }

    if layout.show_legend {
        let mut lx = r.x + 8.0;
        let ly = r.y + 8.0;
        let max_legend_x = r.right() - 78.0;
        for (idx, line) in pane.polylines.iter().enumerate() {
            let item_w = 22.0 + measure_text_width(&line.label, 8.5);
            if idx > 0 && lx + item_w > max_legend_x {
                let remaining = pane.polylines.len() - idx;
                let more = format!("+{remaining} more");
                draw_stroke_text(pixmap, &more, lx, ly, 8.5, pal.text_muted);
                break;
            }
            if let Some(swatch) = SkiaRect::from_xywh(lx, ly + 2.5, 9.0, 3.0) {
                let swatch_paint = make_paint(line.color);
                pixmap.fill_rect(
                    swatch,
                    &swatch_paint,
                    tiny_skia::Transform::identity(),
                    None,
                );
            }
            draw_stroke_text(pixmap, &line.label, lx + 12.0, ly, 8.5, pal.text);
            lx += item_w;
        }
    }
}

fn to_skia_color(c: PlotColor) -> SkiaColor {
    SkiaColor::from_rgba8(c.r, c.g, c.b, c.a)
}

pub(crate) fn make_paint(c: PlotColor) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(to_skia_color(c));
    paint.anti_alias = true;
    paint
}

pub(crate) fn stroke_line(
    pixmap: &mut Pixmap,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    paint: &Paint<'_>,
    stroke: &Stroke,
) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(path) = pb.finish() {
        pixmap.stroke_path(&path, paint, stroke, tiny_skia::Transform::identity(), None);
    }
}

pub(crate) fn stroke_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    paint: &Paint<'_>,
    stroke: &Stroke,
) {
    let Some(rect) = SkiaRect::from_xywh(x, y, w, h) else {
        return;
    };
    let path = PathBuilder::from_rect(rect);
    pixmap.stroke_path(&path, paint, stroke, tiny_skia::Transform::identity(), None);
}

pub(crate) fn draw_stroke_text(
    pixmap: &mut Pixmap,
    text: &str,
    x: f32,
    y: f32,
    font_px: f32,
    color: PlotColor,
) {
    let segs = layout_text_segments(text, x, y, font_px);
    if segs.is_empty() {
        return;
    }
    let mut pb = PathBuilder::new();
    for (x0, y0, x1, y1) in segs {
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
    }
    if let Some(path) = pb.finish() {
        let paint = make_paint(color);
        let stroke = Stroke {
            width: (font_px * 0.12).clamp(0.9, 2.0),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(
            &path,
            &paint,
            &stroke,
            tiny_skia::Transform::identity(),
            None,
        );
    }
}

pub(crate) fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}
