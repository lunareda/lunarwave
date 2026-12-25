// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal::expr`.

use ferrosignal::expr::*;
use ferrosignal::model::{Complex64, ScaleMode, SignalData, SignalKind};
use ferrosignal::*;

fn sample_tran_plot() -> Plot {
    Plot {
        title: "Expr Test".to_owned(),
        plot_name: "Transient".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, vec![0.0, 1.0, 2.0, 3.0]),
            Signal::new_real("v(vin)", SignalKind::Voltage, vec![5.0, 5.0, 5.0, 5.0]),
            Signal::new_real("v(vout)", SignalKind::Voltage, vec![0.0, 1.0, 2.0, 3.0]),
            Signal::new_real("@r1[i]", SignalKind::Current, vec![0.5, 0.4, 0.3, 0.2]),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    }
}

#[test]
fn resolves_differential_power_si_literals_and_savecurrents() {
    let plot = sample_tran_plot();

    let diff = resolve_trace_signal(&plot, "v(vin) - v(vout)");
    assert!(diff.is_ok());
    if let Ok(diff) = diff {
        assert_eq!(diff.unit, "V");
        assert_eq!(diff.data, SignalData::Real(vec![5.0, 4.0, 3.0, 2.0]));

        let diff2 = resolve_trace_signal(&plot, "v(vin, vout)");
        assert!(diff2.is_ok());
        if let Ok(diff2) = diff2 {
            assert_eq!(diff2.data, diff.data);
        }
    }

    let pwr = resolve_trace_signal(&plot, "v(vout) * i(r1)");
    assert!(pwr.is_ok());
    if let Ok(pwr) = pwr {
        assert_eq!(pwr.unit, "W");
        assert!(matches!(pwr.data, SignalData::Real(_)));
        if let SignalData::Real(vs) = pwr.data {
            assert!((vs[1] - 0.4).abs() < 1e-12);
            assert!((vs[2] - 0.6).abs() < 1e-12);
        }
    }

    let scaled = resolve_trace_signal(&plot, "v(vout) + 500m * 2k * 1u");
    assert!(scaled.is_ok());
    if let Ok(Signal {
        data: SignalData::Real(vs),
        ..
    }) = scaled
    {
        assert!((vs[0] - 1e-3).abs() < 1e-12);
    }

    let deriv = resolve_trace_signal(&plot, "d(v(vout))");
    assert!(deriv.is_ok());
    if let Ok(deriv) = deriv {
        assert_eq!(deriv.data, SignalData::Real(vec![1.0, 1.0, 1.0, 1.0]));
    }

    let integ = resolve_trace_signal(&plot, "integ(v(vout))");
    assert!(integ.is_ok());
    if let Ok(integ) = integ {
        assert_eq!(integ.data, SignalData::Real(vec![0.0, 0.5, 2.0, 4.5]));
    }
}

#[test]
fn evaluates_complex_bode_functions_and_rejects_hostile_inputs() {
    let plot = Plot {
        title: "AC".to_owned(),
        plot_name: "AC".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Log10,
        signals: vec![
            Signal::new_complex(
                "frequency",
                SignalKind::Frequency,
                vec![Complex64::new(10.0, 0.0), Complex64::new(1000.0, 0.0)],
            ),
            Signal::new_complex(
                "v(vin)",
                SignalKind::Voltage,
                vec![Complex64::new(2.0, 0.0), Complex64::new(2.0, 0.0)],
            ),
            Signal::new_complex(
                "v(vout)",
                SignalKind::Voltage,
                vec![Complex64::new(2.0, 0.0), Complex64::new(0.0, -2.0)],
            ),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };

    let ratio = resolve_trace_signal(&plot, "db(v(vout) / v(vin))");
    assert!(ratio.is_ok());
    if let Ok(ratio) = ratio {
        assert_eq!(ratio.unit, "dB");
        if let SignalData::Real(vs) = ratio.data {
            assert!(vs[0].abs() < 1e-9);
            assert!(vs[1].abs() < 1e-9);
        }
    }

    let ph = resolve_trace_signal(&plot, "ph(v(vout) / v(vin))");
    assert!(ph.is_ok());
    if let Ok(ph) = ph {
        assert_eq!(ph.unit, "deg");
        if let SignalData::Real(vs) = ph.data {
            assert!((vs[1] + 90.0).abs() < 1e-9);
        }
    }

    let div0 = resolve_trace_signal(&plot, "v(vout) / 0");
    assert!(div0.is_ok());
    if let Ok(Signal {
        data: SignalData::Complex(cs),
        ..
    }) = div0
    {
        assert!(cs[0].re.is_nan());
    }

    let deep = format!("{}1{}", "(".repeat(40), ")".repeat(40));
    assert!(matches!(
        resolve_trace_signal(&plot, &deep),
        Err(WaveformError::InvalidExpression(_))
    ));
}

#[test]
fn resolves_ngspice_savecurrents_device_pin_aliases_and_ground_v0() {
    let plot = Plot {
        title: "SaveCurrents".to_owned(),
        plot_name: "Transient".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, vec![0.0, 1.0]),
            Signal::new_real("v(out)", SignalKind::Voltage, vec![2.5, 3.0]),
            Signal::new_real("i(@r1[i])", SignalKind::Current, vec![0.2, 0.3]),
            Signal::new_real("i(@d1[id])", SignalKind::Current, vec![0.01, 0.02]),
            Signal::new_real("i(@q1[ic])", SignalKind::Current, vec![0.05, 0.06]),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    };
    assert!(resolve_trace_signal(&plot, "i(r1)").is_ok());
    assert!(resolve_trace_signal(&plot, "i(d1)").is_ok());
    assert!(resolve_trace_signal(&plot, "i(q1:c)").is_ok());
    assert!(resolve_trace_signal(&plot, "v(out, 0)").is_ok());
    let p = resolve_trace_signal(&plot, "(v(out) - v(0)) * i(r1)");
    assert!(p.is_ok());
    if let Ok(sig) = p {
        assert_eq!(sig.unit, "W");
        assert!(matches!(sig.data, SignalData::Real(_)));
        if let SignalData::Real(vs) = sig.data {
            assert!((vs[0] - 0.5).abs() < 1e-12);
            assert!((vs[1] - 0.9).abs() < 1e-12);
        }
    }
}
