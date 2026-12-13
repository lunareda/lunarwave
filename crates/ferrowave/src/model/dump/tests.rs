// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn short_values_extend_on_the_left_as_the_standard_says() {
    let word = |text: &[u8]| {
        parse_logic_text(text, 4)
            .map(|w| crate::format_word(&w, crate::Radix::Binary))
            .unwrap_or_default()
    };
    assert_eq!(word(b"1"), "0001");
    assert_eq!(word(b"x1"), "XXX1");
    assert_eq!(
        parse_logic_text(b"z", 4).map(|w| w.bits),
        Ok(vec![DigitalLevel::HighZ; 4])
    );
    assert_eq!(word(b"110101"), "0101");
    assert!(parse_logic_text(b"12", 4).is_err());
}

#[test]
fn aliases_share_changes_and_count_against_the_limits() -> Result<(), WaveformError> {
    let mut dump = DumpBuilder::new(1e-9)?;
    dump.push_scope("tb")?;
    let clk = dump.add_signal("clk", DumpVarKind::Logic { width: 1 })?;
    let ramp = dump.add_signal("ramp", DumpVarKind::Real)?;
    dump.push_scope("dut")?;
    dump.add_alias(clk, "clk")?;
    dump.pop_scope();
    dump.pop_scope();
    dump.set_time(0)?;
    dump.change_text(clk, b"0")?;
    dump.change_real(ramp, 0.5)?;
    dump.set_time(5)?;
    dump.change_text(clk, b"1")?;
    dump.set_time(10)?;
    dump.change_real(ramp, 1.0)?;
    assert!(dump.set_time(9).is_err(), "time cannot go back");
    // Two names, two changes each.
    assert_eq!(dump.changes, 6);

    let plot = dump.finish("test", "", "")?;
    assert_eq!(plot.x_values(), Some(vec![0.0, 10e-9]));
    let inner = plot.digital_trace("tb.dut.clk").map(|t| t.changes.len());
    assert_eq!(inner, Some(2));
    let outer = plot.digital_trace("tb.clk").map(|t| &t.changes);
    assert_eq!(outer, plot.digital_trace("tb.dut.clk").map(|t| &t.changes));
    assert!(plot.digital_trace("clk").is_none(), "two traces end in clk");
    assert_eq!(
        plot.signal_by_name("tb.ramp")
            .map(|(_, s)| s.data.real_at(1)),
        Some(Some(1.0))
    );
    Ok(())
}

#[test]
fn saved_groups_past_the_limits_are_refused() {
    let mut trace = DigitalTrace::new("a", 2);
    trace.changes.push(crate::DigitalChange {
        time: 0.0,
        value: LogicWord::bit(DigitalLevel::High),
    });
    let group = DigitalGroup {
        name: "tb".to_owned(),
        scope: "tb".to_owned(),
        traces: vec![trace],
    };
    assert!(
        validate_groups(&[group]).is_err(),
        "a 1-bit value on a 2-bit trace"
    );
}
