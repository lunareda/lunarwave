// SPDX-License-Identifier: GPL-3.0-or-later
//! The FerroSignal mark from the FerroMicro brand file `ferrosignal.svg`, drawn as shapes on its 64x64
//! grid so it is sharp at any size in the menu bar and the About window. The colours are the
//! mark's own Gruvbox values, the same in every theme. FerroSchem draws the same mark.

use egui::epaint::QuadraticBezierShape;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};

const TILE: Color32 = Color32::from_rgb(0xfa, 0xbd, 0x2f);
const INK: Color32 = Color32::from_rgb(0x1d, 0x20, 0x21);

/// Below this many points the faint background grid is left out.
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
    if side >= DETAIL_PX {
        let faint = pen(1.0, INK.gamma_multiply(0.22));
        for x in [13.0, 29.0, 45.0] {
            painter.line_segment([p(x, 3.0), p(x, 61.0)], faint);
        }
        for y in [18.0, 34.0, 50.0] {
            painter.line_segment([p(3.0, y), p(61.0, y)], faint);
        }
    }
    // Round ends and joins, as the SVG draws them.
    let line = |points: &[(f32, f32)], stroke: Stroke| {
        let mapped: Vec<Pos2> = points.iter().map(|&(x, y)| p(x, y)).collect();
        for &at in &mapped {
            painter.circle_filled(at, stroke.width * 0.5, stroke.color);
        }
        painter.add(Shape::line(mapped, stroke));
    };
    let thin = pen(4.5, INK);
    line(&[(13.0, 32.0), (21.0, 32.0)], thin);
    line(&[(21.0, 20.0), (21.0, 44.0)], thin);
    line(&[(29.0, 14.0), (29.0, 50.0)], pen(5.5, INK));
    line(&[(29.0, 34.0), (45.0, 34.0)], thin);
    // `M29 18 Q32.5 9 36 18 T43 18 T50 18`: each `T` mirrors the last control point.
    for [a, c, b] in [
        [(29.0, 18.0), (32.5, 9.0), (36.0, 18.0)],
        [(36.0, 18.0), (39.5, 27.0), (43.0, 18.0)],
        [(43.0, 18.0), (46.5, 9.0), (50.0, 18.0)],
    ] {
        painter.add(QuadraticBezierShape::from_points_stroke(
            [p(a.0, a.1), p(c.0, c.1), p(b.0, b.1)],
            false,
            Color32::TRANSPARENT,
            thin,
        ));
    }
    painter.circle_filled(p(50.0, 18.0), thin.width * 0.5, INK);
    painter.add(Shape::convex_polygon(
        vec![p(31.0, 34.0), p(38.0, 30.0), p(38.0, 38.0)],
        INK,
        Stroke::NONE,
    ));
}
