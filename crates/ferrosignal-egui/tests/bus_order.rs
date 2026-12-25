// SPDX-License-Identifier: GPL-3.0-or-later
//! Grouping logic lanes into a bus: the bit order follows the lanes' indices, not their order on
//! screen (lanes listed `d[0]` first used to make `d[0]` the most significant bit).

use ferrosignal::{PaneMode, Radix};
use ferrosignal_egui::state::{WaveformPaneConfig, WaveformTraceConfig, WaveformUiState};

fn grouped(names: &[&str]) -> WaveformTraceConfig {
    let mut wf = WaveformUiState {
        panes: vec![WaveformPaneConfig::with_traces(
            names.iter().map(|n| WaveformTraceConfig::new(*n)).collect(),
        )],
        ..WaveformUiState::default()
    };
    wf.set_pane_mode(0, PaneMode::Lanes { radix: Radix::Hex });
    assert!(wf.group_lanes_into_bus(0));
    wf.panes[0].traces[0].clone()
}

#[test]
fn a_bus_takes_its_bit_order_from_the_lane_names() {
    let bus = grouped(&["tb.d[0]", "tb.d[1]", "tb.d[2]", "tb.d[3]"]);
    assert_eq!(bus.bus, ["tb.d[3]", "tb.d[2]", "tb.d[1]", "tb.d[0]"]);
    assert_eq!(bus.expr, "tb.d[3:0]");

    let bus = grouped(&["v(q0)", "v(q2)", "v(q1)"]);
    assert_eq!(bus.bus, ["v(q2)", "v(q1)", "v(q0)"]);

    // Names that cannot tell the order keep the order on screen.
    let bus = grouped(&["clk", "en"]);
    assert_eq!(bus.bus, ["clk", "en"]);

    // For those, the menu can swap the ends.
    let mut wf = WaveformUiState {
        panes: vec![WaveformPaneConfig::with_traces(vec![
            WaveformTraceConfig::new("clk"),
            WaveformTraceConfig::new("en"),
        ])],
        ..WaveformUiState::default()
    };
    wf.set_pane_mode(0, PaneMode::Lanes { radix: Radix::Hex });
    assert!(wf.group_lanes_into_bus(0));
    wf.reverse_bus_bits(0, 0);
    assert_eq!(wf.panes[0].traces[0].bus, ["en", "clk"]);
}
