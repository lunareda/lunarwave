// SPDX-License-Identifier: GPL-3.0-or-later
//! Fewer points for a long X-Y curve, without a change to what it looks like.
//!
//! An X-Y curve has no pixel columns to thin by, and leaving out every n-th sample loses the edges of
//! a fast signal. A long run mostly draws the same curve again, so the parts that reach no new pixel
//! are left out instead.

use crate::spec::{PlotPoint, PlotRect};

/// Ends a line inside [`LayoutPolyline::points`](super::LayoutPolyline::points): the next point
/// starts a new one.
pub(crate) const GAP: PlotPoint = PlotPoint {
    x: f32::NAN,
    y: f32::NAN,
};

/// Points closer together than this, in pixels, count as one.
const SAME_POINT: f32 = 0.5;

/// A part this short, in pixels, is drawn even where the curve has been, so that a line has no holes.
const SHORT: f32 = 4.0;

/// How many strokes [`Reached`] remembers.
const REMEMBERED: usize = 1 << 14;

/// The pixels of a pane that a curve has reached.
struct Reached {
    rect: PlotRect,
    width: usize,
    seen: Vec<bool>,
    /// The ends, in whole pixels, of strokes walked before. A long run repeats its strokes, and
    /// looking one up is much faster than walking it.
    strokes: Vec<Option<[i32; 4]>>,
}

impl Reached {
    fn new(rect: PlotRect) -> Self {
        let width = rect.w.max(0.0) as usize + 1;
        let height = rect.h.max(0.0) as usize + 1;
        Self {
            rect,
            width,
            seen: vec![false; width.saturating_mul(height)],
            strokes: vec![None; REMEMBERED],
        }
    }

    /// Walk from `a` to `b`. Returns whether the pane shows a pixel there that is new.
    fn walk(&mut self, a: PlotPoint, b: PlotPoint) -> bool {
        let ends = [a.x, a.y, b.x, b.y].map(|v| v.round() as i32);
        let mixed = ends.iter().fold(0_u32, |sum, end| {
            (sum ^ *end as u32)
                .wrapping_mul(0x9E37_79B1)
                .rotate_left(15)
        });
        if let Some(slot) = self.strokes.get_mut(mixed as usize % REMEMBERED) {
            if *slot == Some(ends) {
                return false;
            }
            *slot = Some(ends);
        }
        let (ax, ay) = (a.x - self.rect.x, a.y - self.rect.y);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        // The part of the way, from 0 to 1, that is inside the pane.
        let (mut from, mut to) = (0.0_f32, 1.0_f32);
        for (start, delta, size) in [(ax, dx, self.rect.w), (ay, dy, self.rect.h)] {
            if delta == 0.0 {
                if start < 0.0 || start > size {
                    return false;
                }
                continue;
            }
            let (t0, t1) = (-start / delta, (size - start) / delta);
            from = from.max(t0.min(t1));
            to = to.min(t0.max(t1));
        }
        if from > to {
            return false;
        }
        let steps = ((to - from) * dx.abs().max(dy.abs())).ceil().max(1.0);
        let mut new = false;
        for step in 0..=steps as usize {
            let t = from + (to - from) * (step as f32 / steps);
            let (col, row) = ((ax + dx * t) as usize, (ay + dy * t) as usize);
            if let Some(seen) = self
                .seen
                .get_mut(row * self.width + col.min(self.width - 1))
            {
                new |= !*seen;
                *seen = true;
            }
        }
        new
    }
}

/// `curve` without the parts that change nothing in the picture, when it has more than `enough`
/// points. A [`GAP`] stands where a part is left out.
pub(crate) fn thin_curve(
    curve: impl ExactSizeIterator<Item = PlotPoint>,
    rect: PlotRect,
    enough: usize,
) -> Vec<PlotPoint> {
    if curve.len() <= enough {
        return curve.collect();
    }
    let mut reached = Reached::new(rect);
    let mut out: Vec<PlotPoint> = Vec::new();
    let mut at = GAP;
    // What was left out since the last point of `out`, while it is short.
    let mut skipped: Vec<PlotPoint> = Vec::new();
    let mut skipped_len = f32::INFINITY;
    for next in curve {
        if !next.is_drawn() || !at.is_drawn() {
            at = next;
            skipped_len = f32::INFINITY;
            continue;
        }
        let length = (next.x - at.x).hypot(next.y - at.y);
        if length < SAME_POINT {
            continue;
        }
        if reached.walk(at, next) {
            if skipped_len <= SHORT {
                out.append(&mut skipped);
            } else {
                if !out.is_empty() {
                    out.push(GAP);
                }
                out.push(at);
            }
            out.push(next);
            skipped.clear();
            skipped_len = 0.0;
        } else {
            skipped_len += length;
            if skipped_len <= SHORT {
                skipped.push(next);
            }
        }
        at = next;
    }
    out
}
