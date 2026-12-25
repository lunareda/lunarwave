// SPDX-License-Identifier: GPL-3.0-or-later
//! The viewer's toolbar, in groups: view, cursors, traces and panes, analysis tools, and look
//! and output. What changes only the view happens here; what needs files or data from outside
//! comes back to the host as a [`WaveEvent`].

use egui::{Button, Response, Ui};
use ferrosignal::{ScaleMode, WaveformDataset};

use crate::analysis::CursorSnap;
use crate::analysis::export_csv::{copy_visible_traces_csv, has_visible_traces_csv};
use crate::interact::keys::{CURSORS_KEY, FIT_KEY, NUDGE_KEYS, REDO_KEY, UNDO_KEY};
use crate::menus::chrome::ControlSink;
use crate::menus::controls::menu_button;
use crate::state::dialog::AxisEditDialog;
use crate::state::{WaveformSideTab, WaveformThemeChoice, WaveformUiState};

/// An action the viewer asks its host to carry out. The widget cannot do these itself: they
/// write or read files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WaveEvent {
    /// Save the shown panes as an SVG picture.
    ExportSvg,
    /// Save the shown panes as a PNG picture.
    ExportPng,
    /// Save the shown traces as CSV, X first, one column per trace.
    ExportCsv,
    /// Open another result file and overlay its plots on these.
    OverlayFile,
}

/// What the toolbar shows besides the view controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolbarOptions {
    /// Offer "Overlay file...".
    pub overlay: bool,
    /// Offer the plot theme menu.
    pub theme: bool,
}

impl Default for ToolbarOptions {
    fn default() -> Self {
        Self {
            overlay: true,
            theme: true,
        }
    }
}

fn tool(ui: &mut Ui, label: &str, tooltip: &str, selected: bool, enabled: bool) -> Response {
    ui.add_enabled(enabled, Button::new(label).selected(selected))
        .on_hover_text(tooltip)
}

/// Draw the toolbar over the plot and return what the host should do.
pub fn show_toolbar(
    wf: &mut WaveformUiState,
    ui: &mut Ui,
    dataset: Option<&WaveformDataset>,
    options: ToolbarOptions,
    sink: &mut dyn ControlSink,
) -> Vec<WaveEvent> {
    let mut events = Vec::new();
    let active_plot = dataset.and_then(|ds| ds.plots.get(wf.active_plot_idx));
    let has_data = dataset.is_some();
    ui.horizontal_wrapped(|ui| {
        // View
        let fit = tool(ui, "Fit", &format!("Fit all ({FIT_KEY})"), false, has_data);
        if fit.clicked() {
            wf.reset_all_zoom();
        }
        sink.register_rect("waveform.fit", fit.rect);
        let undo = tool(
            ui,
            "Undo",
            &format!("Undo ({UNDO_KEY})"),
            false,
            wf.can_undo(),
        );
        if undo.clicked() {
            wf.undo();
        }
        sink.register_rect("waveform.undo_zoom", undo.rect);
        sink.register_rect("waveform.undo", undo.rect);
        let redo = tool(
            ui,
            "Redo",
            &format!("Redo ({REDO_KEY})"),
            false,
            wf.can_redo(),
        );
        if redo.clicked() {
            wf.redo();
        }
        sink.register_rect("waveform.redo", redo.rect);
        let log = match wf.x_scale_override {
            Some(mode) => mode == ScaleMode::Log10,
            None => active_plot.is_some_and(|p| p.default_x_scale == ScaleMode::Log10),
        };
        let log_x = tool(ui, "Log X", "Logarithmic X axis", log, has_data);
        if log_x.clicked() {
            wf.push_undo_snapshot();
            wf.x_scale_override = Some(if log {
                ScaleMode::Linear
            } else {
                ScaleMode::Log10
            });
            wf.x_range = None;
        }
        sink.register_rect("waveform.log_x", log_x.rect);
        menu_button(ui, "View", |ui| {
            ui.checkbox(&mut wf.show_grid, "Major grid");
            ui.checkbox(&mut wf.show_minor_grid, "Minor grid");
            ui.checkbox(&mut wf.show_legend, "Legend");
            ui.checkbox(&mut wf.analysis.show_overview, "Overview strip");
            ui.separator();
            if ui.button("Keyboard shortcuts (?)").clicked() {
                wf.extras.show_shortcuts_help = !wf.extras.show_shortcuts_help;
                ui.close_menu();
            }
        });
        sink.register("waveform.grid");
        ui.separator();

        // Cursors
        let cursors = tool(
            ui,
            "Cursors",
            &format!("Cursors ({CURSORS_KEY}). Move the active one with {NUDGE_KEYS}"),
            wf.cursors_enabled,
            has_data,
        );
        if cursors.clicked() {
            wf.push_undo_snapshot();
            if wf.cursors_enabled {
                wf.cursors_enabled = false;
            } else if let Some(plot) = active_plot {
                wf.enable_cursors(plot);
            } else {
                wf.cursors_enabled = true;
            }
        }
        sink.register_rect("waveform.cursors", cursors.rect);
        let zoom_cur = tool(
            ui,
            "Zoom A-B",
            "Zoom between cursors A and B (Z)",
            false,
            has_data && wf.cursors_enabled,
        );
        if zoom_cur.clicked() {
            wf.zoom_to_cursors();
        }
        sink.register_rect("waveform.zoom_cursors", zoom_cur.rect);
        let snap = wf.analysis.snap;
        menu_button(ui, "Snap", |ui| {
            for mode in CursorSnap::all() {
                if ui.selectable_label(snap == mode, mode.label()).clicked() {
                    wf.analysis.snap = mode;
                    ui.close_menu();
                }
            }
        });
        sink.register("waveform.snap");
        ui.separator();

        // Traces and panes
        let add_expr = tool(
            ui,
            "+ Expr",
            "Add a trace from an expression",
            false,
            has_data,
        );
        if add_expr.clicked() {
            wf.axis_dialog = Some(AxisEditDialog::for_add_expr(wf.target_pane_index()));
        }
        sink.register_rect("waveform.add_expr", add_expr.rect);
        let add_pane = tool(ui, "+ Pane", "Add an empty plot pane", false, has_data);
        if add_pane.clicked() {
            wf.add_empty_pane();
        }
        sink.register_rect("waveform.add_pane", add_pane.rect);
        ui.separator();

        // Analysis tools open their tab in the side panel.
        for (label, tab, tip, id) in [
            (
                "Measure",
                WaveformSideTab::Measure,
                "Measurements",
                "waveform.tool.measure",
            ),
            (
                "Spectrum",
                WaveformSideTab::Spectrum,
                "Spectrum and distortion",
                "waveform.tool.spectrum",
            ),
            (
                "Notes",
                WaveformSideTab::Notes,
                "Notes on the plot",
                "waveform.tool.notes",
            ),
        ] {
            let open = wf.show_sidebar && wf.sidebar_tab == tab;
            let resp = tool(ui, label, tip, open, has_data);
            if resp.clicked() {
                if open {
                    wf.show_sidebar = false;
                } else {
                    wf.show_sidebar = true;
                    wf.sidebar_tab = tab;
                }
                wf.sidebar_user_overridden = true;
            }
            sink.register_rect(id, resp.rect);
        }
        let keep = wf.analysis.keep_reference;
        let keep_resp = tool(
            ui,
            "Reference",
            "Keep the previous run as a faint reference",
            keep,
            has_data,
        );
        if keep_resp.clicked() {
            wf.analysis.set_keep_reference(!keep, active_plot);
        }
        sink.register_rect("waveform.keep_reference", keep_resp.rect);
        let panel = tool(
            ui,
            "Panel",
            "Side panel: signals, statistics, cursors, measurements, spectrum and notes",
            wf.show_sidebar,
            true,
        );
        if panel.clicked() {
            wf.show_sidebar = !wf.show_sidebar;
            wf.sidebar_user_overridden = true;
        }
        sink.register_rect("waveform.sidebar", panel.rect);
        ui.separator();

        // Look and output
        if options.theme {
            let theme_resp = menu_button(ui, "Theme", |ui| {
                for choice in WaveformThemeChoice::all() {
                    if ui
                        .selectable_label(wf.theme_choice == choice, choice.label())
                        .clicked()
                    {
                        wf.theme_choice = choice;
                        ui.close_menu();
                    }
                }
                ui.separator();
                ui.checkbox(&mut wf.auto_line_styles, "Distinguish by line style");
                ui.checkbox(&mut wf.thick_traces, "Thick traces");
                ui.checkbox(&mut wf.large_targets, "Large hit targets");
            });
            sink.register_rect("waveform.theme", theme_resp.response.rect);
        }
        if let Some(ds) = dataset {
            if options.overlay {
                let overlay = tool(
                    ui,
                    "Overlay...",
                    "Open another result file and overlay it as a corner",
                    false,
                    true,
                );
                if overlay.clicked() {
                    events.push(WaveEvent::OverlayFile);
                }
                sink.register_rect("waveform.overlay_raw", overlay.rect);
            }
            menu_button(ui, "Export", |ui| {
                for (label, event) in [
                    ("Export SVG...", WaveEvent::ExportSvg),
                    ("Export PNG...", WaveEvent::ExportPng),
                    ("Export CSV...", WaveEvent::ExportCsv),
                ] {
                    if ui.button(label).clicked() {
                        events.push(event);
                        ui.close_menu();
                    }
                }
                let can_copy = has_visible_traces_csv(ds, wf);
                if ui
                    .add_enabled(can_copy, Button::new("Copy visible traces as CSV"))
                    .on_disabled_hover_text("No visible trace to copy")
                    .clicked()
                {
                    copy_visible_traces_csv(ui, ds, wf);
                    ui.close_menu();
                }
            });
            sink.register("waveform.export");
        }
    });
    events
}
