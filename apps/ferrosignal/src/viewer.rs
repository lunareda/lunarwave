// SPDX-License-Identifier: GPL-3.0-or-later
//! The open file's viewer filling the window, and the start page when no file is open.

use egui::{Align, Align2, Color32, Key, Layout, RichText, Vec2};
use ferrosignal::{MAX_PLOT_CHIPS, WaveformDataset};
use ferrosignal_egui::analysis::op_table::show_op_table;
use ferrosignal_egui::analysis::readouts::show_cursor_readout;
use ferrosignal_egui::analysis::side_panel::show_side_panel;
use ferrosignal_egui::menus::axis_form::{
    axis_form_title, finish_axis_form, show_axis_form_with_signals,
};
use ferrosignal_egui::menus::chrome::NoControls;
use ferrosignal_egui::menus::shortcuts_help::show_shortcuts_help_contents;
use ferrosignal_egui::menus::toolbar::show_toolbar;
use ferrosignal_egui::paint::overview::show_overview_strip;
use ferrosignal_egui::paint::paint_waveform_canvas;
use ferrosignal_egui::{ToolbarOptions, WaveChrome, WaveEvent, WaveformUiState};

use crate::app::{Command, FerroSignalApp};
use crate::document::Document;

/// Below this width the side panel goes under the plot.
const NARROW: f32 = 580.0;

/// The window's main area: the active file's viewer, or the start page.
pub fn show_central(
    app: &mut FerroSignalApp,
    ctx: &egui::Context,
    commands: &mut Vec<Command>,
) -> Vec<WaveEvent> {
    let chrome = app.settings.theme.chrome();
    let app_plot_theme = app.settings.theme.plot_theme();
    let mut events = Vec::new();
    let busy = app.loader.busy();
    let recent = app.settings.recent.clone();
    egui::CentralPanel::default().show(ctx, |ui| {
        let Some(doc) = app.active_doc_mut() else {
            show_start_page(ui, &chrome, &recent, busy, commands);
            return;
        };
        events = show_document(ui, doc, &chrome, app_plot_theme);
    });
    events
}

fn show_document(
    ui: &mut egui::Ui,
    doc: &mut Document,
    chrome: &WaveChrome,
    app_plot_theme: ferrosignal::PlotTheme,
) -> Vec<WaveEvent> {
    let mut sink = NoControls;
    let dataset = &doc.dataset;
    let wf = &mut doc.wf;
    let events = show_toolbar(wf, ui, Some(dataset), ToolbarOptions::default(), &mut sink);
    ui.separator();
    show_plot_row(ui, wf, dataset, chrome, doc.reload_error.as_deref());
    if wf.cursors_enabled {
        show_cursor_readout(wf, ui, chrome, dataset);
        ui.separator();
    }
    if wf.analysis.show_overview {
        show_overview_strip(wf, ui, chrome, &mut sink, dataset);
    }
    let plot_theme = wf.theme_choice.resolve(app_plot_theme);
    let avail = ui.available_rect_before_wrap();
    let width = avail.width().max(160.0);
    let height = avail.height().max(110.0);
    if wf.show_sidebar && width < NARROW {
        let drawer_h = (height * 0.38).clamp(120.0, 260.0);
        let plot_h = (height - drawer_h - 8.0).max(120.0);
        ui.allocate_ui_with_layout(
            Vec2::new(width, plot_h),
            Layout::top_down(Align::Min),
            |ui| {
                show_body(ui, wf, dataset, chrome, plot_theme);
            },
        );
        ui.separator();
        show_side_panel(wf, ui, dataset, chrome, &mut sink, width, drawer_h);
    } else {
        ui.allocate_ui_with_layout(
            Vec2::new(width, height),
            Layout::left_to_right(Align::Min),
            |ui| {
                if wf.show_sidebar {
                    let drawer_w = (width * 0.24).clamp(200.0, 320.0);
                    show_side_panel(wf, ui, dataset, chrome, &mut sink, drawer_w, height);
                    ui.separator();
                }
                show_body(ui, wf, dataset, chrome, plot_theme);
            },
        );
    }
    show_axis_dialog(ui.ctx(), wf, dataset, chrome);
    show_shortcuts_dialog(ui.ctx(), wf, chrome);
    events
}

/// The plot itself, or the table of values for a one-point result.
fn show_body(
    ui: &mut egui::Ui,
    wf: &mut WaveformUiState,
    dataset: &WaveformDataset,
    chrome: &WaveChrome,
    plot_theme: ferrosignal::PlotTheme,
) {
    let single_point = dataset
        .plots
        .get(wf.active_plot_idx)
        .filter(|p| p.point_count() <= 1 && !wf.op_show_as_plot);
    if let Some(plot) = single_point {
        ui.vertical(|ui| show_op_table(wf, ui, plot, chrome, &mut NoControls));
    } else {
        paint_waveform_canvas(ui, dataset, wf, plot_theme, chrome);
    }
}

/// Which plot of the file is shown, the other runs it can be overlaid with, and notes on the data.
fn show_plot_row(
    ui: &mut egui::Ui,
    wf: &mut WaveformUiState,
    dataset: &WaveformDataset,
    chrome: &WaveChrome,
    reload_error: Option<&str>,
) {
    let active = wf.active_plot_idx;
    let compatible = dataset.compatible_plot_indices(active);
    ui.horizontal_wrapped(|ui| {
        let current = dataset
            .plots
            .get(active)
            .map_or_else(|| "Plot".to_owned(), |p| p.display_label(active));
        let mut picked = None;
        egui::ComboBox::from_id_salt("ferrosignal.plot_select")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (idx, plot) in dataset.plots.iter().enumerate() {
                    let label = format!(
                        "{} ({} points)",
                        plot.display_label(idx),
                        plot.point_count()
                    );
                    if ui.selectable_label(idx == active, label).clicked() {
                        picked = Some(idx);
                    }
                }
            });
        if let Some(idx) = picked.filter(|&i| i != active) {
            switch_plot(wf, dataset, idx);
        }

        if compatible.len() > 1 {
            ui.label(RichText::new("Runs:").color(chrome.text_muted));
            let shown = wf.effective_overlay_plots(dataset);
            for (run, &idx) in compatible.iter().enumerate() {
                if run >= MAX_PLOT_CHIPS && !shown.contains(&idx) {
                    continue;
                }
                let Some(plot) = dataset.plots.get(idx) else {
                    continue;
                };
                // Runs of one sweep share a name: number them unless they carry a label.
                let label = plot
                    .corner
                    .clone()
                    .unwrap_or_else(|| format!("Run {}", run + 1));
                if ui
                    .selectable_label(shown.contains(&idx), label)
                    .on_hover_text("Show or hide this run on the same axes")
                    .clicked()
                {
                    wf.toggle_overlay_plot(idx);
                }
            }
            if compatible.len() > MAX_PLOT_CHIPS {
                let more = compatible.len() - MAX_PLOT_CHIPS;
                ui.label(
                    RichText::new(format!("+ {more} more in the plot list"))
                        .color(chrome.text_muted),
                );
            }
            if shown.len() > 1 {
                let by_run = wf.color_by_corner;
                if ui
                    .selectable_label(by_run, "Color by run")
                    .on_hover_text("Give each run its own color")
                    .clicked()
                {
                    wf.color_by_corner = !by_run;
                }
            }
        }
        if let Some(plot) = dataset.plots.get(active).filter(|p| p.downsampled) {
            let source = plot.source_points.unwrap_or_else(|| plot.point_count());
            ui.label(
                RichText::new(format!(
                    "Thinned for display: {source} to {} points",
                    plot.point_count()
                ))
                .small()
                .color(chrome.accent),
            )
            .on_hover_text(
                "A very large file is reduced to its highest and lowest values per step, so spikes \
                 and extremes stay visible.",
            );
        }
        if let Some(err) = reload_error {
            ui.label(
                RichText::new("Reload failed; showing the last good data").color(chrome.danger),
            )
            .on_hover_text(err);
        }
    });
    ui.separator();
}

/// Show plot `idx` with its default signals, as a fresh start.
pub fn switch_plot(wf: &mut WaveformUiState, dataset: &WaveformDataset, idx: usize) {
    let Some(plot) = dataset.plots.get(idx) else {
        return;
    };
    wf.panes.clear();
    if wf.select_plot(idx, dataset).is_err() {
        return;
    }
    wf.seed_default_traces(plot);
    let compatible = dataset.compatible_plot_indices(idx);
    let labelled = compatible
        .iter()
        .filter_map(|&i| dataset.plots.get(i))
        .any(|p| p.corner.is_some());
    if compatible.len() > 1 && labelled {
        wf.overlay_plot_indices = compatible;
    } else {
        wf.overlay_plot_indices.clear();
    }
    wf.x_range = None;
    wf.clear_history();
    wf.reset_cursors_to_plot(plot);
}

/// The axis and expression form, over the plot.
fn show_axis_dialog(
    ctx: &egui::Context,
    wf: &mut WaveformUiState,
    dataset: &WaveformDataset,
    chrome: &WaveChrome,
) {
    let Some(mut dlg) = wf.axis_dialog.take() else {
        return;
    };
    let Some(plot) = dataset.plots.get(wf.active_plot_idx) else {
        return;
    };
    let signals: Vec<&str> = plot
        .signals
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != plot.x_index)
        .map(|(_, s)| s.name.as_str())
        .collect();
    let enter = ctx.input(|i| i.key_pressed(Key::Enter));
    let mut keep = true;
    egui::Window::new(axis_form_title(dlg.kind))
        .id(egui::Id::new("ferrosignal.axis_dialog"))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            if let Some(outcome) = show_axis_form_with_signals(
                ui,
                &mut dlg,
                chrome,
                &mut NoControls,
                enter,
                320.0,
                &signals,
            ) {
                keep = finish_axis_form(wf, plot, &mut dlg, outcome);
            }
        });
    if keep && wf.axis_dialog.is_none() {
        wf.axis_dialog = Some(dlg);
    }
}

fn show_shortcuts_dialog(ctx: &egui::Context, wf: &mut WaveformUiState, chrome: &WaveChrome) {
    if !wf.extras.show_shortcuts_help {
        return;
    }
    let mut open = true;
    egui::Window::new("Waveform Shortcuts & Gestures")
        .id(egui::Id::new("ferrosignal.shortcuts_help"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            show_shortcuts_help_contents(ui, chrome);
        });
    if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
        wf.extras.show_shortcuts_help = false;
    }
}

/// Show the shortcuts dialog when opened from the start page (no document active).
pub fn show_app_shortcuts_dialog(app: &mut FerroSignalApp, ctx: &egui::Context) {
    if !app.show_shortcuts_help || app.active_doc().is_some() {
        return;
    }
    let chrome = app.settings.theme.chrome();
    let mut open = true;
    egui::Window::new("Waveform Shortcuts & Gestures")
        .id(egui::Id::new("ferrosignal.shortcuts_help"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            show_shortcuts_help_contents(ui, &chrome);
        });
    if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
        app.show_shortcuts_help = false;
    }
}

fn show_start_page(
    ui: &mut egui::Ui,
    chrome: &WaveChrome,
    recent: &[std::path::PathBuf],
    busy: bool,
    commands: &mut Vec<Command>,
) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.22).min(160.0));
        ui.heading("FerroSignal");
        ui.label(
            RichText::new(
                "Open a simulation results file (.raw, .vcd, .fst) to see its waveforms.",
            )
            .color(chrome.text_muted),
        );
        ui.add_space(12.0);
        if busy {
            ui.spinner();
            ui.label("Reading the file...");
        } else if ui.button("Open a file...").clicked() {
            commands.push(Command::OpenDialog);
        }
        ui.label(RichText::new("or drop a file on this window").color(chrome.text_muted));
        if !recent.is_empty() {
            ui.add_space(20.0);
            ui.label(RichText::new("Recent files").strong());
            for path in recent.iter().take(8) {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                if ui
                    .link(name)
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    commands.push(Command::Open(path.clone()));
                }
            }
        }
    });
}

/// A note over the window while a file is dragged over it.
pub fn show_drop_hint(ctx: &egui::Context) {
    let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
    if !hovering {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("ferrosignal.drop_hint"),
    ));
    let rect = ctx.screen_rect();
    let visuals = ctx.style().visuals.clone();
    let shade = if visuals.dark_mode {
        Color32::from_black_alpha(170)
    } else {
        Color32::from_white_alpha(200)
    };
    painter.rect_filled(rect, 0.0, shade);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Drop to open",
        egui::TextStyle::Heading.resolve(&ctx.style()),
        visuals.strong_text_color(),
    );
}
