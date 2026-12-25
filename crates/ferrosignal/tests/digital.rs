// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal::model::digital`.

use ferrosignal::model::digital::*;
use ferrosignal::*;

#[test]
fn a_bus_merges_its_bits_and_reads_in_each_radix() -> Result<(), WaveformError> {
    let xs = [0.0, 1.0, 2.0, 3.0];
    let msb = DigitalTrace::from_analog("b1", &xs, &[0.0, 0.0, 1.8, 1.8], 0.7, 1.1)?;
    let lsb = DigitalTrace::from_levels(
        "b0",
        &xs,
        &[
            DigitalLevel::High,
            DigitalLevel::Low,
            DigitalLevel::High,
            DigitalLevel::Unknown,
        ],
    )?;
    let bus = DigitalTrace::bus("b", &[&msb, &lsb])?;
    let read = |t: f64, radix| bus.value_at(t).map(|w| format_word(w, radix));
    assert_eq!(read(0.5, Radix::Binary).as_deref(), Some("01"));
    assert_eq!(read(1.5, Radix::Decimal).as_deref(), Some("0"));
    assert_eq!(read(2.0, Radix::Hex).as_deref(), Some("3"));
    assert_eq!(read(3.5, Radix::Hex).as_deref(), Some("X"));
    assert_eq!(bus.next_edge(1.0, true), Some(2.0));
    assert_eq!(bus.segments(0.5, 2.5).len(), 3);
    Ok(())
}
