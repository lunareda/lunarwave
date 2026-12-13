// SPDX-License-Identifier: GPL-3.0-or-later
//! Workspace maintenance tasks: `cargo xtask layers`, `brand-check`, `ui-components` and
//! `headers`.
use std::{fs, process::ExitCode};

mod brand;
mod brand_git;
mod headers;
mod ui_guard;

/// The library crates, in order: a crate may depend only on crates listed before it.
const CRATES: &[&str] = &["ferrowave", "ferrowave-raw", "ferrowave-egui"];
/// UI crates that the libraries may not use.
const UI_DEPS: &[&str] = &["egui", "eframe", "winit", "wgpu", "rfd"];
/// Library crates allowed to use egui (and only egui).
const EGUI_WIDGETS: &[&str] = &["ferrowave-egui"];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("layers") => layers(),
        Some("brand-check") => brand::run_brand_check(args.get(1..).unwrap_or(&[])),
        Some("ui-components") => ui_guard::run_ui_guard(),
        Some("headers") => headers::run_headers(),
        _ => {
            eprintln!("usage: cargo xtask <layers|brand-check|ui-components|headers> [options]");
            ExitCode::FAILURE
        }
    }
}

fn layers() -> ExitCode {
    let mut bad = false;
    if let Ok(entries) = fs::read_dir("crates") {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !CRATES.contains(&name.as_str()) {
                eprintln!("layer rules: crates/{name} is not in the crate list in xtask");
                bad = true;
            }
        }
    }
    for (own, dir) in CRATES.iter().enumerate() {
        let Ok(text) = fs::read_to_string(format!("crates/{dir}/Cargo.toml")) else {
            eprintln!("cannot read crates/{dir}/Cargo.toml");
            bad = true;
            continue;
        };
        let mut in_deps = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                in_deps = trimmed.contains("dependencies");
                continue;
            }
            if !in_deps {
                continue;
            }
            let name = trimmed.split(['=', '.']).next().unwrap_or("").trim();
            if let Some(other) = CRATES.iter().position(|c| *c == name) {
                if other >= own {
                    eprintln!("layer violation: {dir} depends on {name}, listed after it");
                    bad = true;
                }
            } else if name.starts_with("ferroschem") {
                eprintln!("layer violation: {dir} depends on FerroSchem crate {name}");
                bad = true;
            }
            let egui_widget = EGUI_WIDGETS.contains(dir) && name == "egui";
            if UI_DEPS.contains(&name) && !egui_widget {
                eprintln!("layer violation: {dir} depends on UI crate {name}");
                bad = true;
            }
        }
    }
    if bad {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
