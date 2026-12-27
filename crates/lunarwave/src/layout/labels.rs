// SPDX-License-Identifier: GPL-3.0-or-later
//! The room left of the panes for tick labels and the names of logic lanes.

use crate::layout::PlotLayout;
use crate::spec::{PaneMode, PlotSpec};

/// Least room left of the panes.
const MIN_ROOM: f32 = 74.0;
/// The most of the plot's width that names may take; longer ones are shortened.
const MAX_SHARE: f32 = 0.35;
/// Width of a character of the labels.
const CHAR_WIDTH: f32 = 6.8;
/// Space on both sides of a label together.
const MARGIN: f32 = 12.0;

fn room_for(chars: usize, width: f32) -> f32 {
    (chars as f32 * CHAR_WIDTH + MARGIN)
        .min(width * MAX_SHARE)
        .max(MIN_ROOM)
}

/// Room for the names of the lanes that `spec` shows.
pub(crate) fn room_for_names(spec: &PlotSpec) -> f32 {
    let lanes = |mode: &PaneMode| matches!(mode, PaneMode::Lanes { .. });
    let longest = spec
        .panes
        .iter()
        .filter(|pane| lanes(&pane.mode))
        .flat_map(|pane| pane.traces.iter().filter(|trace| trace.visible))
        .map(|trace| {
            let name = trace.label.as_ref().unwrap_or(&trace.signal);
            name.chars().count()
        })
        .max();
    room_for(longest.unwrap_or(0), spec.width as f32)
}

/// Room for the tick labels that `layout` has, which need more decimals on a narrow range.
pub(crate) fn room_for_ticks(layout: &PlotLayout) -> f32 {
    let ticks = layout.panes.iter().flat_map(|pane| &pane.y_ticks);
    let longest = ticks.map(|tick| tick.label.chars().count()).max();
    room_for(longest.unwrap_or(0), layout.width as f32)
}

/// `label` shortened to `max_chars` by cutting out its middle, and the full label when it was
/// shortened.
#[must_use]
pub fn elide_middle(label: &str, max_chars: usize) -> (String, Option<String>) {
    let count = label.chars().count();
    if count <= max_chars || max_chars < 5 {
        return (label.to_owned(), None);
    }
    let keep = max_chars - 1;
    let head = keep.div_ceil(2);
    let tail = keep - head;
    let start: String = label.chars().take(head).collect();
    let end: String = label.chars().skip(count - tail).collect();
    (format!("{start}…{end}"), Some(label.to_owned()))
}
