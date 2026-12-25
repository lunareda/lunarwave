// SPDX-License-Identifier: GPL-3.0-or-later
//! The menu bar, the tab strip and the status bar around the viewer.

use egui::{Button, RichText};

use crate::app::{Command, FerroSignalApp};
use crate::render::ExportKind;
use crate::settings::AppTheme;

/// The shortcut text shown beside a menu entry.
fn keys(text: &str) -> String {
    if cfg!(target_os = "macos") {
        text.replace("Ctrl+", "Cmd+")
    } else {
        text.to_owned()
    }
}

fn item(ui: &mut egui::Ui, out: &mut Vec<Command>, label: &str, shortcut: &str, cmd: Command) {
    let mut button = Button::new(label);
    if !shortcut.is_empty() {
        button = button.shortcut_text(keys(shortcut));
    }
    if ui.add(button).clicked() {
        out.push(cmd);
        ui.close_menu();
    }
}

fn item_if(
    ui: &mut egui::Ui,
    out: &mut Vec<Command>,
    enabled: bool,
    label: &str,
    shortcut: &str,
    cmd: Command,
) {
    ui.add_enabled_ui(enabled, |ui| item(ui, out, label, shortcut, cmd));
}

/// The File, View and Export menus.
pub fn show_menu_bar(app: &FerroSignalApp, ctx: &egui::Context) -> Vec<Command> {
    let mut out = Vec::new();
    let has_doc = app.active_doc().is_some();
    egui::TopBottomPanel::top("ferrosignal.menu_bar").show(ctx, |ui| {
        egui::menu::bar(ui, |ui| {
            crate::brand::mark(ui, 16.0);
            ui.menu_button("File", |ui| {
                item(ui, &mut out, "Open...", "Ctrl+O", Command::OpenDialog);
                ui.add_enabled_ui(!app.settings.recent.is_empty(), |ui| {
                    ui.menu_button("Open recent", |ui| {
                        for path in &app.settings.recent {
                            let label = path.display().to_string();
                            item(ui, &mut out, &label, "", Command::Open(path.clone()));
                        }
                        ui.separator();
                        item(ui, &mut out, "Clear the list", "", Command::ClearRecent);
                    });
                });
                item_if(
                    ui,
                    &mut out,
                    has_doc,
                    "Overlay another file...",
                    "Ctrl+Shift+O",
                    Command::OverlayDialog,
                );
                ui.separator();
                item_if(ui, &mut out, has_doc, "Reload", "Ctrl+R", Command::Reload);
                let mut follow = app.active_doc().is_some_and(|d| d.follow);
                ui.add_enabled_ui(has_doc, |ui| {
                    if ui
                        .checkbox(&mut follow, "Reload when the file changes")
                        .clicked()
                    {
                        out.push(Command::ToggleFollow);
                        ui.close_menu();
                    }
                });
                ui.separator();
                item_if(
                    ui,
                    &mut out,
                    has_doc,
                    "Save view",
                    "Ctrl+S",
                    Command::SaveView,
                );
                let mut auto = app.settings.save_views;
                if ui
                    .checkbox(&mut auto, "Save and restore views next to files")
                    .on_hover_text(
                        "Keeps the shown signals, panes, cursors, notes and measurements in a \
                         small file beside each data file, and puts them back on open.",
                    )
                    .clicked()
                {
                    out.push(Command::ToggleSaveViews);
                    ui.close_menu();
                }
                ui.separator();
                item_if(
                    ui,
                    &mut out,
                    has_doc,
                    "Close tab",
                    "Ctrl+W",
                    Command::CloseTab(app.active),
                );
                item(ui, &mut out, "Quit", "Ctrl+Q", Command::Quit);
            });
            let can_undo = app.active_doc().is_some_and(|d| d.wf.can_undo());
            let can_redo = app.active_doc().is_some_and(|d| d.wf.can_redo());
            ui.menu_button("Edit", |ui| {
                item_if(ui, &mut out, can_undo, "Undo", "Ctrl+Z", Command::Undo);
                item_if(
                    ui,
                    &mut out,
                    can_redo,
                    "Redo",
                    "Ctrl+Shift+Z",
                    Command::Redo,
                );
            });
            ui.menu_button("View", |ui| {
                ui.menu_button("Theme", |ui| {
                    for theme in AppTheme::ALL {
                        if ui
                            .selectable_label(app.settings.theme == theme, theme.label())
                            .clicked()
                        {
                            out.push(Command::SetTheme(theme));
                            ui.close_menu();
                        }
                    }
                });
                ui.separator();
                item(ui, &mut out, "Larger text", "Ctrl+=", Command::TextBigger);
                item(ui, &mut out, "Smaller text", "Ctrl+-", Command::TextSmaller);
                item(
                    ui,
                    &mut out,
                    "Default text size",
                    "Ctrl+0",
                    Command::TextReset,
                );
                ui.label(
                    RichText::new(format!("Text size {}", app.settings.text_size))
                        .small()
                        .weak(),
                );
                let mut auto_styles = app.active_doc().is_some_and(|d| d.wf.auto_line_styles);
                let mut thick = app.active_doc().is_some_and(|d| d.wf.thick_traces);
                let mut large = app.active_doc().is_some_and(|d| d.wf.large_targets);
                ui.add_enabled_ui(has_doc, |ui| {
                    if ui
                        .checkbox(&mut auto_styles, "Distinguish by line style")
                        .clicked()
                    {
                        out.push(Command::ToggleAutoLineStyles);
                        ui.close_menu();
                    }
                    if ui.checkbox(&mut thick, "Thick traces").clicked() {
                        out.push(Command::ToggleThickTraces);
                        ui.close_menu();
                    }
                    if ui.checkbox(&mut large, "Large hit targets").clicked() {
                        out.push(Command::ToggleLargeTargets);
                        ui.close_menu();
                    }
                });
                ui.separator();
                let tabs = app.tabs.len() > 1;
                item_if(ui, &mut out, tabs, "Next tab", "Ctrl+Tab", Command::NextTab);
                item_if(
                    ui,
                    &mut out,
                    tabs,
                    "Previous tab",
                    "Ctrl+Shift+Tab",
                    Command::PrevTab,
                );
            });
            ui.menu_button("Export", |ui| {
                for (label, kind) in [
                    ("Picture as SVG...", ExportKind::Svg),
                    ("Picture as PNG...", ExportKind::Png),
                    ("Shown traces as CSV...", ExportKind::Csv),
                ] {
                    item_if(ui, &mut out, has_doc, label, "", Command::Export(kind));
                }
            });
            ui.menu_button("Help", |ui| {
                item_if(
                    ui,
                    &mut out,
                    has_doc,
                    "Keyboard & Mouse Shortcuts",
                    "?",
                    Command::ShortcutsHelp,
                );
                item(ui, &mut out, "About FerroSignal", "", Command::About);
            });
        });
    });
    out
}

/// One tab per open file, when there is more than one or a file is loading.
pub fn show_tabs(app: &FerroSignalApp, ctx: &egui::Context) -> Vec<Command> {
    let mut out = Vec::new();
    if app.tabs.is_empty() {
        return out;
    }
    egui::TopBottomPanel::top("ferrosignal.tabs").show(ctx, |ui| {
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                for (idx, tab) in app.tabs.iter().enumerate() {
                    let doc = &tab.doc;
                    let mut title = doc.title.clone();
                    if !doc.overlays().is_empty() {
                        title.push_str(&format!(" +{}", doc.overlays().len()));
                    }
                    let tab_resp = ui
                        .selectable_label(idx == app.active, title)
                        .on_hover_text(doc.path.display().to_string());
                    if tab_resp.clicked() {
                        out.push(Command::SelectTab(idx));
                    }
                    if tab_resp.middle_clicked() {
                        out.push(Command::CloseTab(idx));
                    }
                    if ui
                        .small_button("x")
                        .on_hover_text("Close this tab")
                        .clicked()
                    {
                        out.push(Command::CloseTab(idx));
                    }
                    ui.separator();
                }
            });
        });
    });
    out
}

/// The last message, and what the open file holds.
pub fn show_status_bar(app: &FerroSignalApp, ctx: &egui::Context) {
    let chrome = app.settings.theme.chrome();
    egui::TopBottomPanel::bottom("ferrosignal.status_bar").show(ctx, |ui| {
        ui.horizontal(|ui| {
            if app.loader.busy() {
                ui.spinner();
                ui.label("Reading...");
            }
            if let Some(status) = &app.status {
                let color = if status.error {
                    chrome.danger
                } else {
                    chrome.text_muted
                };
                ui.label(RichText::new(&status.text).color(color));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let Some(doc) = app.active_doc() else {
                    return;
                };
                let points: usize = doc.dataset.plots.iter().map(|p| p.point_count()).sum();
                let follow = if doc.follow {
                    "following changes"
                } else {
                    "not following changes"
                };
                let plots = doc.dataset.plots.len();
                let plural = |n: usize| if n == 1 { "" } else { "s" };
                ui.label(
                    RichText::new(format!(
                        "{plots} plot{}, {points} point{}, {follow}",
                        plural(plots),
                        plural(points)
                    ))
                    .color(chrome.text_muted),
                );
            });
        });
    });
}

/// The program's version and legal notices.
pub fn show_about(app: &mut FerroSignalApp, ctx: &egui::Context) {
    let mut open = app.show_about;
    egui::Window::new("About FerroSignal")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                crate::brand::mark(ui, 40.0);
                ui.heading(format!("FerroSignal {}", env!("CARGO_PKG_VERSION")));
            });
            ui.label("A viewer for circuit simulation waveforms, from the FerroMicro project.");
            ui.separator();
            ui.label(RichText::new(crate::LEGAL_NOTICE).small());
        });
    app.show_about = open;
}
