// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `lunarwave::model::units`.

use lunarwave::model::units::*;

#[test]
fn formats_si_prefixes_cleanly() {
    assert_eq!(format_si(0.0, "V", 3), "0V");
    assert_eq!(format_si(1000.0, "Hz", 3), "1kHz");
    assert_eq!(format_si(1.5e-6, "s", 3), "1.5us");
    assert_eq!(format_si(250e-9, "s", 3), "250ns");
    assert_eq!(format_si(-3.3, "V", 3), "-3.3V");
    assert_eq!(format_si(1.5e9, "Hz", 3), "1.5GHz");
    assert_eq!(format_si(f64::NAN, "V", 3), "NaN");
    assert_eq!(format_si(f64::INFINITY, "V", 3), "Inf");
    assert_eq!(format_si(f64::NEG_INFINITY, "V", 3), "-Inf");
    assert_eq!(format_si(0.5, "dB", 3), "0.5dB");
    assert_eq!(format_si(-0.25, "deg", 3), "-0.25deg");
    assert_eq!(format_si(-20.0, "dB", 3), "-20dB");
    assert_eq!(format_si(12.5, "%", 3), "12.5%");
}

#[test]
fn linear_and_log10_ticks_stay_bounded_and_within_range() {
    let lin = compute_linear_ticks(0.0, 5.0, 6, "V");
    assert_eq!(lin.len(), 6);
    assert_eq!(lin[0].label, "0V");
    assert_eq!(lin[5].label, "5V");

    let lin_set = compute_linear_ticks_with_step(0.0, 2.0, 5, Some(1.0), "V");
    assert_eq!(lin_set.major.len(), 3);
    assert_eq!(lin_set.minor.len(), 8);

    // A narrow range far from zero: every tick has a label of its own.
    let narrow = compute_linear_ticks(1.797_81, 1.797_89, 6, "V");
    let labels: std::collections::BTreeSet<_> = narrow.iter().map(|t| &t.label).collect();
    assert!(narrow.len() > 3 && labels.len() == narrow.len());

    let log = compute_log10_ticks(1.0, 1e6, "Hz");
    assert_eq!(log.len(), 7);
    assert_eq!(log[0].label, "1Hz");
    assert_eq!(log[3].label, "1kHz");
    assert_eq!(log[6].label, "1MHz");

    let log_set = compute_log10_ticks_with_minor(10.0, 100.0, "Hz");
    assert!(log_set.major.iter().any(|t| (t.value - 20.0).abs() < 1e-6));
    assert!(log_set.major.iter().any(|t| (t.value - 50.0).abs() < 1e-6));
    assert!(log_set.minor.iter().any(|&v| (v - 30.0).abs() < 1e-6));
    assert!(log_set.minor.iter().any(|&v| (v - 70.0).abs() < 1e-6));
}

#[test]
fn a_value_is_read_with_the_figures_its_range_needs() {
    assert_eq!(figures_between(0.0, 1.8, 3), 3);
    assert_eq!(figures_between(1.8, 1.8, 3), 3);
    let figs = figures_between(1.79781, 1.79789, 3);
    assert_eq!(format_si(1.797_862, "V", figs), "1.797862V");
}
