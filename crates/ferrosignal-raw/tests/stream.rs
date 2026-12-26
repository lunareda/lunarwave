// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal_raw::stream`.

use std::io::Cursor;

use ferrosignal::{Complex64, ScaleMode};
use ferrosignal_raw::stream::*;
use ferrosignal_raw::*;
use std::fmt::Write as _;

fn encode_binary_plot(
    plot_name: &str,
    flags: &str,
    vars: &[(&str, &str, &str)],
    points_real: &[Vec<f64>],
    points_cplx: &[Vec<Complex64>],
) -> Vec<u8> {
    let npts = if points_cplx.is_empty() {
        points_real.len()
    } else {
        points_cplx.len()
    };
    let mut hdr = format!(
        "Title: * Stream Test\nDate: Mon Jan 01 00:00:00 2026\nPlotname: {plot_name}\nFlags: {flags}\nNo. Variables: {}\nNo. Points: {npts}\nVariables:\n",
        vars.len()
    );
    for (idx, (name, ty, extra)) in vars.iter().enumerate() {
        if extra.is_empty() {
            let _ = writeln!(hdr, "\t{idx}\t{name}\t{ty}");
        } else {
            let _ = writeln!(hdr, "\t{idx}\t{name}\t{ty}\t{extra}");
        }
    }
    hdr.push_str("Binary:\n");
    let mut out = hdr.into_bytes();
    if points_cplx.is_empty() {
        for pt in points_real {
            for &v in pt {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    } else {
        for pt in points_cplx {
            for &c in pt {
                out.extend_from_slice(&c.re.to_le_bytes());
                out.extend_from_slice(&c.im.to_le_bytes());
            }
        }
    }
    out
}

#[test]
fn streams_binary_and_ascii_multi_plot_with_corner_tags() -> Result<(), Box<dyn std::error::Error>>
{
    let mut bin_raw = encode_binary_plot(
        "Operating Point",
        "real",
        &[("v(in)", "voltage", ""), ("i(v1)", "current", "")],
        &[vec![3.3, -1.2e-3]],
        &[],
    );
    bin_raw.extend_from_slice(&encode_binary_plot(
        "AC Analysis",
        "complex",
        &[
            ("frequency", "frequency", "grid=3"),
            ("v(out)", "voltage", ""),
        ],
        &[],
        &[
            vec![Complex64::new(100.0, 0.0), Complex64::new(1.0, -0.01)],
            vec![Complex64::new(10_000.0, 0.0), Complex64::new(0.5, -0.5)],
        ],
    ));

    let opts = RawLoadOptions {
        corner_label: Some("tt".to_owned()),
        ..RawLoadOptions::in_memory()
    };
    let bin_ds = parse_raw_reader(Cursor::new(&bin_raw), &opts)?;
    assert_eq!(bin_ds.plots.len(), 2);
    assert_eq!(bin_ds.plots[0].corner.as_deref(), Some("tt"));
    assert_eq!(bin_ds.plots[0].plot_name, "Operating Point [tt]");
    assert!(!bin_ds.plots[0].downsampled);
    assert_eq!(bin_ds.plots[0].source_points, Some(1));
    assert_eq!(bin_ds.plots[1].default_x_scale, ScaleMode::Log10);
    assert_eq!(bin_ds.plots[1].corner.as_deref(), Some("tt"));

    let ascii_raw = "\
Title: * Multi ASCII
Plotname: Transient Analysis
Flags: real
No. Variables: 2
No. Points: 3
Variables:
\t0\ttime\ttime
\t1\tv(out)\tvoltage
Values:
0\t0.0
\t0.0
1\t1.0e-3
\t1.65
2\t2.0e-3
\t3.3

Title: * Multi ASCII
Plotname: AC Analysis
Flags: complex
No. Variables: 2
No. Points: 2
Variables:
\t0\tfrequency\tfrequency\tgrid=3
\t1\tv(out)\tvoltage
Values:
0\t1.0e2,0.0
\t1.0,0.0
1\t1.0e4,0.0
\t0.5,-0.5
";
    let ascii_ds = parse_raw_reader(Cursor::new(ascii_raw.as_bytes()), &opts)?;
    assert_eq!(ascii_ds.plots.len(), 2);
    assert_eq!(ascii_ds.plots[0].point_count(), 3);
    assert_eq!(ascii_ds.plots[0].corner.as_deref(), Some("tt"));
    assert_eq!(
        ascii_ds.plots[1]
            .signal_by_name("v(out)")
            .and_then(|(_, s)| s.data.complex_at(1)),
        Some(Complex64::new(0.5, -0.5))
    );
    Ok(())
}

#[test]
fn online_minmax_decimation_preserves_spikes_and_monotonic_equal_lengths()
-> Result<(), Box<dyn std::error::Error>> {
    let total_pts = 2_000usize;
    let mut rows = Vec::with_capacity(total_pts);
    for i in 0..total_pts {
        let t = (i as f64) * 1e-6;
        let pulse = if i == 777 {
            9.5
        } else if i == 1_333 {
            -4.2
        } else {
            0.25 * ((i as f64) * 0.01).sin()
        };
        let ramp = (i as f64) / (total_pts as f64);
        rows.push(vec![t, pulse, ramp]);
    }
    let bin_raw = encode_binary_plot(
        "Transient Analysis",
        "real",
        &[
            ("time", "time", ""),
            ("v(pulse)", "voltage", ""),
            ("v(ramp)", "voltage", ""),
        ],
        &rows,
        &[],
    );

    let opts = RawLoadOptions {
        max_points_per_signal: Some(128),
        signal_filter: None,
        corner_label: Some("ff".to_owned()),
        max_bytes: MAX_STREAM_RAW_BYTES,
    };
    let ds = parse_raw_reader(Cursor::new(&bin_raw), &opts)?;
    assert_eq!(ds.plots.len(), 1);
    let plot = ds.plots.first().ok_or("missing plot")?;
    assert!(plot.downsampled);
    assert_eq!(plot.source_points, Some(total_pts));
    assert!(plot.point_count() <= 128);
    assert!(plot.point_count() >= 64);

    let xs = plot.x_values().ok_or("missing x")?;
    let (_, pulse_sig) = plot.signal_by_name("v(pulse)").ok_or("missing pulse")?;
    let (_, ramp_sig) = plot.signal_by_name("v(ramp)").ok_or("missing ramp")?;
    let ferrosignal::SignalData::Real(pulse_ys) = &pulse_sig.data else {
        return Err("expected real pulse signal".into());
    };
    let ferrosignal::SignalData::Real(ramp_ys) = &ramp_sig.data else {
        return Err("expected real ramp signal".into());
    };
    assert_eq!(xs.len(), pulse_ys.len());
    assert_eq!(xs.len(), ramp_ys.len());
    assert!(xs.windows(2).all(|w| w[0] <= w[1]));

    let max_v = pulse_ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let min_v = pulse_ys.iter().copied().fold(f64::INFINITY, f64::min);
    assert!((max_v - 9.5).abs() < 1e-12, "lost positive spike: {max_v}");
    assert!(
        (min_v - (-4.2)).abs() < 1e-12,
        "lost negative spike: {min_v}"
    );

    // ASCII decimation also preserves narrow spikes and monotonic X.
    let ascii_pts = 400usize;
    let mut ascii = format!(
        "Title: * ASCII Spike\nPlotname: Transient Analysis\nFlags: real\nNo. Variables: 2\nNo. Points: {ascii_pts}\nVariables:\n\t0\ttime\ttime\n\t1\tv(out)\tvoltage\nValues:\n"
    );
    for i in 0..ascii_pts {
        let t = (i as f64) * 1e-6;
        let y = if i == 199 { 7.75 } else { 0.0 };
        let _ = writeln!(ascii, "{i}\t{t:.6e}\n\t{y:.6e}");
    }
    let ascii_opts = RawLoadOptions {
        max_points_per_signal: Some(40),
        ..RawLoadOptions::streaming_default()
    };
    let ascii_ds = parse_raw_reader(Cursor::new(ascii.as_bytes()), &ascii_opts)?;
    let ap = &ascii_ds.plots[0];
    assert!(ap.downsampled);
    assert_eq!(ap.source_points, Some(ascii_pts));
    assert!(ap.point_count() <= 40);
    let axs = ap.x_values().ok_or("missing ascii x")?;
    assert!(axs.windows(2).all(|w| w[0] <= w[1]));
    let (_, out_sig) = ap.signal_by_name("v(out)").ok_or("missing v(out)")?;
    let ferrosignal::SignalData::Real(ays) = &out_sig.data else {
        return Err("expected real ascii signal".into());
    };
    assert_eq!(axs.len(), ays.len());
    let amax = ays.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!((amax - 7.75).abs() < 1e-9, "lost ascii spike: {amax}");
    Ok(())
}

#[test]
fn signal_filter_keeps_x_col_zero_and_selected_signals_only()
-> Result<(), Box<dyn std::error::Error>> {
    let bin_raw = encode_binary_plot(
        "Transient Analysis",
        "real",
        &[
            ("time", "time", ""),
            ("v(in)", "voltage", ""),
            ("v(out)", "voltage", ""),
            ("i(r1)", "current", ""),
        ],
        &[vec![0.0, 1.0, 0.1, 1e-3], vec![1e-3, 1.0, 0.9, 1e-4]],
        &[],
    );

    let opts = RawLoadOptions {
        signal_filter: Some(vec!["out".to_owned(), "i(r1)".to_owned()]),
        ..RawLoadOptions::in_memory()
    };
    let ds = parse_raw_reader(Cursor::new(&bin_raw), &opts)?;
    let plot = &ds.plots[0];
    let names: Vec<&str> = plot.signals.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["time", "v(out)", "i(r1)"]);
    assert_eq!(plot.x_index, 0);
    Ok(())
}

#[test]
fn inspect_raw_reader_reads_headers_without_materializing_samples_and_enforces_caps()
-> Result<(), Box<dyn std::error::Error>> {
    let mut raw = encode_binary_plot(
        "Transient Analysis",
        "real",
        &[("time", "time", ""), ("v(out)", "voltage", "")],
        &[vec![0.0, 0.0], vec![1e-3, 2.5]],
        &[],
    );
    raw.extend_from_slice(
        b"\nTitle: * Second\nPlotname: Operating Point\nFlags: real\nNo. Variables: 2\nNo. Points: 1\nVariables:\n\t0\tv(a)\tvoltage\n\t1\tv(b)\tvoltage\nValues:\n0\t1.2\n\t2.4\n",
    );

    let summaries = inspect_raw_reader(Cursor::new(&raw), MAX_STREAM_RAW_BYTES)?;
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].plot_name, "Transient Analysis");
    assert_eq!(summaries[0].nvars, 2);
    assert_eq!(summaries[0].npts, 2);
    assert!(!summaries[0].is_complex);
    assert_eq!(summaries[0].variables, vec!["time", "v(out)"]);
    assert_eq!(summaries[1].plot_name, "Operating Point");
    assert_eq!(summaries[1].variables, vec!["v(a)", "v(b)"]);

    // Byte cap exceeded -> LimitExceeded
    let byte_cap_err = parse_raw_reader(
        Cursor::new(&raw),
        &RawLoadOptions {
            max_bytes: 32,
            ..RawLoadOptions::streaming_default()
        },
    );
    assert!(matches!(byte_cap_err, Err(RawError::LimitExceeded(_))));

    // Exceeding MAX_STREAM_SOURCE_POINTS -> LimitExceeded
    let huge_stream_hdr = format!(
        "Title: x\nPlotname: tran\nFlags: real\nNo. Variables: 2\nNo. Points: {}\nVariables:\n\t0\ttime\ttime\n\t1\tv(1)\tvoltage\nBinary:\n",
        MAX_STREAM_SOURCE_POINTS + 1
    );
    let pts_cap_err = parse_raw_reader(
        Cursor::new(huge_stream_hdr.as_bytes()),
        &RawLoadOptions::streaming_default(),
    );
    assert!(matches!(pts_cap_err, Err(RawError::LimitExceeded(_))));

    // A header that claims the most points and holds none is an error, not memory set aside.
    let claims = format!(
        "Title: x\nPlotname: tran\nFlags: real\nNo. Variables: 2\nNo. Points: {MAX_STREAM_SOURCE_POINTS}\nVariables:\n\t0\ttime\ttime\n\t1\tv(1)\tvoltage\nBinary:\n"
    );
    let whole = RawLoadOptions {
        max_points_per_signal: None,
        ..RawLoadOptions::streaming_default()
    };
    for opts in [whole, RawLoadOptions::streaming_default()] {
        assert!(parse_raw_reader(Cursor::new(claims.as_bytes()), &opts).is_err());
    }

    // Zero variables -> RawParse
    let zero_vars = b"Title: x\nPlotname: tran\nFlags: real\nNo. Variables: 0\nNo. Points: 1\nVariables:\nBinary:\n";
    let zero_err = parse_raw_reader(
        Cursor::new(&zero_vars[..]),
        &RawLoadOptions::streaming_default(),
    );
    assert!(matches!(zero_err, Err(RawError::Parse(_))));
    Ok(())
}
