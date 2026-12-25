// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal::analysis::spectrum`.

use ferrosignal::analysis::spectrum::*;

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
