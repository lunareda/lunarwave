// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal::analysis::measure`.

use std::f64::consts::PI;

use ferrosignal::analysis::measure::*;
use ferrosignal::*;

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
