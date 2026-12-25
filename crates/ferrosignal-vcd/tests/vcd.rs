// SPDX-License-Identifier: GPL-3.0-or-later
//! The VCD reader on a real file from an open-source simulator (`fixtures/digital`), and on
//! cut-off and oversized files.

use ferrosignal::model::dump::MAX_DUMP_WIDTH;
use ferrosignal::{DigitalLevel, Plot, Radix, format_word};
use ferrosignal_vcd::{VcdError, looks_like_vcd, parse_vcd_bytes};

const COUNTER_VCD: &[u8] = include_bytes!("../../../fixtures/digital/counter.vcd");

fn counter() -> Result<Plot, Box<dyn std::error::Error>> {
    let dataset = parse_vcd_bytes(COUNTER_VCD)?;
    dataset
        .plots
        .into_iter()
        .next()
        .ok_or_else(|| "no plot".into())
}

/// The value of `trace` at `ns` nanoseconds, in binary.
fn value_at(plot: &Plot, trace: &str, ns: f64) -> String {
    plot.digital_trace(trace)
        .and_then(|t| t.value_at(ns * 1e-9))
        .map(|w| format_word(w, Radix::Binary))
        .unwrap_or_default()
}

#[test]
fn reads_scopes_buses_aliases_and_reals() -> Result<(), Box<dyn std::error::Error>> {
    let plot = counter()?;
    assert!(looks_like_vcd(COUNTER_VCD));
    let scopes: Vec<&str> = plot.digital.iter().map(|g| g.scope.as_str()).collect();
    assert_eq!(scopes, ["tb", "tb.dut"]);
    // The run ends at 162 ns.
    let xs = plot.x_values().unwrap_or_default();
    assert!((xs.last().copied().unwrap_or(0.0) - 162e-9).abs() < 1e-15);

    // A 4-bit bus: unknown before the first clock edge, counting after reset is released.
    let count = plot.digital_trace("tb.count").ok_or("no tb.count")?;
    assert_eq!(count.width, 4);
    assert_eq!(value_at(&plot, "tb.count", 1.0), "XXXX");
    assert_eq!(value_at(&plot, "tb.count", 6.0), "0000");
    assert_eq!(value_at(&plot, "tb.count", 26.0), "0010");
    // The bus is undriven (z) until its output enable goes high at 32 ns.
    assert_eq!(
        plot.digital_trace("tb.bus")
            .and_then(|t| t.value_at(20e-9))
            .map(|w| w.bits.clone()),
        Some(vec![DigitalLevel::HighZ; 8])
    );
    assert_eq!(value_at(&plot, "tb.bus", 33.0), "00100010");

    // The counter's clock is the testbench clock under a second name.
    let outer = plot.digital_trace("tb.clk").map(|t| &t.changes);
    assert!(outer.is_some_and(|c| c.len() > 20));
    assert_eq!(outer, plot.digital_trace("tb.dut.clk").map(|t| &t.changes));

    // The real ramp is an analogue signal held between its changes.
    let (_, ramp) = plot.signal_by_name("tb.ramp").ok_or("no tb.ramp")?;
    let at_20ns = xs
        .iter()
        .position(|&x| (x - 20e-9).abs() < 1e-15)
        .ok_or("no 20 ns")?;
    assert_eq!(ramp.data.real_at(at_20ns), Some(0.5));
    Ok(())
}

#[test]
fn cut_off_files_give_errors() {
    // Every cut and every flipped byte gives a dataset or an error, never a crash.
    for len in 0..COUNTER_VCD.len() {
        let _ = parse_vcd_bytes(COUNTER_VCD.get(..len).unwrap_or_default());
        let mut bad = COUNTER_VCD.to_vec();
        if let Some(b) = bad.get_mut(len) {
            *b ^= 0x5A;
        }
        let _ = parse_vcd_bytes(&bad);
    }
    let end_of_header = COUNTER_VCD
        .windows(15)
        .position(|w| w == b"$enddefinitions")
        .unwrap_or(0);
    let in_header = COUNTER_VCD.get(..end_of_header).unwrap_or_default();
    assert!(matches!(
        parse_vcd_bytes(in_header),
        Err(VcdError::Parse { .. })
    ));
    let mut in_value = COUNTER_VCD.to_vec();
    in_value.extend_from_slice(b"\n#200\nb1010");
    assert!(matches!(
        parse_vcd_bytes(&in_value),
        Err(VcdError::Parse { .. })
    ));
    // Cut between two changes, a file still being written reads up to its last change.
    let between = COUNTER_VCD.len() / 2;
    let cut = COUNTER_VCD
        .get(..between)
        .and_then(|b| b.iter().rposition(|&c| c == b'\n'))
        .and_then(|n| COUNTER_VCD.get(..n))
        .unwrap_or_default();
    assert!(parse_vcd_bytes(cut).is_ok());
}

#[test]
fn files_past_the_limits_give_errors() {
    let wide = format!(
        "$timescale 1ns $end\n$var wire {} ! big $end\n$enddefinitions $end\n#0\nb0 !\n",
        MAX_DUMP_WIDTH + 1
    );
    assert!(matches!(
        parse_vcd_bytes(wide.as_bytes()),
        Err(VcdError::LimitExceeded(_))
    ));
    let mut deep = String::from("$timescale 1ns $end\n");
    for _ in 0..100 {
        deep.push_str("$scope module m $end\n");
    }
    deep.push_str("$var wire 1 ! a $end\n$enddefinitions $end\n");
    assert!(matches!(
        parse_vcd_bytes(deep.as_bytes()),
        Err(VcdError::LimitExceeded(_))
    ));
    let backwards = "$var wire 1 ! a $end\n$enddefinitions $end\n#5\n1!\n#4\n0!\n";
    assert!(matches!(
        parse_vcd_bytes(backwards.as_bytes()),
        Err(VcdError::Parse { line: 5, .. })
    ));
}
