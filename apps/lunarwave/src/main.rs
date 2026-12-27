// SPDX-License-Identifier: GPL-3.0-or-later
//! The `lunarwave` program.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use std::process::ExitCode;

use lunarwave_app::cli::{Cli, USAGE, parse};
use lunarwave_app::render::{describe, run_render};
use lunarwave_app::{LEGAL_NOTICE, LunarWaveApp};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match parse(&args) {
        Ok(cli) => cli,
        Err(e) => {
            eprintln!("lunarwave: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match cli {
        Cli::Help => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Cli::Version => {
            println!("lunarwave {}\n{LEGAL_NOTICE}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Cli::Info(path) => match describe(&path) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        Cli::Render(req) => match run_render(&req) {
            Ok(out) => {
                println!("Wrote {}", out.display());
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        // A mistyped command would otherwise open a window.
        Cli::Open(files) => match files.iter().find(|file| !file.exists()) {
            Some(name) => fail(&format!(
                "`{}` is no file and no command; see lunarwave --help",
                name.display()
            )),
            None => run_window(files),
        },
    }
}

fn fail(message: &str) -> ExitCode {
    eprintln!("lunarwave: {message}");
    ExitCode::FAILURE
}

/// The LunarWave mark for the window and the task bar, drawn from the LunarEDA brand SVG.
/// `None` (the system's default icon) if it cannot be decoded.
fn window_icon() -> Option<egui::IconData> {
    #[cfg(target_os = "macos")]
    const PNG: &[u8] = include_bytes!("../assets/icon-macos-256.png");
    #[cfg(not(target_os = "macos"))]
    const PNG: &[u8] = include_bytes!("../assets/icon-256.png");
    eframe::icon_data::from_png_bytes(PNG).ok()
}

fn run_window(files: Vec<std::path::PathBuf>) -> ExitCode {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("LunarWave")
        .with_app_id("lunarwave")
        .with_inner_size([1200.0, 780.0])
        .with_min_inner_size([480.0, 320.0])
        .with_drag_and_drop(true);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native(
        "LunarWave",
        options,
        Box::new(move |cc| Ok(Box::new(LunarWaveApp::new(cc, files)))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&format!("cannot open a window: {e}")),
    }
}
