// SPDX-License-Identifier: GPL-3.0-or-later
//! Spectrum of a transient trace: resampling of the uneven timestep onto a
//! uniform grid, a window function, a radix-2 FFT, and the harmonic list with
//! total harmonic distortion.

use serde::{Deserialize, Serialize};

use crate::measure::value_at_x;
use crate::model::Complex64;

/// Fewest and most points the uniform grid uses.
const MIN_POINTS: usize = 64;
const MAX_POINTS: usize = 1 << 16;
/// Harmonics listed after the fundamental (2nd to 10th).
const HARMONICS: usize = 9;

/// The window applied before the FFT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpectrumWindow {
    Rectangular,
    #[default]
    Hann,
    BlackmanHarris,
}

impl SpectrumWindow {
    #[must_use]
    pub const fn all() -> [Self; 3] {
        [Self::Rectangular, Self::Hann, Self::BlackmanHarris]
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rectangular => "Rectangular",
            Self::Hann => "Hann",
            Self::BlackmanHarris => "Blackman-Harris",
        }
    }

    fn weight(self, i: usize, n: usize) -> f64 {
        let x = std::f64::consts::TAU * i as f64 / n as f64;
        match self {
            Self::Rectangular => 1.0,
            Self::Hann => 0.5 - 0.5 * x.cos(),
            Self::BlackmanHarris => {
                0.35875 - 0.48829 * x.cos() + 0.14128 * (2.0 * x).cos() - 0.01168 * (3.0 * x).cos()
            }
        }
    }

    /// Bins on each side of a peak that hold its leaked energy.
    const fn spread(self) -> usize {
        match self {
            Self::Rectangular => 1,
            Self::Hann => 2,
            Self::BlackmanHarris => 4,
        }
    }
}

/// One harmonic of the fundamental.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Harmonic {
    /// 1 for the fundamental, 2 for the second harmonic, ...
    pub order: usize,
    pub frequency: f64,
    /// Amplitude in the trace's unit.
    pub amplitude: f64,
    /// Level relative to the fundamental.
    pub dbc: f64,
}

/// A one-sided amplitude spectrum.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spectrum {
    pub frequencies: Vec<f64>,
    /// Amplitude of each bin in the trace's unit (a sine of amplitude A reads A).
    pub amplitudes: Vec<f64>,
    pub harmonics: Vec<Harmonic>,
    /// Total harmonic distortion in percent, from the 2nd to the 10th harmonic.
    pub thd_pct: Option<f64>,
    /// Points in the uniform grid.
    pub points: usize,
}

impl Spectrum {
    /// Amplitudes in dB relative to one unit.
    #[must_use]
    pub fn amplitudes_db(&self) -> Vec<f64> {
        self.amplitudes
            .iter()
            .map(|a| 20.0 * a.max(1e-30).log10())
            .collect()
    }
}

fn fft_in_place(data: &mut [Complex64]) {
    let n = data.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            data.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        let (ws, wc) = ang.sin_cos();
        for start in (0..n).step_by(len) {
            let (mut wr, mut wi) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (Some(&u), Some(&v)) = (data.get(start + k), data.get(start + k + len / 2))
                else {
                    return;
                };
                let t = Complex64::new(v.re * wr - v.im * wi, v.re * wi + v.im * wr);
                if let Some(a) = data.get_mut(start + k) {
                    *a = Complex64::new(u.re + t.re, u.im + t.im);
                }
                if let Some(b) = data.get_mut(start + k + len / 2) {
                    *b = Complex64::new(u.re - t.re, u.im - t.im);
                }
                (wr, wi) = (wr * wc - wi * ws, wr * ws + wi * wc);
            }
        }
        len <<= 1;
    }
}

/// Spectrum of `ys` over `xs` inside `window` (the whole trace when `None`).
/// `None` when fewer than two samples fall inside or the X range is empty.
#[must_use]
pub fn compute_spectrum(
    xs: &[f64],
    ys: &[f64],
    range: Option<(f64, f64)>,
    window: SpectrumWindow,
) -> Option<Spectrum> {
    let first = xs.iter().copied().find(|v| v.is_finite())?;
    let last = xs.iter().rev().copied().find(|v| v.is_finite())?;
    let (lo, hi) = match range {
        Some((a, b)) if a.is_finite() && b.is_finite() => (a.min(b).max(first), a.max(b).min(last)),
        _ => (first, last),
    };
    if hi <= lo {
        return None;
    }
    let inside = xs.iter().filter(|&&x| x >= lo && x <= hi).count();
    if inside < 2 {
        return None;
    }
    let n = inside.next_power_of_two().clamp(MIN_POINTS, MAX_POINTS);
    let dt = (hi - lo) / n as f64;
    let mut gain = 0.0;
    let mut power = 0.0;
    let mut data: Vec<Complex64> = (0..n)
        .map(|i| {
            let w = window.weight(i, n);
            gain += w;
            power += w * w;
            let y = value_at_x(xs, ys, lo + dt * i as f64).unwrap_or(0.0);
            Complex64::new(y * w, 0.0)
        })
        .collect();
    fft_in_place(&mut data);

    let half = n / 2;
    let fs = 1.0 / dt;
    let scale = if gain > 0.0 { 2.0 / gain } else { 0.0 };
    let frequencies: Vec<f64> = (0..=half).map(|k| k as f64 * fs / n as f64).collect();
    let amplitudes: Vec<f64> = data
        .iter()
        .take(half + 1)
        .enumerate()
        .map(|(k, c)| c.magnitude() * if k == 0 { scale / 2.0 } else { scale })
        .collect();
    // Equivalent noise bandwidth in bins: how much a line's energy spreads.
    let enbw = if gain > 0.0 {
        n as f64 * power / (gain * gain)
    } else {
        1.0
    };
    let (harmonics, thd_pct) = harmonics(&frequencies, &amplitudes, window.spread(), enbw);
    Some(Spectrum {
        frequencies,
        amplitudes,
        harmonics,
        thd_pct,
        points: n,
    })
}

/// Energy-summed amplitude of the peak near bin `k`.
fn peak_near(amplitudes: &[f64], k: usize, spread: usize, enbw: f64) -> Option<(usize, f64)> {
    let lo = k.saturating_sub(spread).max(1);
    let hi = (k + spread).min(amplitudes.len().saturating_sub(1));
    let (found, _) = (lo..=hi)
        .filter_map(|i| amplitudes.get(i).map(|&a| (i, a)))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    // A maximum on the edge of the window is the skirt of a neighbour, not a
    // line: the harmonic is absent, so read the level where it would be.
    let peak = if (found == lo || found == hi) && found != k {
        k
    } else {
        found
    };
    let a_lo = peak.saturating_sub(spread).max(1);
    let a_hi = (peak + spread).min(amplitudes.len().saturating_sub(1));
    let energy: f64 = (a_lo..=a_hi)
        .filter_map(|i| amplitudes.get(i))
        .map(|a| a * a)
        .sum();
    Some((peak, (energy / enbw.max(1.0)).sqrt()))
}

fn harmonics(
    frequencies: &[f64],
    amplitudes: &[f64],
    spread: usize,
    enbw: f64,
) -> (Vec<Harmonic>, Option<f64>) {
    let Some((fund_bin, _)) = amplitudes
        .iter()
        .enumerate()
        .skip(1)
        .max_by(|a, b| a.1.total_cmp(b.1))
    else {
        return (Vec::new(), None);
    };
    let Some((_, fund)) = peak_near(amplitudes, fund_bin, spread, enbw) else {
        return (Vec::new(), None);
    };
    if fund <= 0.0 {
        return (Vec::new(), None);
    }
    // On a short record the harmonics sit only a few bins apart; a window that
    // reached the next one would read its skirt as this line.
    let near = spread.min(fund_bin.saturating_sub(1) / 2).max(1);
    let mut list = Vec::new();
    let mut sum_sq = 0.0;
    for order in 1..=HARMONICS + 1 {
        let k = fund_bin * order;
        let spread = if order == 1 { spread } else { near };
        if k + spread >= amplitudes.len() {
            break;
        }
        let Some((bin, amp)) = peak_near(amplitudes, k, spread, enbw) else {
            break;
        };
        if order > 1 {
            sum_sq += amp * amp;
        }
        list.push(Harmonic {
            order,
            frequency: frequencies.get(bin).copied().unwrap_or_default(),
            amplitude: amp,
            dbc: 20.0 * (amp.max(1e-30) / fund).log10(),
        });
    }
    let thd = (list.len() > 1).then(|| 100.0 * sum_sq.sqrt() / fund);
    (list, thd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pure_tone_has_one_line_and_a_known_distortion_reads_back() {
        // 10 periods of a 1 kHz, 2 V sine on an uneven timestep.
        let xs: Vec<f64> = (0..4_000)
            .map(|i| {
                let t = f64::from(i) / 4_000.0 * 10e-3;
                t + if i % 2 == 0 { 0.0 } else { 0.3e-6 }
            })
            .collect();
        let tone = |t: f64| 2.0 * (std::f64::consts::TAU * 1e3 * t).sin();
        let ys: Vec<f64> = xs.iter().map(|&t| tone(t)).collect();
        let s = compute_spectrum(&xs, &ys, None, SpectrumWindow::Hann);
        let s = s.as_ref();
        let fund = s.and_then(|s| s.harmonics.first());
        assert!(
            fund.is_some_and(|h| (h.frequency - 1e3).abs() < 120.0),
            "{fund:?}"
        );
        assert!(
            fund.is_some_and(|h| (h.amplitude - 2.0).abs() < 0.1),
            "{fund:?}"
        );
        assert!(s.and_then(|s| s.thd_pct).is_some_and(|t| t < 0.5));

        // Add a 10 % third harmonic: THD reads about 10 %.
        let ys3: Vec<f64> = xs
            .iter()
            .map(|&t| tone(t) + 0.2 * (std::f64::consts::TAU * 3e3 * t).sin())
            .collect();
        let thd = compute_spectrum(&xs, &ys3, None, SpectrumWindow::Hann).and_then(|s| s.thd_pct);
        assert!(thd.is_some_and(|t| (t - 10.0).abs() < 1.0), "{thd:?}");

        // A square wave has no even harmonics: H2 is still listed at 2 kHz,
        // well below the fundamental, not at a stray bin beside it.
        let square: Vec<f64> = xs.iter().map(|&t| tone(t).signum()).collect();
        let s = compute_spectrum(&xs, &square, None, SpectrumWindow::Hann);
        let h2 = s.as_ref().and_then(|s| s.harmonics.get(1));
        assert!(
            h2.is_some_and(|h| (h.frequency - 2e3).abs() < 120.0 && h.dbc < -30.0),
            "{h2:?}"
        );

        // The same for a 0 to 1 V pulse train of only four periods, where the
        // lines are four bins apart.
        let short_xs: Vec<f64> = (0..2_078).map(|i| f64::from(i) / 2_077.0 * 40e-6).collect();
        let short: Vec<f64> = short_xs
            .iter()
            .map(|&t| if t % 10e-6 < 5e-6 { 1.0 } else { 0.0 })
            .collect();
        let s = compute_spectrum(&short_xs, &short, None, SpectrumWindow::Hann);
        let h2 = s.as_ref().and_then(|s| s.harmonics.get(1));
        assert!(
            h2.is_some_and(|h| (h.frequency - 200e3).abs() < 1e3 && h.dbc < -30.0),
            "{h2:?}"
        );
    }
}
