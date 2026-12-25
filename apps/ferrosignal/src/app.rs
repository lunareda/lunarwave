// SPDX-License-Identifier: GPL-3.0-or-later
//! The window: open files as tabs, follow them as they change, and act on the menu.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Key, KeyboardShortcut, Modifiers};
use ferrosignal_egui::WaveEvent;

use crate::document::Document;
use crate::formats::{FileFormat, all_extensions};
use crate::loader::{LoadPurpose, Loaded, Loader};
use crate::render::{DEFAULT_SIZE, ExportKind, export_view};
use crate::session::save_session;
use crate::settings::{AppTheme, DEFAULT_TEXT_SIZE, Settings, apply_style};

/// Where the settings are kept in eframe's storage.
pub const SETTINGS_KEY: &str = "ferrosignal.settings";
/// How often open files are checked for changes.
pub const WATCH_INTERVAL: Duration = Duration::from_millis(750);

/// Something the user asked the app to do, from the menu, a key or the viewer.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    OpenDialog,
    Open(PathBuf),
    OverlayDialog,
    Overlay(PathBuf),
    Reload,
    ToggleFollow,
    SaveView,
    Export(ExportKind),
    ExportTo(ExportKind, PathBuf),
    SelectTab(usize),
    CloseTab(usize),
    NextTab,
    PrevTab,
    SetTheme(AppTheme),
    TextBigger,
    TextSmaller,
    TextReset,
    ToggleSaveViews,
    Undo,
    Redo,
    ToggleAutoLineStyles,
    ToggleThickTraces,
    ToggleLargeTargets,
    ShortcutsHelp,
    ClearRecent,
    About,
    Quit,
}

/// A line in the status bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub error: bool,
}

/// An open tab.
pub struct Tab {
    pub id: u64,
    pub doc: Document,
}

/// The FerroSignal window.
pub struct FerroSignalApp {
    pub settings: Settings,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub status: Option<Status>,
    pub loader: Loader,
    /// Ask the system for file names; off in tests.
    native_dialogs: bool,
    next_id: u64,
    last_watch: Instant,
    style_applied: Option<(AppTheme, u32)>,
    title: String,
    pub quit_requested: bool,
    /// The About window is open.
    pub show_about: bool,
    /// The Keyboard & Mouse Shortcuts dialog is open when no document is active.
    pub show_shortcuts_help: bool,
}

impl FerroSignalApp {
    /// An app that reads files on the calling thread and shows no system dialogs: for tests
    /// and for drawing without a window.
    #[must_use]
    pub fn headless(settings: Settings) -> Self {
        Self::build(settings, Loader::new(true), false)
    }

    /// The app in a window, opening `files`.
    #[must_use]
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> Self {
        let stored = cc.storage.and_then(|s| s.get_string(SETTINGS_KEY));
        let mut app = Self::build(
            Settings::from_json(stored.as_deref()),
            Loader::new(false),
            true,
        );
        let ctx = cc.egui_ctx.clone();
        app.loader.set_wake(move || ctx.request_repaint());
        for file in files {
            app.perform(Command::Open(file));
        }
        app
    }

    fn build(settings: Settings, loader: Loader, native_dialogs: bool) -> Self {
        Self {
            settings,
            tabs: Vec::new(),
            active: 0,
            status: None,
            loader,
            native_dialogs,
            next_id: 1,
            last_watch: Instant::now(),
            style_applied: None,
            title: String::new(),
            quit_requested: false,
            show_about: false,
            show_shortcuts_help: false,
        }
    }

    #[must_use]
    pub fn active_doc(&self) -> Option<&Document> {
        self.tabs.get(self.active).map(|t| &t.doc)
    }

    pub fn active_doc_mut(&mut self) -> Option<&mut Document> {
        self.tabs.get_mut(self.active).map(|t| &mut t.doc)
    }

    fn say(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            error: false,
        });
    }

    fn warn(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            error: true,
        });
    }

    /// Do what `command` asks.
    pub fn perform(&mut self, command: Command) {
        match command {
            Command::OpenDialog => {
                for path in self.pick_files() {
                    self.perform(Command::Open(path));
                }
            }
            Command::Open(path) => self.open(path),
            Command::OverlayDialog => {
                if self.tabs.is_empty() {
                    self.warn("Open a file first, then overlay another on it.");
                } else if let Some(path) = self.pick_files().into_iter().next() {
                    self.perform(Command::Overlay(path));
                }
            }
            Command::Overlay(path) => match self.tabs.get(self.active) {
                Some(tab) => {
                    let purpose = LoadPurpose::Overlay { doc: tab.id };
                    self.loader.start(purpose, path);
                }
                None => self.warn("Open a file first, then overlay another on it."),
            },
            Command::Reload => match self.tabs.get(self.active) {
                Some(tab) => {
                    let purpose = LoadPurpose::Reload { doc: tab.id };
                    self.loader.start(purpose, tab.doc.path.clone());
                }
                None => self.warn("No file is open."),
            },
            Command::ToggleFollow => {
                if let Some(doc) = self.active_doc_mut() {
                    doc.follow = !doc.follow;
                }
            }
            Command::SaveView => self.save_view(self.active, true),
            Command::Export(kind) => {
                if let Some(path) = self.pick_export_path(kind) {
                    self.perform(Command::ExportTo(kind, path));
                }
            }
            Command::ExportTo(kind, path) => self.export(kind, &path),
            Command::SelectTab(idx) => {
                if idx < self.tabs.len() {
                    self.active = idx;
                }
            }
            Command::CloseTab(idx) => self.close_tab(idx),
            Command::NextTab => self.step_tab(true),
            Command::PrevTab => self.step_tab(false),
            Command::SetTheme(theme) => self.settings.theme = theme,
            Command::TextBigger => self.settings.step_text_size(true),
            Command::TextSmaller => self.settings.step_text_size(false),
            Command::TextReset => self.settings.text_size = DEFAULT_TEXT_SIZE,
            Command::ToggleSaveViews => self.settings.save_views = !self.settings.save_views,
            Command::Undo => {
                if let Some(doc) = self.active_doc_mut() {
                    doc.wf.undo();
                }
            }
            Command::Redo => {
                if let Some(doc) = self.active_doc_mut() {
                    doc.wf.redo();
                }
            }
            Command::ToggleAutoLineStyles => {
                if let Some(doc) = self.active_doc_mut() {
                    doc.wf.auto_line_styles = !doc.wf.auto_line_styles;
                }
            }
            Command::ToggleThickTraces => {
                if let Some(doc) = self.active_doc_mut() {
                    doc.wf.thick_traces = !doc.wf.thick_traces;
                }
            }
            Command::ToggleLargeTargets => {
                if let Some(doc) = self.active_doc_mut() {
                    doc.wf.large_targets = !doc.wf.large_targets;
                }
            }
            Command::ShortcutsHelp => {
                if let Some(doc) = self.active_doc_mut() {
                    doc.wf.extras.show_shortcuts_help = !doc.wf.extras.show_shortcuts_help;
                } else {
                    self.show_shortcuts_help = !self.show_shortcuts_help;
                }
            }
            Command::ClearRecent => self.settings.recent.clear(),
            Command::About => self.show_about = true,
            Command::Quit => self.quit_requested = true,
        }
    }

    fn open(&mut self, path: PathBuf) {
        let same = |p: &Path| same_file(p, &path);
        if let Some(idx) = self.tabs.iter().position(|t| same(&t.doc.path)) {
            self.active = idx;
            return;
        }
        if FileFormat::detect(&path).is_none() && path.exists() {
            self.warn(format!(
                "{} is not a file FerroSignal can read. It reads SPICE (.raw), VCD (.vcd) and FST (.fst) results.",
                path.display()
            ));
            return;
        }
        self.loader.start(LoadPurpose::Open, path);
    }

    fn step_tab(&mut self, forward: bool) {
        let n = self.tabs.len();
        if n > 1 {
            self.active = if forward {
                (self.active + 1) % n
            } else {
                (self.active + n - 1) % n
            };
        }
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        if self.settings.save_views {
            self.save_view(idx, false);
        }
        self.tabs.remove(idx);
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len().saturating_sub(1);
        } else if idx < self.active {
            self.active -= 1;
        }
    }

    /// Save the view of tab `idx` next to its file: always when `asked`, else only if it changed.
    fn save_view(&mut self, idx: usize, asked: bool) {
        let Some(tab) = self.tabs.get_mut(idx) else {
            if asked {
                self.warn("No file is open.");
            }
            return;
        };
        let doc = &mut tab.doc;
        if !asked && !doc.view_changed() {
            return;
        }
        let session = doc.session();
        match save_session(&doc.path, &session) {
            Ok(path) => {
                doc.saved = Some(session);
                if asked {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                    self.say(format!("Saved the view as {}.", name.unwrap_or_default()));
                }
            }
            Err(e) => self.warn(format!("Could not save the view: {e}")),
        }
    }

    /// Save every changed view, when the app closes.
    pub fn save_views_on_exit(&mut self) {
        if self.settings.save_views {
            for idx in 0..self.tabs.len() {
                self.save_view(idx, false);
            }
        }
    }

    fn export(&mut self, kind: ExportKind, path: &Path) {
        let theme = self.settings.theme.plot_theme();
        let Some(doc) = self.active_doc() else {
            self.warn("No file is open.");
            return;
        };
        let plot_theme = doc.wf.theme_choice.resolve(theme);
        let result =
            export_view(&doc.dataset, &doc.wf, kind, plot_theme, DEFAULT_SIZE).and_then(|bytes| {
                std::fs::write(path, bytes).map_err(|e| format!("cannot write the file: {e}"))
            });
        match result {
            Ok(()) => self.say(format!("Exported {}.", path.display())),
            Err(e) => self.warn(format!("Could not export {}: {e}", path.display())),
        }
    }

    fn pick_files(&self) -> Vec<PathBuf> {
        if !self.native_dialogs {
            return Vec::new();
        }
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open simulation results")
            .add_filter("All supported files", &all_extensions());
        for format in FileFormat::ALL {
            dialog = dialog.add_filter(format.label(), format.extensions());
        }
        dialog = dialog.add_filter("All files", &["*"]);
        if let Some(dir) = self.recent_dir() {
            dialog = dialog.set_directory(dir);
        }
        dialog.pick_files().unwrap_or_default()
    }

    fn pick_export_path(&self, kind: ExportKind) -> Option<PathBuf> {
        let doc = self.active_doc()?;
        if !self.native_dialogs {
            return None;
        }
        let ext = kind.extension();
        let mut dialog = rfd::FileDialog::new()
            .set_title("Export")
            .set_file_name(doc.export_name(ext))
            .add_filter(ext.to_ascii_uppercase(), &[ext]);
        if let Some(dir) = doc.path.parent() {
            dialog = dialog.set_directory(dir);
        }
        dialog.save_file()
    }

    fn recent_dir(&self) -> Option<PathBuf> {
        self.active_doc()
            .map(|d| d.path.clone())
            .or_else(|| self.settings.recent.first().cloned())
            .and_then(|p| p.parent().map(Path::to_path_buf))
    }

    /// Take in the reads that finished.
    pub fn take_loads(&mut self) {
        for loaded in self.loader.poll() {
            self.take_load(loaded);
        }
    }

    /// Wait up to `timeout` for every read under way, and take them in.
    pub fn finish_loads(&mut self, timeout: Duration) {
        for loaded in self.loader.wait(timeout) {
            self.take_load(loaded);
        }
    }

    fn take_load(&mut self, loaded: Loaded) {
        let name = loaded.path.file_name().map_or_else(
            || loaded.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        match loaded.purpose {
            LoadPurpose::Open => match loaded.result {
                Ok(dataset) => {
                    let plots = dataset.plots.len();
                    let mut doc = Document::new(loaded.path.clone(), dataset, loaded.session);
                    doc.stamp = loaded.stamp;
                    self.tabs.push(Tab {
                        id: self.next_id,
                        doc,
                    });
                    self.next_id += 1;
                    self.active = self.tabs.len() - 1;
                    self.settings.push_recent(&loaded.path);
                    match loaded.session_error {
                        Some(e) => self.warn(format!(
                            "Opened {name}, but its saved view could not be read: {e}"
                        )),
                        None => self.say(format!(
                            "Opened {name} ({plots} plot{}).",
                            if plots == 1 { "" } else { "s" }
                        )),
                    }
                }
                Err(e) => self.warn(format!("Could not open the file: {e}")),
            },
            LoadPurpose::Overlay { doc } => {
                let Some(tab) = self.tabs.iter_mut().find(|t| t.id == doc) else {
                    return;
                };
                let outcome = loaded
                    .result
                    .and_then(|ds| tab.doc.add_overlay(loaded.path.clone(), ds));
                match outcome {
                    Ok(()) => self.say(format!("Overlaid {name}.")),
                    Err(e) => self.warn(format!("Could not overlay the file: {e}")),
                }
            }
            LoadPurpose::Reload { doc } => {
                let Some(tab) = self.tabs.iter_mut().find(|t| t.id == doc) else {
                    return;
                };
                tab.doc.stamp = loaded.stamp;
                match loaded.result {
                    Ok(ds) => {
                        tab.doc.reload(ds);
                        tab.doc.reload_error = None;
                    }
                    Err(e) => tab.doc.reload_error = Some(e),
                }
            }
        }
    }

    /// Start a reload of every followed file that changed on disk.
    pub fn watch_files(&mut self) {
        for tab in &self.tabs {
            if tab.doc.follow && tab.doc.changed_on_disk() {
                self.loader
                    .start(LoadPurpose::Reload { doc: tab.id }, tab.doc.path.clone());
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) -> Vec<Command> {
        let cmd = Modifiers::COMMAND;
        let wants_text = ctx.wants_keyboard_input();
        let mut out = Vec::new();
        if !wants_text {
            let (redo_shift, redo_y, undo) = ctx.input_mut(|i| {
                (
                    i.consume_shortcut(&KeyboardShortcut::new(cmd | Modifiers::SHIFT, Key::Z)),
                    i.consume_shortcut(&KeyboardShortcut::new(cmd, Key::Y)),
                    i.consume_shortcut(&KeyboardShortcut::new(cmd, Key::Z)),
                )
            });
            if redo_shift || redo_y {
                out.push(Command::Redo);
            } else if undo {
                out.push(Command::Undo);
            }
        }
        let table = [
            (
                KeyboardShortcut::new(cmd | Modifiers::SHIFT, Key::O),
                Command::OverlayDialog,
            ),
            (KeyboardShortcut::new(cmd, Key::O), Command::OpenDialog),
            (KeyboardShortcut::new(cmd, Key::R), Command::Reload),
            (
                KeyboardShortcut::new(Modifiers::NONE, Key::F5),
                Command::Reload,
            ),
            (KeyboardShortcut::new(cmd, Key::S), Command::SaveView),
            (
                KeyboardShortcut::new(cmd, Key::W),
                Command::CloseTab(self.active),
            ),
            (
                KeyboardShortcut::new(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab),
                Command::PrevTab,
            ),
            (
                KeyboardShortcut::new(Modifiers::CTRL, Key::Tab),
                Command::NextTab,
            ),
            (
                KeyboardShortcut::new(cmd | Modifiers::SHIFT, Key::Tab),
                Command::PrevTab,
            ),
            (KeyboardShortcut::new(cmd, Key::Tab), Command::NextTab),
            (KeyboardShortcut::new(cmd, Key::Plus), Command::TextBigger),
            (KeyboardShortcut::new(cmd, Key::Equals), Command::TextBigger),
            (KeyboardShortcut::new(cmd, Key::Minus), Command::TextSmaller),
            (KeyboardShortcut::new(cmd, Key::Num0), Command::TextReset),
            (KeyboardShortcut::new(cmd, Key::Q), Command::Quit),
        ];
        ctx.input_mut(|i| {
            out.extend(
                table
                    .into_iter()
                    .filter(|(shortcut, _)| i.consume_shortcut(shortcut))
                    .map(|(_, command)| command),
            );
            if !wants_text
                && self.active_doc().is_none()
                && (i.consume_key(Modifiers::SHIFT, Key::Slash)
                    || i.consume_key(Modifiers::NONE, Key::F1))
            {
                out.push(Command::ShortcutsHelp);
            }
        });
        out
    }

    /// One frame of the window, without eframe: `update` calls this, and tests call it directly.
    pub fn show(&mut self, ctx: &egui::Context) {
        self.take_loads();
        if self.last_watch.elapsed() >= WATCH_INTERVAL {
            self.last_watch = Instant::now();
            self.watch_files();
        }
        let style_key = (self.settings.theme, self.settings.text_size.to_bits());
        if self.style_applied != Some(style_key) {
            apply_style(ctx, &self.settings);
            self.style_applied = Some(style_key);
        }

        let mut commands = self.shortcuts(ctx);
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        commands.extend(dropped.into_iter().map(Command::Open));

        commands.extend(crate::menu::show_menu_bar(self, ctx));
        commands.extend(crate::menu::show_tabs(self, ctx));
        crate::menu::show_status_bar(self, ctx);
        let events = crate::viewer::show_central(self, ctx, &mut commands);
        commands.extend(events.into_iter().filter_map(|event| match event {
            WaveEvent::ExportSvg => Some(Command::Export(ExportKind::Svg)),
            WaveEvent::ExportPng => Some(Command::Export(ExportKind::Png)),
            WaveEvent::ExportCsv => Some(Command::Export(ExportKind::Csv)),
            WaveEvent::OverlayFile => Some(Command::OverlayDialog),
            _ => None,
        }));
        crate::viewer::show_drop_hint(ctx);
        crate::viewer::show_app_shortcuts_dialog(self, ctx);
        crate::menu::show_about(self, ctx);

        for command in commands {
            self.perform(command);
        }
        self.update_title(ctx);
        if self.quit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if !self.tabs.is_empty() || self.loader.busy() {
            ctx.request_repaint_after(WATCH_INTERVAL);
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = self.active_doc().map_or_else(
            || "FerroSignal".to_owned(),
            |d| format!("{} - FerroSignal", d.title),
        );
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

impl eframe::App for FerroSignalApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.show(ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(SETTINGS_KEY, self.settings.to_json());
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_views_on_exit();
    }
}
