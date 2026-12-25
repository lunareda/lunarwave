// SPDX-License-Identifier: GPL-3.0-or-later
//! `cargo xtask ui-components`: the viewer widget draws with the host's colours
//! (`WaveChrome` and the plot theme) and its own small controls, not with raw egui windows,
//! areas or colours.
//!
//! Allowed without a marker: `menus/chrome.rs` (the default chrome colours), `menus/controls.rs`
//! (the widget's own buttons, menus and select) and `paint/mod.rs` (the plot painter, whose colours
//! come from the plot and trace palettes). Anywhere else a line may carry `ui-components: allow` with
//! a short reason. Test modules (everything after `#[cfg(test)]`) are skipped.

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

const ROOT: &str = "crates/ferrosignal-egui/src";
const ALLOW_MARKER: &str = "ui-components: allow";
const ALLOWED_PREFIXES: &[&str] = &["menus/chrome.rs", "menus/controls.rs", "paint/mod.rs"];
const RAW_PATTERNS: &[&str] = &[
    "Window::new(",
    "Area::new(",
    "Color32::from_rgb(",
    "Color32::from_rgba_unmultiplied(",
    "Color32::from_rgba_premultiplied(",
    "Color32::from_gray(",
    "Color32::WHITE",
    "Color32::BLACK",
    "Color32::RED",
    "Color32::GREEN",
    "Color32::BLUE",
    "Color32::YELLOW",
    "Color32::GRAY",
    "Color32::LIGHT_GRAY",
    "Color32::DARK_GRAY",
];

/// One raw window, area or colour found outside the allowed places.
#[derive(Debug, PartialEq, Eq)]
pub struct Finding {
    pub path: String,
    pub line: usize,
    pub pattern: &'static str,
}

pub fn run_ui_guard() -> ExitCode {
    let mut files = Vec::new();
    collect_rs(Path::new(ROOT), &mut files);
    files.sort();
    let mut findings = Vec::new();
    for file in &files {
        let Ok(text) = fs::read_to_string(file) else {
            eprintln!("cannot read {}", file.display());
            return ExitCode::FAILURE;
        };
        let rel = file
            .strip_prefix(ROOT)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        findings.extend(scan(&rel, &text));
    }
    if findings.is_empty() {
        println!(
            "ui-components: {} files checked, no raw windows or colours",
            files.len()
        );
        return ExitCode::SUCCESS;
    }
    for f in &findings {
        eprintln!("{ROOT}/{}:{}: raw `{}`", f.path, f.line, f.pattern);
    }
    eprintln!(
        "ui-components: {} finding(s). Use a component or a theme token, or add `// {ALLOW_MARKER}: <reason>`.",
        findings.len()
    );
    ExitCode::FAILURE
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Scan one file's text. `rel` is the path below `crates/ferrosignal-egui/src`, with `/`.
pub fn scan(rel: &str, text: &str) -> Vec<Finding> {
    if ALLOWED_PREFIXES.iter().any(|p| rel.starts_with(p)) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut previous_allows = false;
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("#[cfg(test)]") {
            break;
        }
        let allowed = previous_allows || line.contains(ALLOW_MARKER);
        previous_allows = trimmed.starts_with("//") && line.contains(ALLOW_MARKER);
        if allowed || trimmed.starts_with("//") {
            continue;
        }
        for pattern in RAW_PATTERNS {
            if line.contains(pattern) {
                out.push(Finding {
                    path: rel.to_owned(),
                    line: idx + 1,
                    pattern,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_widgets_are_found_outside_components_unless_marked() {
        let text = "let w = egui::Window::new(\"x\");\nlet c = Color32::WHITE; // ui-components: allow: text measure\n// ui-components: allow: floating card\nlet a = Area::new(id);\n#[cfg(test)]\nlet t = Color32::BLACK;\n";
        let found = scan("menus/mod.rs", text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line, 1);
        assert_eq!(found[0].pattern, "Window::new(");
        assert!(scan("menus/controls.rs", text).is_empty());
        assert!(scan("paint/mod.rs", text).is_empty());
        assert_eq!(scan("paint/lanes.rs", text).len(), 1);
    }
}
