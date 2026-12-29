// SPDX-License-Identifier: GPL-3.0-or-later
//! Axis range resolution, linear/log10 coordinate mapping, and min-max pixel-column decimation.

use crate::WaveformError;
use crate::model::{ScaleMode, Signal, SignalData};
use crate::spec::{PlotPoint, PlotRect, TraceProjection};

pub(crate) fn extract_projected_y(sig: &Signal, projection: TraceProjection) -> Vec<f64> {
    match (&sig.data, projection) {
        (SignalData::Complex(cs), TraceProjection::MagnitudeDb) => {
            cs.iter().map(|c| c.magnitude_db()).collect()
        }
        (SignalData::Complex(cs), TraceProjection::PhaseDeg) => {
            cs.iter().map(|c| c.phase_deg()).collect()
        }
        (SignalData::Complex(cs), TraceProjection::Real) => cs.iter().map(|c| c.re).collect(),
        (SignalData::Real(vs), TraceProjection::MagnitudeDb) => vs
            .iter()
            .map(|&v| crate::model::Complex64::new(v, 0.0).magnitude_db())
            .collect(),
        (SignalData::Real(vs), TraceProjection::PhaseDeg) => vec![0.0; vs.len()],
        (SignalData::Real(vs), TraceProjection::Real) => vs.clone(),
        (SignalData::Digital(_), _) => (0..sig.data.len())
            .map(|i| sig.data.real_at(i).unwrap_or(f64::NAN))
            .collect(),
    }
}

pub(crate) fn finalize_x_range(
    mut lo: f64,
    mut hi: f64,
    scale: ScaleMode,
) -> Result<(f64, f64), WaveformError> {
    if !lo.is_finite() || !hi.is_finite() {
        return Err(WaveformError::InvalidRange);
    }
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    if scale == ScaleMode::Log10 {
        if hi <= 0.0 {
            return Err(WaveformError::InvalidRange);
        }
        if lo <= 0.0 {
            lo = (hi * 1e-6).max(1e-12);
        }
        if (hi - lo).abs() <= lo * 1e-12 {
            lo *= 0.5;
            hi *= 2.0;
        }
    } else if (hi - lo).abs() <= 1e-18 {
        let pad = (lo.abs() * 0.05).max(0.5);
        lo -= pad;
        hi += pad;
    }
    Ok((lo, hi))
}

pub(crate) fn resolve_x_range(
    xs: &[f64],
    explicit: Option<(f64, f64)>,
    scale: ScaleMode,
) -> Result<(f64, f64), WaveformError> {
    let (lo, hi) = if let Some((a, b)) = explicit {
        if !a.is_finite() || !b.is_finite() {
            return Err(WaveformError::InvalidRange);
        }
        if a <= b { (a, b) } else { (b, a) }
    } else {
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        for &x in xs {
            if !x.is_finite() {
                continue;
            }
            if scale == ScaleMode::Log10 && x <= 0.0 {
                continue;
            }
            if x < min_x {
                min_x = x;
            }
            if x > max_x {
                max_x = x;
            }
        }
        if !min_x.is_finite() || !max_x.is_finite() {
            return Err(WaveformError::InvalidRange);
        }
        (min_x, max_x)
    };
    finalize_x_range(lo, hi, scale)
}

pub(crate) fn resolve_y_range_for_scale(
    data_min: f64,
    data_max: f64,
    explicit: Option<(f64, f64)>,
    scale: ScaleMode,
) -> Result<(f64, f64), WaveformError> {
    if let Some((a, b)) = explicit {
        if !a.is_finite() || !b.is_finite() {
            return Err(WaveformError::InvalidRange);
        }
        let (mut lo, mut hi) = if a <= b { (a, b) } else { (b, a) };
        if scale == ScaleMode::Log10 {
            if hi <= 0.0 {
                return Err(WaveformError::InvalidRange);
            }
            if lo <= 0.0 {
                lo = (hi * 1e-6).max(1e-12);
            }
            if (hi - lo).abs() <= lo * 1e-12 {
                lo *= 0.5;
                hi *= 2.0;
            }
            return Ok((lo, hi));
        }
        if (hi - lo).abs() <= 1e-18 {
            return Ok((lo - 0.5, hi + 0.5));
        }
        return Ok((lo, hi));
    }

    if !data_min.is_finite() || !data_max.is_finite() {
        return Ok(if scale == ScaleMode::Log10 {
            (1e-3, 1.0)
        } else {
            (-1.0, 1.0)
        });
    }
    if scale == ScaleMode::Log10 {
        let hi = data_max.max(1e-12) * 1.25;
        let lo = if data_min > 0.0 {
            (data_min * 0.8).max(1e-15)
        } else {
            (hi * 1e-6).max(1e-15)
        };
        let hi = if hi <= lo * 1.05 { lo * 10.0 } else { hi };
        return Ok((lo, hi));
    }

    let span = data_max - data_min;
    if span <= 1e-12 {
        let pad = (data_min.abs() * 0.1).max(0.5);
        Ok((data_min - pad, data_max + pad))
    } else {
        let pad = span * 0.06;
        Ok((data_min - pad, data_max + pad))
    }
}

pub(crate) fn map_x_norm(x: f64, x_min: f64, x_max: f64, scale: ScaleMode) -> Option<f64> {
    if !x.is_finite() {
        return None;
    }
    match scale {
        ScaleMode::Linear => {
            let span = x_max - x_min;
            if span <= 0.0 {
                None
            } else {
                Some((x - x_min) / span)
            }
        }
        ScaleMode::Log10 => {
            if x <= 0.0 || x_min <= 0.0 || x_max <= x_min {
                return None;
            }
            let lmin = x_min.log10();
            let lmax = x_max.log10();
            let span = lmax - lmin;
            if span <= 0.0 {
                None
            } else {
                Some((x.log10() - lmin) / span)
            }
        }
    }
}

pub(crate) fn map_y_norm_for_scale(
    y: f64,
    y_min: f64,
    y_max: f64,
    scale: ScaleMode,
) -> Option<f64> {
    map_x_norm(y, y_min, y_max, scale)
}

/// The part of a trace that the view shows, as (position across the view from 0 to 1, value).
///
/// Where a line runs on past the left or right side, a point is set on that side, so that the line
/// reaches it however few samples the view holds. A curve that leaves on one side and comes back on
/// the same one, such as a hysteresis loop, goes round outside the view (below 0 or above 1), where
/// nothing is drawn. A trace of one sample crosses the whole view.
pub(crate) fn samples_in_view(
    xs: &[f64],
    ys: &[f64],
    (x_min, x_max): (f64, f64),
    x_scale: ScaleMode,
    y_scale: ScaleMode,
) -> Vec<(f64, f64)> {
    let on_scale = |v: f64, scale| v.is_finite() && (scale == ScaleMode::Linear || v > 0.0);
    if xs.len().min(ys.len()) == 1 {
        return match ys.first() {
            Some(&y) if on_scale(y, y_scale) => vec![(0.0, y), (1.0, y)],
            _ => Vec::new(),
        };
    }

    let mut out: Vec<(f64, f64)> = Vec::new();
    // Most plots show the whole trace.
    if let (Some(first), Some(last)) = (xs.first(), xs.last())
        && x_min <= *first
        && *last <= x_max
    {
        out.reserve_exact(xs.len().min(ys.len()));
    }
    let mut before: Option<(f64, f64)> = None;
    let mut was_outside = false;
    let mut push = |u: f64, y: f64, back: bool| {
        if back
            && let Some(&(side, left_at)) = out.last()
            && side == u
        {
            let round = if u > 0.5 { u + 1.0 } else { u - 1.0 };
            out.extend([(round, left_at), (round, y)]);
        }
        out.push((u, y));
    };
    for (&x, &y) in xs.iter().zip(ys) {
        if !on_scale(x, x_scale) || !on_scale(y, y_scale) {
            continue;
        }
        let inside = x_min <= x && x <= x_max;
        if (was_outside || !inside)
            && let Some((x0, y0)) = before
            && !(x0 < x_min && x < x_min || x0 > x_max && x > x_max)
            && let Some(u0) = map_x_norm(x0, x_min, x_max, x_scale)
            && let Some(u1) = map_x_norm(x, x_min, x_max, x_scale)
        {
            let sides = if u0 <= u1 { [0.0, 1.0] } else { [1.0, 0.0] };
            for side in sides {
                if (u0 < side && side < u1) || (u1 < side && side < u0) {
                    let at_side = value_between(y0, y, (side - u0) / (u1 - u0), y_scale);
                    push(side, at_side, std::mem::take(&mut was_outside));
                }
            }
        }
        if !inside {
            was_outside = true;
        } else if let Some(u) = map_x_norm(x, x_min, x_max, x_scale) {
            push(u, y, std::mem::take(&mut was_outside));
        }
        before = Some((x, y));
    }
    out
}

/// The value at `t` (0 to 1) of the straight line that the plot draws from `a` to `b`.
fn value_between(a: f64, b: f64, t: f64, scale: ScaleMode) -> f64 {
    match scale {
        ScaleMode::Linear => a + (b - a) * t,
        ScaleMode::Log10 => 10f64.powf(a.log10() + (b.log10() - a.log10()) * t),
    }
}

/// How far outside the view a line is followed, in widths or heights of the view.
const FOLLOW: f64 = 1.0;

/// Turn the points of [`samples_in_view`] into pixels, with at most four for each pixel column.
///
/// Points outside the view keep their place there, which keeps the slope of a line that
/// leaves the view. Whoever draws them clips them to `rect`. Far away they stop at [`FOLLOW`].
pub(crate) fn project_and_decimate(
    samples: &[(f64, f64)],
    y_min: f64,
    y_max: f64,
    y_scale: ScaleMode,
    rect: PlotRect,
    max_cols: usize,
) -> Vec<PlotPoint> {
    let (low, high) = (-FOLLOW, 1.0 + FOLLOW);
    let pixel = |u: f64, v: f64| PlotPoint {
        x: rect.x + (u.clamp(low, high) as f32) * rect.w,
        y: rect.bottom() - (v.clamp(low, high) as f32) * rect.h,
    };
    let mut raw_pts = Vec::with_capacity(samples.len());
    let mut before: Option<(f64, f64)> = None;
    for &(u, y) in samples {
        let Some(v) = map_y_norm_for_scale(y, y_min, y_max, y_scale) else {
            continue;
        };
        if let Some((u0, v0)) = before {
            let limits = if v0 <= v { [low, high] } else { [high, low] };
            for limit in limits {
                if (v0 < limit && limit < v) || (v < limit && limit < v0) {
                    raw_pts.push(pixel(u0 + (u - u0) * (limit - v0) / (v - v0), limit));
                }
            }
        }
        raw_pts.push(pixel(u, v));
        before = Some((u, v));
    }

    let threshold = max_cols.saturating_mul(4);
    if raw_pts.len() <= threshold || max_cols == 0 {
        return raw_pts;
    }

    // Min-max bucket decimation preserves vertical spikes/ringing inside each pixel column.
    #[derive(Clone, Copy)]
    struct Bucket {
        first: PlotPoint,
        min: PlotPoint,
        max: PlotPoint,
        last: PlotPoint,
    }

    let mut buckets: Vec<Option<Bucket>> = vec![None; max_cols];
    for pt in raw_pts {
        let col = if rect.w <= 0.0 {
            0
        } else {
            let norm = ((pt.x - rect.x) / rect.w).clamp(0.0, 0.999_999);
            ((norm * (max_cols as f32)) as usize).min(max_cols - 1)
        };
        if let Some(Some(b)) = buckets.get_mut(col) {
            if pt.y < b.min.y {
                b.min = pt;
            }
            if pt.y > b.max.y {
                b.max = pt;
            }
            b.last = pt;
        } else if let Some(slot) = buckets.get_mut(col) {
            *slot = Some(Bucket {
                first: pt,
                min: pt,
                max: pt,
                last: pt,
            });
        }
    }

    let mut out = Vec::with_capacity(max_cols * 4);
    for b in buckets.into_iter().flatten() {
        out.push(b.first);
        if b.min.y != b.first.y {
            out.push(b.min);
        }
        if b.max.y != b.first.y && b.max.y != b.min.y {
            out.push(b.max);
        }
        if b.last.y != b.max.y && b.last.y != b.min.y && b.last.y != b.first.y {
            out.push(b.last);
        }
    }
    out
}
