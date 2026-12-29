// SPDX-License-Identifier: GPL-3.0-or-later
//! Text notes on the plot: where they land in pixels, and how SVG writes them.

use std::fmt::Write as _;

use crate::layout::project::{map_x_norm, map_y_norm_for_scale};
use crate::layout::{LayoutPane, PlotLayout};
use crate::model::ScaleMode;
use crate::render::xml_escape;

/// Text note placed on a pane, in pixels, built from [`crate::NoteSpec`].
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutNote {
    pub text: String,
    /// Point the note refers to.
    pub x_px: f32,
    pub y_px: f32,
    /// Where the text starts; equals the point when there is no arrow.
    pub text_x: f32,
    pub text_y: f32,
    pub arrow: bool,
    /// Index of the note in [`crate::PlotSpec::notes`].
    pub source: usize,
}

pub(crate) fn layout_notes(
    notes: &[crate::NoteSpec],
    panes: &[LayoutPane],
    x_min: f64,
    x_max: f64,
    x_scale: ScaleMode,
    pad_left: f32,
    total_w: f32,
) -> Vec<LayoutNote> {
    let mut out = Vec::new();
    for (source, note) in notes.iter().enumerate() {
        // A note sits at a place on the shared X axis, which an X-Y pane does not show.
        let Some(pane) = panes.get(note.pane).filter(|p| p.own_x.is_none()) else {
            continue;
        };
        let (Some(u), Some(v)) = (
            map_x_norm(note.x, x_min, x_max, x_scale),
            map_y_norm_for_scale(note.y, pane.y_min, pane.y_max, pane.y_scale),
        ) else {
            continue;
        };
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) || note.text.trim().is_empty() {
            continue;
        }
        let x_px = pad_left + (u as f32) * total_w;
        let y_px = pane.rect.y + (1.0 - v as f32) * pane.rect.h;
        let (text_x, text_y) = if note.arrow {
            let dx = if u > 0.7 { -60.0 } else { 24.0 };
            let dy = if v > 0.7 { 22.0 } else { -22.0 };
            (x_px + dx, y_px + dy)
        } else {
            (x_px + 4.0, y_px - 4.0)
        };
        out.push(LayoutNote {
            text: note.text.clone(),
            x_px,
            y_px,
            text_x,
            text_y,
            arrow: note.arrow,
            source,
        });
    }
    out
}

/// Write the layout's notes as SVG lines, dots and text.
pub(crate) fn write_svg_notes(svg: &mut String, layout: &PlotLayout) {
    for note in &layout.notes {
        let color = layout.palette.text.to_hex_rgb();
        if note.arrow {
            let _ = writeln!(
                svg,
                r#"  <line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{color}" stroke-width="1" />"#,
                note.text_x, note.text_y, note.x_px, note.y_px
            );
            let _ = writeln!(
                svg,
                r#"  <circle cx="{:.2}" cy="{:.2}" r="2.5" fill="{color}" />"#,
                note.x_px, note.y_px
            );
        }
        let _ = writeln!(
            svg,
            r#"  <text x="{:.2}" y="{:.2}" font-family="ui-sans-serif, sans-serif" font-size="11" fill="{color}">{}</text>"#,
            note.text_x,
            note.text_y,
            xml_escape(&note.text)
        );
    }
}
