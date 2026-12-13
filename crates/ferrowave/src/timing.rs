// SPDX-License-Identifier: GPL-3.0-or-later
//! Saved measurements on a real-valued trace: statistics, edge timing, period,
//! duty cycle, overshoot, settling and slew rate, and the delay between two
//! traces. Each one works over the whole run or a window of it.

use serde::{Deserialize, Serialize};

use crate::measure::{EdgeKind, compute_stats, find_crossings};

/// Most crossings any one measurement looks at.
const MAX_EDGES: usize = 2_048;

/// What a saved measurement computes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeasureKind {
    Min,
    Max,
    PeakToPeak,
    Mean,
    Rms,
    RiseTime,
    FallTime,
    Period,
    Frequency,
    DutyCycle,
    Overshoot,
    SettlingTime,
    SlewRate,
    Delay,
}

impl MeasureKind {
    /// Every kind in menu order.
    #[must_use]
    pub const fn all() -> [Self; 14] {
        [
            Self::Min,
            Self::Max,
            Self::PeakToPeak,
            Self::Mean,
            Self::Rms,
            Self::RiseTime,
            Self::FallTime,
            Self::Period,
            Self::Frequency,
            Self::DutyCycle,
            Self::Overshoot,
            Self::SettlingTime,
            Self::SlewRate,
            Self::Delay,
        ]
    }

    /// Name shown in the measurement table.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Min => "Min",
            Self::Max => "Max",
            Self::PeakToPeak => "Peak to peak",
            Self::Mean => "Average",
            Self::Rms => "RMS",
            Self::RiseTime => "Rise time",
            Self::FallTime => "Fall time",
            Self::Period => "Period",
            Self::Frequency => "Frequency",
            Self::DutyCycle => "Duty cycle",
            Self::Overshoot => "Overshoot",
            Self::SettlingTime => "Settling time",
            Self::SlewRate => "Slew rate",
            Self::Delay => "Delay",
        }
    }

    /// Whether the result is in the trace's unit, the X unit, or something else.
    #[must_use]
    pub const fn unit(self) -> MeasureUnit {
        match self {
            Self::Min | Self::Max | Self::PeakToPeak | Self::Mean | Self::Rms => MeasureUnit::Trace,
            Self::RiseTime | Self::FallTime | Self::Period | Self::SettlingTime | Self::Delay => {
                MeasureUnit::X
            }
            Self::Frequency => MeasureUnit::InverseX,
            Self::DutyCycle | Self::Overshoot => MeasureUnit::Percent,
            Self::SlewRate => MeasureUnit::TracePerX,
        }
    }

    /// Whether this kind compares the trace with a second, reference trace.
    #[must_use]
    pub const fn needs_reference(self) -> bool {
        matches!(self, Self::Delay)
    }
}

/// The unit family of a measurement result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeasureUnit {
    Trace,
    X,
    InverseX,
    Percent,
    TracePerX,
}

/// Levels and limits a measurement uses. The defaults are the usual ones.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MeasureParams {
    /// Lower edge level as a percent of the swing (rise and fall time).
    pub low_pct: f64,
    /// Upper edge level as a percent of the swing.
    pub high_pct: f64,
    /// Settling band as a percent of the step size.
    pub band_pct: f64,
    /// A fixed crossing level for period, duty cycle and delay; the middle of
    /// the swing when unset.
    pub level: Option<f64>,
}

impl Default for MeasureParams {
    fn default() -> Self {
        Self {
            low_pct: 10.0,
            high_pct: 90.0,
            band_pct: 2.0,
            level: None,
        }
    }
}

/// The samples of `xs`/`ys` inside `window` (both when it is `None`).
#[must_use]
pub fn window_samples(xs: &[f64], ys: &[f64], window: Option<(f64, f64)>) -> (Vec<f64>, Vec<f64>) {
    let (lo, hi) = match window {
        Some((a, b)) if a.is_finite() && b.is_finite() => (a.min(b), a.max(b)),
        _ => (f64::NEG_INFINITY, f64::INFINITY),
    };
    xs.iter()
        .zip(ys)
        .filter(|&(&x, &y)| x.is_finite() && y.is_finite() && x >= lo && x <= hi)
        .map(|(&x, &y)| (x, y))
        .unzip()
}

fn swing(ys: &[f64]) -> Option<(f64, f64)> {
    let min = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let max = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    (min.is_finite() && max.is_finite() && max > min).then_some((min, max))
}

fn level_at(min: f64, max: f64, pct: f64) -> f64 {
    min + (max - min) * pct / 100.0
}

fn mid_level(ys: &[f64], params: &MeasureParams) -> Option<f64> {
    params
        .level
        .filter(|l| l.is_finite())
        .or_else(|| swing(ys).map(|(min, max)| level_at(min, max, 50.0)))
}

/// Time from the low to the high level on the first full edge in `edge`'s direction.
fn edge_time(xs: &[f64], ys: &[f64], params: &MeasureParams, rising: bool) -> Option<f64> {
    let (min, max) = swing(ys)?;
    let low = level_at(min, max, params.low_pct);
    let high = level_at(min, max, params.high_pct);
    let (start, end, dir) = if rising {
        (low, high, EdgeKind::Rising)
    } else {
        (high, low, EdgeKind::Falling)
    };
    let starts = find_crossings(xs, ys, start, dir, MAX_EDGES);
    let ends = find_crossings(xs, ys, end, dir, MAX_EDGES);
    starts.iter().find_map(|&t0| {
        ends.iter()
            .find(|&&t1| t1 >= t0)
            .map(|&t1| t1 - t0)
            .filter(|d| d.is_finite() && *d >= 0.0)
    })
}

/// Average spacing of rising crossings of the middle level.
fn period(xs: &[f64], ys: &[f64], params: &MeasureParams) -> Option<f64> {
    let level = mid_level(ys, params)?;
    let rises = find_crossings(xs, ys, level, EdgeKind::Rising, MAX_EDGES);
    let (first, last) = (rises.first()?, rises.last()?);
    let cycles = rises.len().checked_sub(1).filter(|&c| c > 0)?;
    Some((last - first) / cycles as f64).filter(|p| *p > 0.0)
}

/// Share of each full cycle spent above the middle level, averaged.
fn duty_cycle(xs: &[f64], ys: &[f64], params: &MeasureParams) -> Option<f64> {
    let level = mid_level(ys, params)?;
    let rises = find_crossings(xs, ys, level, EdgeKind::Rising, MAX_EDGES);
    let falls = find_crossings(xs, ys, level, EdgeKind::Falling, MAX_EDGES);
    let shares: Vec<f64> = rises
        .windows(2)
        .filter_map(|pair| {
            let (&r0, &r1) = (pair.first()?, pair.get(1)?);
            let f = falls.iter().copied().find(|&f| f > r0 && f < r1)?;
            Some((f - r0) / (r1 - r0))
        })
        .collect();
    (!shares.is_empty()).then(|| 100.0 * shares.iter().sum::<f64>() / shares.len() as f64)
}

/// Peak beyond the final value, as a percent of the step from the first value.
fn overshoot(ys: &[f64]) -> Option<f64> {
    let (&first, &last) = (ys.first()?, ys.last()?);
    let step = last - first;
    if step.abs() <= f64::EPSILON {
        return None;
    }
    let beyond = if step > 0.0 {
        ys.iter().copied().fold(f64::NEG_INFINITY, f64::max) - last
    } else {
        last - ys.iter().copied().fold(f64::INFINITY, f64::min)
    };
    Some(100.0 * beyond.max(0.0) / step.abs())
}

/// Time from the window's start until the trace stays within the band around
/// its final value.
fn settling_time(xs: &[f64], ys: &[f64], params: &MeasureParams) -> Option<f64> {
    let (&first, &last, &x0) = (ys.first()?, ys.last()?, xs.first()?);
    let band = (last - first).abs() * params.band_pct / 100.0;
    if band <= 0.0 {
        return None;
    }
    let outside = ys.iter().rposition(|y| (y - last).abs() > band);
    let settled_at = match outside {
        None => x0,
        Some(i) => *xs.get(i + 1)?,
    };
    Some(settled_at - x0)
}

/// Fastest change between two samples.
fn slew_rate(xs: &[f64], ys: &[f64]) -> Option<f64> {
    xs.windows(2)
        .zip(ys.windows(2))
        .filter_map(|(x, y)| {
            let dx = x.get(1)? - x.first()?;
            let dy = y.get(1)? - y.first()?;
            (dx > 0.0).then(|| (dy / dx).abs())
        })
        .filter(|s| s.is_finite())
        .reduce(f64::max)
}

/// Time from the reference trace's first crossing to the trace's first
/// crossing after it, each at its own middle level unless a level is set.
fn delay(
    xs: &[f64],
    ys: &[f64],
    ref_xs: &[f64],
    ref_ys: &[f64],
    params: &MeasureParams,
) -> Option<f64> {
    let ref_level = mid_level(ref_ys, params)?;
    let level = mid_level(ys, params)?;
    let t_ref = *find_crossings(ref_xs, ref_ys, ref_level, EdgeKind::Both, 1).first()?;
    find_crossings(xs, ys, level, EdgeKind::Both, MAX_EDGES)
        .into_iter()
        .find(|&t| t >= t_ref)
        .map(|t| t - t_ref)
}

/// Compute `kind` on a trace inside `window`. `reference` is the second trace
/// for [`MeasureKind::Delay`]. `None` when the trace does not have the feature
/// (no edge, no full cycle, a flat line).
#[must_use]
pub fn measure(
    kind: MeasureKind,
    (xs, ys): (&[f64], &[f64]),
    reference: Option<(&[f64], &[f64])>,
    window: Option<(f64, f64)>,
    params: &MeasureParams,
) -> Option<f64> {
    let (wx, wy) = window_samples(xs, ys, window);
    if wx.len() < 2 {
        return match kind {
            MeasureKind::Min | MeasureKind::Max | MeasureKind::Mean | MeasureKind::Rms => {
                wy.first().copied()
            }
            _ => None,
        };
    }
    let stats = || compute_stats(&wx, &wy, None);
    let value = match kind {
        MeasureKind::Min => stats().map(|s| s.min),
        MeasureKind::Max => stats().map(|s| s.max),
        MeasureKind::PeakToPeak => stats().map(|s| s.peak_to_peak),
        MeasureKind::Mean => stats().map(|s| s.mean),
        MeasureKind::Rms => stats().map(|s| s.rms),
        MeasureKind::RiseTime => edge_time(&wx, &wy, params, true),
        MeasureKind::FallTime => edge_time(&wx, &wy, params, false),
        MeasureKind::Period => period(&wx, &wy, params),
        MeasureKind::Frequency => period(&wx, &wy, params).map(|p| 1.0 / p),
        MeasureKind::DutyCycle => duty_cycle(&wx, &wy, params),
        MeasureKind::Overshoot => overshoot(&wy),
        MeasureKind::SettlingTime => settling_time(&wx, &wy, params),
        MeasureKind::SlewRate => slew_rate(&wx, &wy),
        MeasureKind::Delay => {
            let (rx, ry) = reference?;
            let (rwx, rwy) = window_samples(rx, ry, window);
            delay(&wx, &wy, &rwx, &rwy, params)
        }
    };
    value.filter(|v| v.is_finite())
}

/// The next point after `x` where the trace has a local peak (`peak`) or valley.
#[must_use]
pub fn next_extremum(xs: &[f64], ys: &[f64], x: f64, peak: bool) -> Option<f64> {
    let better = |a: f64, b: f64| if peak { a > b } else { a < b };
    let n = xs.len().min(ys.len());
    (1..n.saturating_sub(1)).find_map(|i| {
        let (&xi, &prev, &cur, &next) = (xs.get(i)?, ys.get(i - 1)?, ys.get(i)?, ys.get(i + 1)?);
        (xi > x && better(cur, prev) && !better(next, cur)).then_some(xi)
    })
}

/// The next crossing of `level` after `x` in the given direction.
#[must_use]
pub fn next_crossing(xs: &[f64], ys: &[f64], x: f64, level: f64, edge: EdgeKind) -> Option<f64> {
    find_crossings(xs, ys, level, edge, MAX_EDGES)
        .into_iter()
        .find(|&t| t > x)
}

/// The sample X nearest to `x`.
#[must_use]
pub fn nearest_sample(xs: &[f64], x: f64) -> Option<f64> {
    xs.iter()
        .copied()
        .filter(|v| v.is_finite())
        .min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs()))
}

/// The sample X `steps` samples away from the one nearest `x` (negative goes back).
#[must_use]
pub fn step_sample(xs: &[f64], x: f64, steps: isize) -> Option<f64> {
    let nearest = xs
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite())
        .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
        .map(|(i, _)| i)?;
    let target = nearest
        .checked_add_signed(steps)
        .unwrap_or(0)
        .min(xs.len().saturating_sub(1));
    xs.get(target).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 0 to 1 V pulse train: 1 µs period, 30 % high, 100 ns linear edges.
    fn pulse_train() -> (Vec<f64>, Vec<f64>) {
        let dt = 1e-9;
        let xs: Vec<f64> = (0..=3_000).map(|i| f64::from(i) * dt).collect();
        let ys = xs
            .iter()
            .map(|&t| {
                let p = (t % 1e-6) / 1e-9; // ns into the period
                match p {
                    p if p < 100.0 => p / 100.0,
                    p if p < 300.0 => 1.0,
                    p if p < 400.0 => 1.0 - (p - 300.0) / 100.0,
                    _ => 0.0,
                }
            })
            .collect();
        (xs, ys)
    }

    #[test]
    fn timing_measurements_match_a_known_pulse_train() {
        let (xs, ys) = pulse_train();
        let p = MeasureParams::default();
        let m = |kind| measure(kind, (&xs, &ys), None, None, &p);
        let close = |got: Option<f64>, want: f64, tol: f64| {
            got.is_some_and(|g| (g - want).abs() <= tol * want.abs())
        };
        assert!(
            close(m(MeasureKind::RiseTime), 80e-9, 0.02),
            "{:?}",
            m(MeasureKind::RiseTime)
        );
        assert!(close(m(MeasureKind::FallTime), 80e-9, 0.02));
        assert!(close(m(MeasureKind::Period), 1e-6, 0.001));
        assert!(close(m(MeasureKind::Frequency), 1e6, 0.001));
        // High from the 50 % point of the rise (50 ns) to that of the fall (350 ns).
        assert!(
            close(m(MeasureKind::DutyCycle), 30.0, 0.01),
            "{:?}",
            m(MeasureKind::DutyCycle)
        );
        assert!(close(m(MeasureKind::SlewRate), 1e7, 0.01));

        // The same trace shifted by 25 ns is 25 ns late.
        let shifted: Vec<f64> = xs.iter().map(|x| x + 25e-9).collect();
        let d = measure(
            MeasureKind::Delay,
            (&shifted, &ys),
            Some((&xs, &ys)),
            None,
            &p,
        );
        assert!(close(d, 25e-9, 0.02), "{d:?}");

        // A window with no full edge has no rise time.
        let flat = measure(
            MeasureKind::RiseTime,
            (&xs, &ys),
            None,
            Some((150e-9, 290e-9)),
            &p,
        );
        assert_eq!(flat, None);
    }
}
