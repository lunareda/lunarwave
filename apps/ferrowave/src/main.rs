// SPDX-License-Identifier: GPL-3.0-or-later
//! The `ferrowave` program.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use std::process::ExitCode;

use ferrowave_app::cli::{Cli, USAGE, parse};
use ferrowave_app::render::{describe, run_render};
use ferrowave_app::{FerroWaveApp, LEGAL_NOTICE};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match parse(&args) {
        Ok(cli) => cli,
        Err(e) => {
            eprintln!("ferrowave: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match cli {
        Cli::Help => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Cli::Version => {
            println!("ferrowave {}\n{LEGAL_NOTICE}", env!("CARGO_PKG_VERSION"));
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
        Cli::Open(files) => run_window(files),
    }
}

fn fail(message: &str) -> ExitCode {
    eprintln!("ferrowave: {message}");
    ExitCode::FAILURE
}

fn run_window(files: Vec<std::path::PathBuf>) -> ExitCode {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("FerroWave")
            .with_app_id("ferrowave")
            .with_inner_size([1200.0, 780.0])
            .with_min_inner_size([480.0, 320.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    let result = eframe::run_native(
        "FerroWave",
        options,
        Box::new(move |cc| Ok(Box::new(FerroWaveApp::new(cc, files)))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&format!("cannot open a window: {e}")),
    }
}
