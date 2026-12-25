// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal::analysis::timing`.

use ferrosignal::analysis::timing::*;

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
