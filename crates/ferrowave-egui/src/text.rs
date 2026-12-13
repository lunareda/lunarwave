// SPDX-License-Identifier: GPL-3.0-or-later
//! The two named text styles the widget uses, and a way to make sure a host has them.
//!
//! egui stops on a named text style that is not registered, so every entry point of the widget
//! calls [`ensure_text_styles`] first. A host that registers the styles itself (with the same
//! names) keeps its own sizes.

use std::sync::Arc;

use egui::{Context, FontId, TextStyle, Ui};

const PANEL_TITLE: &str = "panel_title";
const SECTION_HEADING: &str = "section_heading";

/// Panel, dialog and plot titles.
#[must_use]
pub fn panel_title_style() -> TextStyle {
    TextStyle::Name(Arc::from(PANEL_TITLE))
}

/// Section headings inside menus and drawers.
#[must_use]
pub fn section_heading_style() -> TextStyle {
    TextStyle::Name(Arc::from(SECTION_HEADING))
}

fn has_named_styles(style: &egui::Style) -> bool {
    style.text_styles.contains_key(&panel_title_style())
        && style.text_styles.contains_key(&section_heading_style())
}

fn add_named_styles(style: &mut egui::Style) {
    let body = style
        .text_styles
        .get(&TextStyle::Body)
        .cloned()
        .unwrap_or_else(|| FontId::proportional(13.0));
    let title = FontId::new(body.size * 1.12, body.family.clone());
    let heading = FontId::new(body.size * 1.07, body.family);
    style
        .text_styles
        .entry(panel_title_style())
        .or_insert(title);
    style
        .text_styles
        .entry(section_heading_style())
        .or_insert(heading);
}

/// Register the two named styles from egui's own sizes when the host has not, on the
/// context (for menus and windows opened later) and on `ui` itself.
pub fn ensure_text_styles(ui: &mut Ui) {
    let ctx: Context = ui.ctx().clone();
    if !has_named_styles(&ctx.style()) {
        ctx.style_mut(add_named_styles);
    }
    if !has_named_styles(ui.style()) {
        add_named_styles(ui.style_mut());
    }
}

/// A small monospace font for readouts and tables.
#[must_use]
pub fn small_mono_font_id(ui: &Ui) -> FontId {
    let base = ui
        .style()
        .text_styles
        .get(&TextStyle::Monospace)
        .map_or(12.0, |f| f.size);
    FontId::monospace((base * 0.88).max(11.0).round())
}

/// The size of a text style, or `fallback` when it is not registered.
#[must_use]
pub fn style_size(style: &egui::Style, text_style: &TextStyle, fallback: f32) -> f32 {
    style
        .text_styles
        .get(text_style)
        .map_or(fallback, |f| f.size)
}
