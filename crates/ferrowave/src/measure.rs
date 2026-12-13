// SPDX-License-Identifier: GPL-3.0-or-later
//! Engineering waveform measurements: trapezoidal stats, interpolation, crossings,
//! Bode analysis, and dual A/B cursor evaluation.

use serde::{Deserialize, Serialize};

use crate::model::Complex64;

/// Maximum number of threshold crossings returned by [`find_crossings`].
const MAX_CROSSINGS_CAP: usize = 4_096;

/// Edge direction filter for [`find_crossings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Rising,
    Falling,
    Both,
}

/// Summary scalar statistics for a real-valued waveform trace.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScalarStats {
    pub min: f64,
    pub max: f64,
    pub peak_to_peak: f64,
    pub mean: f64,
    pub rms: f64,
    pub first: f64,
    pub last: f64,
    pub sample_count: usize,
}

/// Compute scalar statistics (`min`, `max`, `peak_to_peak`, `mean`, `rms`) over `(xs, ys)`.
///
/// Uses trapezoidal integration over `xs` when `xs` spans a positive interval, which is
/// accurate for SPICE adaptive non-uniform timesteps. Falls back to arithmetic mean/RMS
/// when all samples share the same `x` or only one sample is present.
#[must_use]
pub fn compute_stats(xs: &[f64], ys: &[f64], window: Option<(f64, f64)>) -> Option<ScalarStats> {
    let n = xs.len().min(ys.len());
    if n == 0 {
        return None;
    }
    let win = window.and_then(|(a, b)| {
        if a.is_finite() && b.is_finite() {
            Some(if a <= b { (a, b) } else { (b, a) })
        } else {
            None
        }
    });

    let mut count = 0usize;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut first = 0.0;
    let mut last = 0.0;
    let mut sum_y = 0.0;
    let mut sum_y2 = 0.0;
    let mut area_y = 0.0;
    let mut area_y2 = 0.0;
    let mut x_span = 0.0;
    let mut prev: Option<(f64, f64)> = None;

    for idx in 0..n {
        let Some(&x) = xs.get(idx) else { break };
        let Some(&y) = ys.get(idx) else { break };
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        if let Some((lo, hi)) = win
            && (x < lo || x > hi)
        {
            continue;
        }

        if count == 0 {
            first = y;
        }
        last = y;
        if y < min {
            min = y;
        }
        if y > max {
            max = y;
        }
        sum_y += y;
        sum_y2 += y * y;
        count = count.saturating_add(1);

        if let Some((px, py)) = prev {
            let dx = x - px;
            if dx > 0.0 {
                area_y += 0.5 * (py + y) * dx;
                area_y2 += 0.5 * (py * py + y * y) * dx;
                x_span += dx;
            }
        }
        prev = Some((x, y));
    }

    if count == 0 {
        return None;
    }

    let (mean, rms) = if x_span > 0.0 {
        (area_y / x_span, (area_y2 / x_span).max(0.0).sqrt())
    } else {
        let c = count as f64;
        (sum_y / c, (sum_y2 / c).max(0.0).sqrt())
    };

    Some(ScalarStats {
        min,
        max,
        peak_to_peak: max - min,
        mean,
        rms,
        first,
        last,
        sample_count: count,
    })
}

/// Evaluate `ys` at `x` via binary search (`partition_point`) and linear interpolation.
///
/// Assumes `xs` is monotonically non-decreasing. Returns `None` if `x` is outside `[xs[0], xs[last]]`
/// or the surrounding samples are non-finite.
#[must_use]
pub fn value_at_x(xs: &[f64], ys: &[f64], x: f64) -> Option<f64> {
    let n = xs.len().min(ys.len());
    if n == 0 || !x.is_finite() {
        return None;
    }
    let xs = xs.get(..n)?;
    let ys = ys.get(..n)?;
    let x_first = *xs.first()?;
    let x_last = *xs.last()?;
    if !x_first.is_finite() || !x_last.is_finite() || x < x_first || x > x_last {
        return None;
    }
    if n == 1 {
        return ys.first().copied().filter(|v| v.is_finite());
    }

    let idx = xs.partition_point(|&xi| xi < x);
    if idx == 0 {
        return ys.first().copied().filter(|v| v.is_finite());
    }
    if idx >= n {
        return ys.get(n - 1).copied().filter(|v| v.is_finite());
    }

    let x1 = *xs.get(idx)?;
    let y1 = *ys.get(idx)?;
    if (x1 - x).abs() == 0.0 {
        return y1.is_finite().then_some(y1);
    }

    let x0 = *xs.get(idx - 1)?;
    let y0 = *ys.get(idx - 1)?;
    if !x0.is_finite() || !x1.is_finite() || !y0.is_finite() || !y1.is_finite() {
        return None;
    }
    let dx = x1 - x0;
    if dx.abs() <= f64::EPSILON {
        Some(y1)
    } else {
        let t = (x - x0) / dx;
        Some(y0 + (y1 - y0) * t)
    }
}

/// Find threshold crossings of `ys` across `threshold`, linearly interpolating each `x`.
#[must_use]
pub fn find_crossings(
    xs: &[f64],
    ys: &[f64],
    threshold: f64,
    edge: EdgeKind,
    max_results: usize,
) -> Vec<f64> {
    let n = xs.len().min(ys.len());
    let cap = max_results.min(MAX_CROSSINGS_CAP);
    if n < 2 || !threshold.is_finite() || cap == 0 {
        return Vec::new();
    }

    let mut crossings = Vec::new();
    for idx in 1..n {
        if crossings.len() >= cap {
            break;
        }
        let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) =
            (xs.get(idx - 1), xs.get(idx), ys.get(idx - 1), ys.get(idx))
        else {
            break;
        };
        if !x0.is_finite() || !x1.is_finite() || !y0.is_finite() || !y1.is_finite() {
            continue;
        }
        let d0 = y0 - threshold;
        let d1 = y1 - threshold;
        let rising = d0 < 0.0 && d1 >= 0.0;
        let falling = d0 > 0.0 && d1 <= 0.0;
        let matched = match edge {
            EdgeKind::Rising => rising,
            EdgeKind::Falling => falling,
            EdgeKind::Both => rising || falling,
        };
        if !matched {
            continue;
        }
        let dy = y1 - y0;
        if dy.abs() <= f64::EPSILON {
            crossings.push(x1);
        } else {
            let t = (threshold - y0) / dy;
            crossings.push(x0 + (x1 - x0) * t.clamp(0.0, 1.0));
        }
    }
    crossings
}

/// Key Bode transfer metrics extracted from a complex frequency response.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BodeSummary {
    pub passband_gain_db: f64,
    pub cutoff_3db_hz: Option<f64>,
    pub phase_at_cutoff_deg: Option<f64>,
    pub unity_gain_hz: Option<f64>,
    pub phase_margin_deg: Option<f64>,
}

/// Analyze a complex frequency response (`freqs` in Hz, `values` complex phasors).
///
/// Uses log-frequency interpolation between adjacent points for `-3 dB` cutoff and
/// `0 dB` unity-gain frequency extraction.
#[must_use]
pub fn analyze_bode(freqs: &[f64], values: &[Complex64]) -> Option<BodeSummary> {
    let n = freqs.len().min(values.len());
    if n == 0 {
        return None;
    }

    let mut points: Vec<(f64, f64, f64)> = Vec::with_capacity(n);
    for idx in 0..n {
        let (Some(&f), Some(&c)) = (freqs.get(idx), values.get(idx)) else {
            break;
        };
        if f.is_finite() && f > 0.0 && c.is_finite() {
            points.push((f, c.magnitude_db(), c.phase_deg()));
        }
    }
    let first = *points.first()?;
    let passband_gain_db = first.1;
    let target_3db = passband_gain_db - 3.0;

    let mut cutoff_3db_hz = None;
    let mut phase_at_cutoff_deg = None;
    let mut unity_gain_hz = None;
    let mut phase_margin_deg = None;

    for idx in 1..points.len() {
        let (Some(&(f0, g0, p0)), Some(&(f1, g1, p1))) = (points.get(idx - 1), points.get(idx))
        else {
            break;
        };
        if cutoff_3db_hz.is_none() && g0 >= target_3db && g1 <= target_3db && g0 > g1 {
            let (fx, px) = log_freq_interp(f0, g0, p0, f1, g1, p1, target_3db);
            cutoff_3db_hz = Some(fx);
            phase_at_cutoff_deg = Some(px);
        }
        if unity_gain_hz.is_none() && g0 >= 0.0 && g1 <= 0.0 && g0 > g1 {
            let (fx, px) = log_freq_interp(f0, g0, p0, f1, g1, p1, 0.0);
            unity_gain_hz = Some(fx);
            phase_margin_deg = Some(180.0 + px);
        }
        if cutoff_3db_hz.is_some() && unity_gain_hz.is_some() {
            break;
        }
    }

    Some(BodeSummary {
        passband_gain_db,
        cutoff_3db_hz,
        phase_at_cutoff_deg,
        unity_gain_hz,
        phase_margin_deg,
    })
}

fn log_freq_interp(
    f0: f64,
    g0: f64,
    p0: f64,
    f1: f64,
    g1: f64,
    p1: f64,
    target_gain: f64,
) -> (f64, f64) {
    let dg = g1 - g0;
    let t = if dg.abs() <= f64::EPSILON {
        0.5
    } else {
        ((target_gain - g0) / dg).clamp(0.0, 1.0)
    };
    let lf0 = f0.log10();
    let lf1 = f1.log10();
    let fx = 10_f64.powf(lf0 + (lf1 - lf0) * t);
    let px = p0 + (p1 - p0) * t;
    (fx, px)
}

/// Cursor evaluation for a single trace at `cursor_a` and `cursor_b`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceCursorDelta {
    pub name: String,
    pub unit: String,
    pub value_a: Option<f64>,
    pub value_b: Option<f64>,
    pub delta_y: Option<f64>,
    /// Delta Y over delta X.
    #[serde(default)]
    pub slope: Option<f64>,
}

/// Full dual-cursor readout across a set of traces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CursorReadout {
    pub cursor_a: f64,
    pub cursor_b: f64,
    pub delta_x: f64,
    pub inv_delta_x: Option<f64>,
    pub traces: Vec<TraceCursorDelta>,
}

fn build_cursor_readout(
    cursor_a: f64,
    cursor_b: f64,
    traces: Vec<TraceCursorDelta>,
) -> CursorReadout {
    let delta_x = cursor_b - cursor_a;
    let inv_delta_x = if delta_x.is_finite() && delta_x.abs() > 1e-18 {
        Some(1.0 / delta_x)
    } else {
        None
    };
    CursorReadout {
        cursor_a,
        cursor_b,
        delta_x,
        inv_delta_x,
        traces,
    }
}

fn eval_single_cursor_trace(
    name: &str,
    unit: &str,
    xs: &[f64],
    ys: &[f64],
    cursor_a: f64,
    cursor_b: f64,
) -> TraceCursorDelta {
    let value_a = value_at_x(xs, ys, cursor_a);
    let value_b = value_at_x(xs, ys, cursor_b);
    let delta_y = match (value_a, value_b) {
        (Some(a), Some(b)) => Some(b - a),
        _ => None,
    };
    let dx = cursor_b - cursor_a;
    let slope = delta_y
        .filter(|_| dx.is_finite() && dx.abs() > 1e-30)
        .map(|dy| dy / dx);
    TraceCursorDelta {
        name: name.to_owned(),
        unit: unit.to_owned(),
        value_a,
        value_b,
        delta_y,
        slope,
    }
}

/// Evaluate dual A/B cursors across `(name, unit, ys)` traces sharing axis `xs`.
#[must_use]
pub fn evaluate_cursors(
    xs: &[f64],
    traces: &[(&str, &str, &[f64])],
    cursor_a: f64,
    cursor_b: f64,
) -> CursorReadout {
    let out = traces
        .iter()
        .map(|&(name, unit, ys)| eval_single_cursor_trace(name, unit, xs, ys, cursor_a, cursor_b))
        .collect();
    build_cursor_readout(cursor_a, cursor_b, out)
}

/// Evaluate dual A/B cursors across `(name, unit, xs, ys)` traces where each overlaid
/// corner/plot supplies its own adaptive `xs` axis.
#[must_use]
pub fn evaluate_multi_plot_cursors(
    traces: &[(&str, &str, &[f64], &[f64])],
    cursor_a: f64,
    cursor_b: f64,
) -> CursorReadout {
    let out = traces
        .iter()
        .map(|&(name, unit, xs, ys)| {
            eval_single_cursor_trace(name, unit, xs, ys, cursor_a, cursor_b)
        })
        .collect();
    build_cursor_readout(cursor_a, cursor_b, out)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    #[test]
    fn trapezoidal_rms_matches_analytical_sine_on_non_uniform_grid() {
        // Non-uniform time grid over one full 1 kHz period (T = 1 ms), amplitude 2.0 V.
        let period = 1e-3;
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        let steps = 400;
        for i in 0..=steps {
            let u = (i as f64) / (steps as f64);
            // Warp grid quadratically to simulate adaptive SPICE timesteps.
            let t = period * (0.5 * u + 0.5 * u * u);
            xs.push(t);
            ys.push(2.0 * (2.0 * PI * 1000.0 * t).sin());
        }
        let stats = compute_stats(&xs, &ys, None);
        assert!(stats.is_some());
        if let Some(s) = stats {
            assert!((s.max - 2.0).abs() < 1e-3);
            assert!((s.min - (-2.0)).abs() < 1e-3);
            assert!(s.mean.abs() < 5e-3);
            // Analytical RMS of 2*sin(wt) over full period is 2 / sqrt(2) = sqrt(2).
            assert!((s.rms - std::f64::consts::SQRT_2).abs() < 5e-3);
        }
    }

    #[test]
    fn rc_step_response_interpolation_and_crossings() {
        // v(t) = 5 * (1 - exp(-t / tau)), tau = 1 ms.
        let tau = 1e-3;
        let xs: Vec<f64> = (0..=500).map(|i| (i as f64) * 1e-5).collect();
        let ys: Vec<f64> = xs.iter().map(|&t| 5.0 * (1.0 - (-t / tau).exp())).collect();

        // At t = tau, v = 5 * (1 - 1/e) ~= 3.1606028 V.
        let v_tau = value_at_x(&xs, &ys, tau);
        assert!(v_tau.is_some());
        if let Some(v) = v_tau {
            assert!((v - 5.0 * (1.0 - (-1.0_f64).exp())).abs() < 1e-4);
        }

        // 50% crossing occurs at t = tau * ln(2) ~= 0.69315 ms.
        let crossings = find_crossings(&xs, &ys, 2.5, EdgeKind::Rising, 10);
        assert_eq!(crossings.len(), 1);
        assert!((crossings[0] - tau * std::f64::consts::LN_2).abs() < 1e-6);
    }

    #[test]
    fn analyze_bode_extracts_rc_cutoff_and_phase() {
        // H(jw) = 1 / (1 + j * f / fc) with fc = 1 kHz.
        let fc = 1_000.0;
        let mut freqs = Vec::new();
        let mut vals = Vec::new();
        for i in 0..=200 {
            let exp = (i as f64) / 40.0; // 1 Hz to 100 kHz
            let f = 10_f64.powf(exp);
            let r = f / fc;
            let denom = 1.0 + r * r;
            freqs.push(f);
            vals.push(Complex64::new(1.0 / denom, -r / denom));
        }
        let bode = analyze_bode(&freqs, &vals);
        assert!(bode.is_some());
        if let Some(b) = bode {
            assert!(b.passband_gain_db.abs() < 1e-4);
            assert!(b.cutoff_3db_hz.is_some());
            if let Some(f3) = b.cutoff_3db_hz {
                assert!(((f3 - fc) / fc).abs() < 0.005, "got f3={f3}");
            }
            if let Some(ph) = b.phase_at_cutoff_deg {
                assert!((ph - (-45.0)).abs() < 0.25, "got phase={ph}");
            }
        }
    }

    #[test]
    fn evaluates_dual_cursors_and_inverse_delta_x() {
        let xs = [0.0, 1e-3, 2e-3, 3e-3];
        let ys = [0.0, 1.0, 2.0, 3.0];
        let readout = evaluate_cursors(&xs, &[("v(out)", "V", &ys)], 0.5e-3, 2.5e-3);
        assert!((readout.delta_x - 2e-3).abs() < 1e-12);
        assert_eq!(
            readout.inv_delta_x.map(|v| (v - 500.0).abs() < 1e-6),
            Some(true)
        );
        assert_eq!(readout.traces.len(), 1);
        assert_eq!(readout.traces[0].value_a, Some(0.5));
        assert_eq!(readout.traces[0].value_b, Some(2.5));
        assert_eq!(readout.traces[0].delta_y, Some(2.0));
    }
}
