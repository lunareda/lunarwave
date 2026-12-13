// SPDX-License-Identifier: GPL-3.0-or-later
//! Hostile-input-safe `ngspice` Binary and ASCII `.raw` parser.
//!
//! Supports concatenated multi-plot `.raw` files (e.g. `.ac` + `.op` + `.tran`),
//! real and complex vectors, `grid=3` logarithmic frequency hints, and strict
//! pre-allocation size caps.

use std::io::Cursor;

use ferrowave::WaveformDataset;

use crate::RawError;
use crate::stream::{RawLoadOptions, parse_raw_reader};

/// Maximum `.raw` byte buffer accepted by [`parse_raw_bytes`]: 512 MiB, and 64 MiB in a browser.
/// A phase-locked loop over a few microseconds already fills 80 MB.
pub const MAX_RAW_BYTES: usize = if cfg!(target_arch = "wasm32") {
    64
} else {
    512
} * 1024
    * 1024;

/// Parse an `ngspice` Binary or ASCII `.raw` byte buffer into a [`WaveformDataset`].
pub fn parse_raw_bytes(bytes: &[u8]) -> Result<WaveformDataset, RawError> {
    parse_raw_bytes_with_options(bytes, &RawLoadOptions::in_memory())
}

/// Parse an `ngspice` Binary or ASCII `.raw` byte buffer using explicit [`RawLoadOptions`].
pub fn parse_raw_bytes_with_options(
    bytes: &[u8],
    opts: &RawLoadOptions,
) -> Result<WaveformDataset, RawError> {
    if bytes.is_empty() {
        return Err(RawError::Parse("empty .raw buffer".to_owned()));
    }
    if (bytes.len() as u64) > opts.max_bytes {
        return Err(RawError::LimitExceeded(
            "the result file is too large: save fewer signals or simulate a shorter time",
        ));
    }
    parse_raw_reader(Cursor::new(bytes), opts)
}

#[cfg(test)]
mod tests {
    use ferrowave::{Complex64, ScaleMode};

    use super::*;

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
            "Title: * RC test\nDate: Wed Dec 2 2026\nCommand: ngspice-47\nPlotname: {plot_name}\nFlags: {flags}\nNo. Variables: {}\nNo. Points: {npts}      \nVariables:\n",
            vars.len()
        );
        for (idx, (name, ty, extra)) in vars.iter().enumerate() {
            if extra.is_empty() {
                hdr.push_str(&format!("\t{idx}\t{name}\t{ty}\n"));
            } else {
                hdr.push_str(&format!("\t{idx}\t{name}\t{ty}\t{extra}\n"));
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
    fn parses_multi_plot_binary_raw_including_ac_op_and_tran()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut raw = encode_binary_plot(
            "AC Analysis",
            "complex",
            &[
                ("frequency", "frequency", "grid=3"),
                ("v(out)", "voltage", ""),
            ],
            &[],
            &[
                vec![Complex64::new(100.0, 0.0), Complex64::new(0.99, -0.05)],
                vec![Complex64::new(1000.0, 0.0), Complex64::new(0.707, -0.707)],
            ],
        );
        raw.extend_from_slice(&encode_binary_plot(
            "Operating Point",
            "real",
            &[("v(in)", "voltage", ""), ("v(out)", "voltage", "")],
            &[vec![1.0, 1.0]],
            &[],
        ));
        raw.extend_from_slice(&encode_binary_plot(
            "Transient Analysis",
            "real",
            &[("time", "time", ""), ("v(out)", "voltage", "")],
            &[vec![0.0, 0.0], vec![1e-6, 0.632]],
            &[],
        ));

        let ds = parse_raw_bytes(&raw)?;
        assert_eq!(ds.plots.len(), 3);
        let ac = ds.plots.first().ok_or("missing ac plot")?;
        assert_eq!(ac.default_x_scale, ScaleMode::Log10);
        assert!(ac.signals.get(1).is_some_and(|s| s.data.is_complex()));

        let op = ds.plots.get(1).ok_or("missing op plot")?;
        assert_eq!(op.point_count(), 1);
        assert_eq!(
            op.signals.first().and_then(|s| s.data.real_at(0)),
            Some(1.0)
        );

        let tran = ds.plots.get(2).ok_or("missing tran plot")?;
        assert_eq!(tran.default_x_scale, ScaleMode::Linear);
        assert_eq!(tran.point_count(), 2);
        Ok(())
    }

    #[test]
    fn parses_ascii_complex_and_real_multiplot_with_crlf() -> Result<(), Box<dyn std::error::Error>>
    {
        let ascii = "\
Title: * RC test\r\n\
Plotname: AC Analysis\r\n\
Flags: complex\r\n\
No. Variables: 2\r\n\
No. Points: 2\r\n\
Variables:\r\n\
\t0\tfrequency\tfrequency\tgrid=3\r\n\
\t1\tv(out)\tvoltage\r\n\
Values:\r\n\
0\t1.0e+03,4.0e-314\r\n\
\t9.9e-01,-6.2e-03\r\n\
1\t1.0e+05,0.0e+00\r\n\
\t5.0e-01,-5.0e-01\r\n\
\r\n\
Title: * RC test\r\n\
Plotname: Transient Analysis\r\n\
Flags: real\r\n\
No. Variables: 2\r\n\
No. Points: 2\r\n\
Variables:\r\n\
\t0\ttime\ttime\r\n\
\t1\tv(out)\tvoltage\r\n\
Values:\r\n\
0\t0.0\r\n\
\t0.0\r\n\
1\t1e-6\r\n\
\t0.6321\r\n";

        let ds = parse_raw_bytes(ascii.as_bytes())?;
        assert_eq!(ds.plots.len(), 2);
        let ac = ds.plots.first().ok_or("missing ac")?;
        assert_eq!(ac.default_x_scale, ScaleMode::Log10);
        assert_eq!(
            ac.signal_by_name("out")
                .and_then(|(_, s)| s.data.complex_at(1)),
            Some(Complex64::new(0.5, -0.5))
        );
        let tran = ds.plots.get(1).ok_or("missing tran")?;
        assert_eq!(
            tran.signal_by_name("v(out)")
                .and_then(|(_, s)| s.data.real_at(1)),
            Some(0.6321)
        );
        Ok(())
    }

    #[test]
    fn rejects_hostile_truncated_and_overflow_raw_inputs() {
        assert!(parse_raw_bytes(b"").is_err());
        assert!(parse_raw_bytes(b"Title: x\nNo. Variables: 1\n").is_err());

        let huge_pts = b"Title: x\nPlotname: tran\nFlags: real\nNo. Variables: 2\nNo. Points: 999999999999999\nVariables:\n\t0\ttime\ttime\n\t1\tv(1)\tvoltage\nBinary:\n";
        assert!(matches!(
            parse_raw_bytes(huge_pts),
            Err(RawError::LimitExceeded(_))
        ));

        let truncated = encode_binary_plot(
            "Transient Analysis",
            "real",
            &[("time", "time", ""), ("v(1)", "voltage", "")],
            &[vec![0.0, 1.0]],
            &[],
        );
        let cut = truncated
            .get(..truncated.len().saturating_sub(4))
            .unwrap_or(&[]);
        assert!(matches!(parse_raw_bytes(cut), Err(RawError::Parse(_))));

        let nan_x = encode_binary_plot(
            "Transient Analysis",
            "real",
            &[("time", "time", ""), ("v(1)", "voltage", "")],
            &[vec![f64::NAN, 1.0]],
            &[],
        );
        assert!(matches!(
            parse_raw_bytes(&nan_x),
            Err(RawError::Waveform(_))
        ));
    }
}
