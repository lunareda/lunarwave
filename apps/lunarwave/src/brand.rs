// SPDX-License-Identifier: GPL-3.0-or-later
//! The LunarWave mark from the LunarEDA brand file `lunarwave.svg`, drawn as shapes on its 64x64
//! grid so it is sharp at any size in the menu bar and the About window. The colours are the
//! mark's own Gruvbox values, the same in every theme. LunarSchem draws the same mark.

use egui::epaint::CubicBezierShape;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};

const TILE: Color32 = Color32::from_rgb(0xfa, 0xbd, 0x2f);
/// The output signal has the tile's colour.
const WAVE: Color32 = TILE;
const STEP: Color32 = Color32::from_rgb(0xfb, 0xf1, 0xc7);
const INK: Color32 = Color32::from_rgb(0x1d, 0x20, 0x21);

/// Below this many points the bolder mark of `lunarwave-favicon.svg` is drawn.
const DETAIL_PX: f32 = 28.0;

/// Take a square `side` points wide from `ui` and draw the mark in it.
pub fn mark(ui: &mut Ui, side: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    paint(ui.painter(), rect);
}

/// Draw the mark in the largest square that fits `rect`.
pub fn paint(painter: &Painter, rect: Rect) {
    let side = rect.width().min(rect.height());
    if !side.is_finite() || side <= 1.0 {
        return;
    }
    let origin = Pos2::new(rect.center().x - side * 0.5, rect.center().y - side * 0.5);
    let scale = side / 64.0;
    let p = |x: f32, y: f32| Pos2::new(origin.x + x * scale, origin.y + y * scale);
    let pen = |width: f32, color: Color32| Stroke::new((width * scale).max(1.0), color);

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few points, clamped
    let round = (14.0 * scale).round().clamp(0.0, 255.0) as u8;
    painter.rect_filled(
        Rect::from_min_max(p(0.0, 0.0), p(64.0, 64.0)),
        CornerRadius::same(round),
        TILE,
    );
    // Round ends and joins, as the SVG draws them.
    let line = |points: &[(f32, f32)], stroke: Stroke| {
        let mapped: Vec<Pos2> = points.iter().map(|&(x, y)| p(x, y)).collect();
        for &at in &mapped {
            painter.circle_filled(at, stroke.width * 0.5, stroke.color);
        }
        painter.add(Shape::line(mapped, stroke));
    };
    let small = side < DETAIL_PX;
    let moon = if small { 28.0 } else { 25.0 };
    painter.circle_filled(p(32.0, 32.0), moon * scale, INK);
    // The amplifier's output behind the input step, both as in the SVG. The small mark is bolder
    // and leaves the end points out.
    let (curve, step, out_pen, in_pen) = if small {
        (
            [
                (23.5, 43.0),
                (33.0, 32.0),
                (37.0, 26.0),
                (42.0, 22.0),
                (51.0, 21.5),
            ],
            [(12.0, 46.0), (20.5, 46.0), (20.5, 16.0), (39.0, 16.0)],
            pen(6.4, WAVE),
            pen(4.6, STEP),
        )
    } else {
        (
            [
                (25.5, 41.0),
                (32.0, 32.0),
                (36.0, 26.0),
                (40.0, 22.5),
                (48.0, 22.0),
            ],
            [(16.0, 44.0), (23.5, 44.0), (23.5, 20.0), (41.0, 20.0)],
            pen(4.4, WAVE),
            pen(3.2, STEP),
        )
    };
    let [start, bend, c1, c2, end] = curve;
    line(&[start, bend], out_pen);
    painter.add(CubicBezierShape::from_points_stroke(
        [bend, c1, c2, end].map(|(x, y)| p(x, y)),
        false,
        Color32::TRANSPARENT,
        out_pen,
    ));
    painter.circle_filled(p(end.0, end.1), out_pen.width * 0.5, WAVE);
    line(&step, in_pen);
    if !small {
        painter.circle_filled(p(15.5, 44.0), 3.6 * scale, STEP);
        painter.circle_filled(p(49.0, 22.0), 4.2 * scale, WAVE);
    }
}
