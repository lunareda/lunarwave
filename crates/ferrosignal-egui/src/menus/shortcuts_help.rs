// SPDX-License-Identifier: GPL-3.0-or-later
//! Reference table of FerroSignal's keyboard shortcuts and pointer gestures, rendered inside a
//! host's modal or window.

use egui::{RichText, Ui};

use crate::menus::chrome::WaveChrome;
use crate::paint::text::{section_heading_style, small_mono_font_id};

const SHORTCUTS: &[(&str, &str)] = &[
    (
        "Ctrl+Z / Backspace",
        "Undo last zoom, pan, trace, pane, cursor, or note change",
    ),
    ("Ctrl+Shift+Z / Ctrl+Y", "Redo undone change"),
    ("F", "Zoom to fit all data"),
    ("+ or = / -", "Zoom X in / out (Alt+... for active pane Y)"),
    ("[ / ] or PgUp / PgDn", "Pan X left / right"),
    ("Z", "Zoom X between cursors A and B"),
    ("C", "Toggle vertical cursors A and B"),
    ("A / B", "Select active cursor A or B"),
    ("Left / Right", "Nudge active cursor (Shift for 10 samples)"),
    ("H", "Toggle horizontal Y cursors"),
    (
        "Up / Down",
        "Nudge active horizontal cursor, or step panes (Alt: move trace)",
    ),
    ("1..9", "Select active pane 1..9"),
    ("G / L", "Toggle major grid / Logarithmic X axis"),
    (
        "/",
        "Focus signal browser filter (Up/Down + Enter to toggle)",
    ),
    ("Esc", "Cancel box zoom, note placement, or close dialog"),
    ("? / F1", "Toggle this shortcuts reference"),
];

const GESTURES: &[(&str, &str)] = &[
    ("Drag on plot", "2D box zoom (X and Y; Esc cancels)"),
    (
        "Right-drag, Space+Drag, Alt+Drag, or Middle-drag",
        "Pan X and Y freely",
    ),
    (
        "Trackpad 2-finger swipe",
        "Horizontal swipe pans X; vertical scroll zooms X",
    ),
    (
        "Scroll wheel",
        "Zoom X at pointer (Shift or over Y-axis for Y)",
    ),
    (
        "Double-click plot / axis / chip",
        "Fit all / edit axis limits / edit trace expression",
    ),
    ("Shift+Double-click Y-axis", "Autoscale that pane's Y axis"),
    (
        "Drag legend chip or lane label",
        "Move trace to another pane, reorder, or drop in gap for new pane",
    ),
    ("Ctrl/Alt + Drag chip", "Copy trace to another pane"),
    (
        "Delete / Backspace (chip selected)",
        "Remove focused legend trace (Ctrl+Z undoes)",
    ),
    (
        "Click chip swatch",
        "Show or hide trace (click label to focus & attach cursor)",
    ),
    (
        "Middle-click or Alt+Click chip",
        "Solo / unsolo trace in its pane",
    ),
    (
        "Drag pane divider",
        "Resize stacked pane heights (double-click to reset)",
    ),
    ("Drag pane header", "Reorder stacked panes"),
    (
        "Overview strip edges",
        "Drag handles to resize X range, or drag box to pan",
    ),
];

fn format_platform_keys(key: &str) -> String {
    if cfg!(target_os = "macos") {
        key.replace("Ctrl", "Cmd").replace("Alt", "Option")
    } else {
        key.to_owned()
    }
}

/// Render the keyboard shortcuts and pointer gestures reference inside `ui`.
pub fn show_shortcuts_help_contents(ui: &mut Ui, chrome: &WaveChrome) {
    crate::paint::text::ensure_text_styles(ui);
    let mono = small_mono_font_id(ui);
    let render_table = |ui: &mut Ui, id: &str, title: &str, rows: &[(&str, &str)]| {
        ui.label(
            RichText::new(title)
                .text_style(section_heading_style())
                .color(chrome.accent),
        );
        ui.add_space(4.0);
        egui::Grid::new(id)
            .num_columns(2)
            .spacing([14.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                for &(key, desc) in rows {
                    ui.label(
                        RichText::new(format_platform_keys(key))
                            .font(mono.clone())
                            .color(chrome.text_primary),
                    );
                    ui.label(RichText::new(desc).small().color(chrome.text_muted));
                    ui.end_row();
                }
            });
    };

    render_table(ui, "wf_help_keys", "Keyboard Shortcuts", SHORTCUTS);
    ui.add_space(10.0);
    render_table(ui, "wf_help_gestures", "Pointer & Touch Gestures", GESTURES);
}
