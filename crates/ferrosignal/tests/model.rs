// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal::model`.

use ferrosignal::model::*;
use ferrosignal::*;

#[test]
fn complex_magnitude_db_floors_zero_safely_and_computes_quadrants() {
    let zero = Complex64::new(0.0, 0.0);
    assert!((zero.magnitude_db() - (-200.0)).abs() < 1e-12);
    assert!((zero.phase_deg() - 0.0).abs() < 1e-12);

    let unity = Complex64::new(1.0, 0.0);
    assert!(unity.magnitude_db().abs() < 1e-12);

    let half_power = Complex64::new(0.5, -0.5);
    // |0.5 - 0.5j| = 1/sqrt(2) => -3.0103 dB, phase = -45 deg
    assert!((half_power.magnitude_db() - (-3.0102999566)).abs() < 1e-6);
    assert!((half_power.phase_deg() - (-45.0)).abs() < 1e-9);
}

#[test]
fn signal_kind_parses_spice_types_and_maps_default_units() {
    assert_eq!(SignalKind::from_spice_type("Time"), SignalKind::Time);
    assert_eq!(SignalKind::Time.default_unit(), "s");
    assert_eq!(
        SignalKind::from_spice_type("frequency"),
        SignalKind::Frequency
    );
    assert_eq!(SignalKind::Frequency.default_unit(), "Hz");
    assert_eq!(SignalKind::from_spice_type("voltage"), SignalKind::Voltage);
    assert_eq!(SignalKind::Voltage.default_unit(), "V");
    assert_eq!(SignalKind::from_spice_type("current"), SignalKind::Current);
    assert_eq!(SignalKind::Current.default_unit(), "A");
}

#[test]
fn plot_validation_catches_length_mismatch_and_non_finite_axis() {
    let bad_len = Plot {
        title: "Test".to_owned(),
        plot_name: "Transient Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, vec![0.0, 1e-3]),
            Signal::new_real("v(out)", SignalKind::Voltage, vec![1.0]),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    assert!(matches!(
        bad_len.validate(),
        Err(WaveformError::InconsistentLength { .. })
    ));

    let bad_axis = Plot {
        title: "Test".to_owned(),
        plot_name: "Transient Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, vec![0.0, f64::NAN]),
            Signal::new_real("v(out)", SignalKind::Voltage, vec![0.0, 1.0]),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    assert_eq!(bad_axis.validate(), Err(WaveformError::NonFiniteAxis));
}

#[test]
fn signal_lookup_handles_case_and_v_net_wrapper() {
    let plot = Plot {
        title: "RC".to_owned(),
        plot_name: "AC Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Log10,
        signals: vec![
            Signal::new_complex(
                "frequency",
                SignalKind::Frequency,
                vec![Complex64::new(100.0, 0.0)],
            ),
            Signal::new_complex(
                "V(vout)",
                SignalKind::Voltage,
                vec![Complex64::new(0.9, -0.1)],
            ),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    assert!(plot.validate().is_ok());
    assert_eq!(plot.x_values(), Some(vec![100.0]));
    assert_eq!(plot.signal_by_name("V(vout)").map(|(i, _)| i), Some(1));
    assert_eq!(plot.signal_by_name("v(VOUT)").map(|(i, _)| i), Some(1));
    assert_eq!(plot.signal_by_name("vout").map(|(i, _)| i), Some(1));
}
