// SPDX-License-Identifier: GPL-3.0-or-later
//! Fewer points for a long X-Y curve, without a change to what it looks like.
//!
//! An X-Y curve has no pixel columns to thin by, and leaving out every n-th sample loses the edges of
//! a fast signal. A long run mostly draws the same curve again, so the parts that reach no new pixel
//! are left out instead.

use crate::spec::{PlotPoint, PlotRect};

/// A place on an X-Y curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurvePoint {
    /// Where it is on the plot's shared X axis: its time or frequency.
    pub x: f64,
    /// The value of the signal along the pane's own horizontal axis.
    pub horizontal: f64,
    /// The value of the trace.
    pub vertical: f64,
}

/// Ends a line inside a curve: the next point starts a new one.
pub(crate) const GAP: CurvePoint = CurvePoint {
    x: f64::NAN,
    horizontal: f64::NAN,
    vertical: f64::NAN,
};

impl CurvePoint {
    fn is_gap(&self) -> bool {
        self.horizontal.is_nan() || self.vertical.is_nan()
    }

    /// The point at `t` (0 to 1) of the straight line from here to `to`.
    #[must_use]
    pub fn toward(&self, to: &Self, t: f64) -> Self {
        let between = |a: f64, b: f64| a + (b - a) * t;
        Self {
            x: between(self.x, to.x),
            horizontal: between(self.horizontal, to.horizontal),
            vertical: between(self.vertical, to.vertical),
        }
    }
}

/// The parts of `curve` in the view and one view around it. `unit` gives a point's place in the view,
/// from 0 to 1 both ways. Deep in a zoom the rest is too far away for pixel numbers.
pub(crate) fn clip_curve(
    curve: &[CurvePoint],
    unit: impl Fn(&CurvePoint) -> (f64, f64),
) -> Vec<CurvePoint> {
    let mut out: Vec<CurvePoint> = Vec::with_capacity(curve.len());
    let mut before: Option<(CurvePoint, (f64, f64))> = None;
    // Whether `out` ends with `before`.
    let mut joined = false;
    for &next in curve {
        if next.is_gap() {
            before = None;
            joined = false;
            continue;
        }
        let to = unit(&next);
        if let Some((prev, at)) = before {
            let (mut start, mut end) = (0.0_f64, 1.0_f64);
            for (a, b) in [(at.0, to.0), (at.1, to.1)] {
                if (-1.0..=2.0).contains(&a) && (-1.0..=2.0).contains(&b) {
                    continue;
                }
                if a == b {
                    end = -1.0;
                    continue;
                }
                let (t0, t1) = ((-1.0 - a) / (b - a), (2.0 - a) / (b - a));
                start = start.max(t0.min(t1));
                end = end.min(t0.max(t1));
            }
            if start <= end {
                if !joined || start > 0.0 {
                    if !out.is_empty() {
                        out.push(GAP);
                    }
                    out.push(if start > 0.0 {
                        prev.toward(&next, start)
                    } else {
                        prev
                    });
                }
                out.push(if end < 1.0 {
                    prev.toward(&next, end)
                } else {
                    next
                });
                joined = end >= 1.0;
            } else {
                joined = false;
            }
        }
        before = Some((next, to));
    }
    out
}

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
    curve: Vec<CurvePoint>,
    pixel: impl Fn(&CurvePoint) -> PlotPoint,
    rect: PlotRect,
    enough: usize,
) -> Vec<CurvePoint> {
    if curve.len() <= enough {
        return curve;
    }
    let mut reached = Reached::new(rect);
    let mut out: Vec<CurvePoint> = Vec::new();
    let mut before: Option<(CurvePoint, PlotPoint)> = None;
    // What was left out since the last point of `out`, while it is short.
    let mut skipped: Vec<CurvePoint> = Vec::new();
    let mut skipped_len = f32::INFINITY;
    for next in curve {
        if next.is_gap() {
            before = None;
            continue;
        }
        let to = pixel(&next);
        let Some((prev, at)) = before else {
            before = Some((next, to));
            skipped_len = f32::INFINITY;
            continue;
        };
        let length = (to.x - at.x).hypot(to.y - at.y);
        if length < SAME_POINT {
            continue;
        }
        if reached.walk(at, to) {
            if skipped_len <= SHORT {
                out.append(&mut skipped);
            } else {
                if !out.is_empty() {
                    out.push(GAP);
                }
                out.push(prev);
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
        before = Some((next, to));
    }
    out
}
