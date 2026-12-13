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

#[allow(clippy::too_many_arguments)]
pub(crate) fn project_and_decimate(
    xs: &[f64],
    ys: &[f64],
    x_min: f64,
    x_max: f64,
    x_scale: ScaleMode,
    y_min: f64,
    y_max: f64,
    y_scale: ScaleMode,
    rect: PlotRect,
    max_cols: usize,
) -> Vec<PlotPoint> {
    let n = xs.len().min(ys.len());
    if n == 1
        && let Some(&y) = ys.first()
        && let Some(uy) = map_y_norm_for_scale(y, y_min, y_max, y_scale)
    {
        let py = rect.bottom() - (uy.clamp(0.0, 1.0) as f32) * rect.h;
        return vec![
            PlotPoint { x: rect.x, y: py },
            PlotPoint {
                x: rect.right(),
                y: py,
            },
        ];
    }

    let mut raw_pts = Vec::new();
    for i in 0..n {
        let (Some(&x), Some(&y)) = (xs.get(i), ys.get(i)) else {
            break;
        };
        if x < x_min || x > x_max {
            continue;
        }
        let Some(ux) = map_x_norm(x, x_min, x_max, x_scale) else {
            continue;
        };
        let Some(uy) = map_y_norm_for_scale(y, y_min, y_max, y_scale) else {
            continue;
        };
        let px = rect.x + (ux.clamp(0.0, 1.0) as f32) * rect.w;
        let py = rect.bottom() - (uy.clamp(0.0, 1.0) as f32) * rect.h;
        raw_pts.push(PlotPoint { x: px, y: py });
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
