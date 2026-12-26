// SPDX-License-Identifier: GPL-3.0-or-later
//! The window run frame by frame without a screen: files open as tabs, overlay, export, keep
//! their view next to them, and follow a file a simulator is still writing.

use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use lunarwave_app::render::ExportKind;
use lunarwave_app::session::session_path;
use lunarwave_app::settings::{AppTheme, Settings};
use lunarwave_app::{Command, LunarWaveApp};

type TestResult = Result<(), Box<dyn Error>>;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/raw")
}

fn scratch(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("lunarwave-win-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn frame(ctx: &egui::Context, app: &mut LunarWaveApp, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 780.0))),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.show(ctx));
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn click(pos: Pos2) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ]
}

fn headless() -> LunarWaveApp {
    LunarWaveApp::headless(Settings {
        save_views: false,
        ..Settings::default()
    })
}

#[test]
fn every_real_file_opens_and_survives_use_in_every_theme() -> TestResult {
    let ctx = egui::Context::default();
    let mut app = headless();
    let mut files: Vec<PathBuf> = std::fs::read_dir(fixtures())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "raw"))
        .collect();
    files.sort();
    for path in &files {
        app.perform(Command::Open(path.clone()));
    }
    frame(&ctx, &mut app, Vec::new());
    assert_eq!(app.tabs.len(), files.len(), "{:?}", app.status);
    // Opening a file again switches to its tab.
    app.perform(Command::Open(files[0].clone()));
    frame(&ctx, &mut app, Vec::new());
    assert_eq!((app.tabs.len(), app.active), (files.len(), 0));

    let themes = AppTheme::ALL;
    for step in 0..files.len() {
        app.perform(Command::SetTheme(themes[step % themes.len()]));
        frame(&ctx, &mut app, Vec::new());
        let mut events = click(Pos2::new(700.0, 420.0));
        events.push(key(Key::C, Modifiers::NONE));
        events.push(key(Key::ArrowRight, Modifiers::NONE));
        events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, 2.0),
            modifiers: Modifiers::COMMAND,
        });
        frame(&ctx, &mut app, events);
        frame(&ctx, &mut app, vec![key(Key::F, Modifiers::NONE)]);
        frame(&ctx, &mut app, vec![key(Key::Tab, Modifiers::COMMAND)]);
    }
    assert_eq!(app.active, 0, "Ctrl+Tab went round every tab");
    frame(&ctx, &mut app, vec![key(Key::Equals, Modifiers::COMMAND)]);
    assert!(app.settings.text_size > 13.0);
    frame(&ctx, &mut app, vec![key(Key::W, Modifiers::COMMAND)]);
    assert_eq!(app.tabs.len(), files.len() - 1);
    Ok(())
}

#[test]
fn overlay_export_and_saved_view_round_trip() -> TestResult {
    let dir = scratch("session")?;
    let data = dir.join("rc.raw");
    std::fs::copy(fixtures().join("rc_tran_binary.raw"), &data)?;
    let ctx = egui::Context::default();
    let mut app = LunarWaveApp::headless(Settings::default());
    app.perform(Command::Open(data.clone()));
    frame(&ctx, &mut app, Vec::new());

    // A second run of the same circuit, overlaid as a labelled run on the same axes.
    let other = dir.join("rc_slow.raw");
    std::fs::copy(fixtures().join("rc_tran_binary.raw"), &other)?;
    app.perform(Command::Overlay(other));
    frame(&ctx, &mut app, Vec::new());
    let doc = app.active_doc().ok_or("no tab")?;
    assert_eq!(doc.overlays().len(), 1);
    assert!(
        doc.dataset
            .plots
            .iter()
            .any(|p| p.corner.as_deref() == Some("rc_slow"))
    );
    assert!(doc.wf.effective_overlay_plots(&doc.dataset).len() > 1);

    for kind in [ExportKind::Svg, ExportKind::Png, ExportKind::Csv] {
        let out = dir.join(format!("view.{}", kind.extension()));
        app.perform(Command::ExportTo(kind, out.clone()));
        assert!(std::fs::metadata(&out)?.len() > 100, "{:?}", app.status);
    }

    // Change the view, close the tab (which saves it), and open the file again.
    let doc = app.active_doc_mut().ok_or("no tab")?;
    doc.wf.cursors_enabled = true;
    doc.wf.cursor_a = 2.0e-4;
    doc.wf.x_range = Some((1.0e-4, 6.0e-4));
    app.perform(Command::CloseTab(0));
    assert!(session_path(&data).exists());
    app.perform(Command::Open(data.clone()));
    frame(&ctx, &mut app, Vec::new());
    let doc = app.active_doc().ok_or("no tab")?;
    assert!(doc.wf.cursors_enabled);
    assert_eq!(doc.wf.x_range, Some((1.0e-4, 6.0e-4)));
    assert!((doc.wf.cursor_a - 2.0e-4).abs() < 1e-12);
    assert!(!doc.view_changed());

    // A view saved under one of the app's earlier names still opens.
    app.perform(Command::CloseTab(0));
    let saved = std::fs::read_to_string(session_path(&data))?;
    std::fs::remove_file(session_path(&data))?;
    for old in ["ferrosignal", "ferrowave"] {
        let file = dir.join(format!("rc.raw.{old}.json"));
        std::fs::write(
            &file,
            saved.replace("lunarwave-view", &format!("{old}-view")),
        )?;
        app.perform(Command::Open(data.clone()));
        frame(&ctx, &mut app, Vec::new());
        let doc = app.active_doc().ok_or("no tab")?;
        assert_eq!(doc.wf.x_range, Some((1.0e-4, 6.0e-4)));
        app.perform(Command::CloseTab(0));
        std::fs::remove_file(file)?;
        let _ = std::fs::remove_file(session_path(&data));
    }

    // A damaged saved view is reported and the file still opens with the default view.
    std::fs::write(session_path(&data), "{ not json")?;
    app.perform(Command::Open(data.clone()));
    frame(&ctx, &mut app, Vec::new());
    assert_eq!(app.tabs.len(), 1);
    assert!(app.status.as_ref().is_some_and(|s| s.error));

    // A damaged data file is refused with a message and no tab.
    let broken = dir.join("broken.raw");
    std::fs::write(&broken, b"Title: x\nPlotname: y\nNo. Variables: 99999999\n")?;
    app.perform(Command::Open(broken));
    frame(&ctx, &mut app, Vec::new());
    assert_eq!(app.tabs.len(), 1);
    assert!(app.status.as_ref().is_some_and(|s| s.error));
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

/// A text result file of a slow ramp with `points` samples.
fn ramp(points: usize) -> String {
    let mut text = format!(
        "Title: ramp\nDate: today\nPlotname: Transient Analysis\nFlags: real\n\
         No. Variables: 2\nNo. Points: {points}\nVariables:\n\t0\ttime\ttime\n\
         \t1\tv(out)\tvoltage\nValues:\n"
    );
    for i in 0..points {
        let t = i as f64 * 1.0e-6;
        let _ = write!(text, " {i}\t{t:e}\n\t{:e}\n\n", (t * 1.0e4).sin());
    }
    text
}

fn wait_for_reload(ctx: &egui::Context, app: &mut LunarWaveApp, path: &Path, text: &str) {
    // A file's time stamp can be coarse, so the length tells the rewrite apart.
    let _ = std::fs::write(path, text);
    app.watch_files();
    app.finish_loads(Duration::from_secs(5));
    frame(ctx, app, Vec::new());
}

#[test]
fn a_file_being_written_is_followed_without_losing_the_view() -> TestResult {
    let dir = scratch("follow")?;
    let data = dir.join("ramp.raw");
    std::fs::write(&data, ramp(40))?;
    let ctx = egui::Context::default();
    let mut app = headless();
    app.perform(Command::Open(data.clone()));
    frame(&ctx, &mut app, Vec::new());
    let doc = app.active_doc_mut().ok_or("no tab")?;
    doc.wf.cursors_enabled = true;
    doc.wf.cursor_a = 1.0e-5;
    doc.wf.x_range = Some((0.0, 3.0e-5));
    let first_revision = doc.revision;

    // The simulator adds samples: they are appended and the zoom and cursors stay.
    wait_for_reload(&ctx, &mut app, &data, &ramp(90));
    let doc = app.active_doc().ok_or("no tab")?;
    assert!(doc.revision > first_revision);
    assert_eq!(doc.dataset.plots.first().map(|p| p.point_count()), Some(90));
    assert_eq!(doc.wf.x_range, Some((0.0, 3.0e-5)));
    assert!(doc.wf.cursors_enabled && (doc.wf.cursor_a - 1.0e-5).abs() < 1e-15);

    // A half-written file keeps the last good data and says why.
    let cut = ramp(120);
    wait_for_reload(
        &ctx,
        &mut app,
        &data,
        cut.get(..cut.len() / 2).unwrap_or_default(),
    );
    let doc = app.active_doc().ok_or("no tab")?;
    assert_eq!(doc.dataset.plots.first().map(|p| p.point_count()), Some(90));

    // Then the finished file replaces it.
    wait_for_reload(&ctx, &mut app, &data, &ramp(120));
    let doc = app.active_doc().ok_or("no tab")?;
    assert_eq!(
        doc.dataset.plots.first().map(|p| p.point_count()),
        Some(120)
    );
    assert!(doc.reload_error.is_none());

    // Not following: a rewrite is left alone until Reload.
    app.perform(Command::ToggleFollow);
    wait_for_reload(&ctx, &mut app, &data, &ramp(150));
    assert_eq!(
        app.active_doc()
            .and_then(|d| d.dataset.plots.first())
            .map(|p| p.point_count()),
        Some(120)
    );
    app.perform(Command::Reload);
    app.finish_loads(Duration::from_secs(5));
    frame(&ctx, &mut app, Vec::new());
    assert_eq!(
        app.active_doc()
            .and_then(|d| d.dataset.plots.first())
            .map(|p| p.point_count()),
        Some(150)
    );
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
