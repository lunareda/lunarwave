// SPDX-License-Identifier: GPL-3.0-or-later
//! The parts of the plot specification that the waveform extras add: X-Y and logic lane panes,
//! sweep family colours and labels, and horizontal cursors.

use ferrowave::{PaneMode, PaneSpec, PlotColor, SweepFamily, ThemePalette, TraceSpec, YCursorSpec};

use crate::interact::PaneMapping;
use crate::state::{WaveformPaneConfig, WaveformUiState};

/// The specification of an X-Y or lanes pane, which draws only the active run's traces.
pub fn special_pane_spec(pane: &WaveformPaneConfig) -> Option<(PaneSpec, Vec<usize>)> {
    if pane.mode == PaneMode::Analog {
        return None;
    }
    let traces = pane
        .traces
        .iter()
        .map(|tr| {
            let mut ts = TraceSpec::real(tr.expr.clone());
            ts.label.clone_from(&tr.label);
            ts.color = tr.color;
            ts.line_width = tr.line_width;
            ts.line_style = tr.line_style;
            ts.visible = tr.visible;
            ts.bus.clone_from(&tr.bus);
            ts
        })
        .collect();
    let visible = pane
        .traces
        .iter()
        .enumerate()
        .filter(|(_, t)| t.visible)
        .map(|(i, _)| i)
        .collect();
    let mut ps = PaneSpec::new(traces);
    ps.title = pane.title.clone();
    ps.y_range = pane.y_range;
    ps.y_tick_step = pane.y_tick_step;
    ps.mode = pane.mode.clone();
    Some((ps, visible))
}

/// Colour, label tag and width change of the curve drawn from `plot_index` when the overlaid
/// runs form a sweep family. Curves other than the picked one are drawn faint.
pub fn family_style(
    family: &SweepFamily,
    palette: &ThemePalette,
    plot_index: usize,
    picked: Option<usize>,
) -> Option<(PlotColor, String, f32)> {
    let rank = family.rank_of(plot_index)?;
    let mut color = SweepFamily::color(palette, rank, family.members.len());
    let mut extra_width = 0.0;
    match picked {
        Some(p) if p == plot_index => extra_width = 1.0,
        Some(_) => color.a = 70,
        None => {}
    }
    Some((color, family.legend(rank)?, extra_width))
}

/// The horizontal cursors, on the first specification pane drawn for their pane.
pub fn y_cursor_spec(state: &WaveformUiState, mappings: &[PaneMapping]) -> Option<YCursorSpec> {
    let cursors = state.extras.y_cursors?;
    let pane = mappings
        .iter()
        .position(|m| m.ui_pane_idx == cursors.ui_pane)?;
    Some(YCursorSpec {
        pane,
        a: cursors.a,
        b: cursors.b,
    })
}
