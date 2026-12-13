// SPDX-License-Identifier: GPL-3.0-or-later
//! The user's text notes on a plot, and the edits made to them after they are placed.

use serde::{Deserialize, Serialize};

use crate::layout::notes::LayoutNote;

/// Where a note sits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "at", rename_all = "snake_case")]
pub enum NoteAnchor {
    /// A fixed point in a pane's data coordinates.
    Point { pane: usize, x: f64, y: f64 },
    /// On a trace at an X value: it follows the trace when zoomed or rerun.
    Trace { expr: String, x: f64 },
}

/// A user's text note or marker on the plot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotNote {
    pub text: String,
    pub anchor: NoteAnchor,
    /// Drawn with an arrow from the text to the point.
    #[serde(default)]
    pub arrow: bool,
}

/// Longest note text kept.
pub const MAX_NOTE_CHARS: usize = 200;

impl PlotNote {
    /// Move the note to `(x, y)` in `pane`. A note on a trace only moves along it.
    pub fn move_to(&mut self, pane: usize, x: f64, y: f64) {
        if !(x.is_finite() && y.is_finite()) {
            return;
        }
        match &mut self.anchor {
            NoteAnchor::Point {
                pane: at_pane,
                x: at_x,
                y: at_y,
            } => {
                *at_pane = pane;
                *at_x = x;
                *at_y = y;
            }
            NoteAnchor::Trace { x: at_x, .. } => *at_x = x,
        }
    }

    /// Replace the text, trimmed and cut to [`MAX_NOTE_CHARS`]. Empty text is refused.
    pub fn set_text(&mut self, text: &str) -> bool {
        let trimmed: String = text.trim().chars().take(MAX_NOTE_CHARS).collect();
        if trimmed.is_empty() {
            return false;
        }
        self.text = trimmed;
        true
    }
}

/// The note whose text or point is under `(x, y)` in plot pixels, given the text's average
/// character width and line height. Returns the note's index in the plot specification.
#[must_use]
pub fn note_at(notes: &[LayoutNote], x: f32, y: f32, char_w: f32, line_h: f32) -> Option<usize> {
    notes.iter().rev().find_map(|note| {
        let width = note.text.chars().count() as f32 * char_w;
        let in_text = x >= note.text_x - 2.0
            && x <= note.text_x + width + 2.0
            && y >= note.text_y - line_h - 2.0
            && y <= note.text_y + 4.0;
        let near_point = (x - note.x_px).hypot(y - note.y_px) <= 6.0;
        (in_text || near_point).then_some(note.source)
    })
}
