// SPDX-License-Identifier: GPL-3.0-or-later
//! `cargo xtask headers`: every Rust file starts with the licence line, and every library crate
//! root denies the calls that can crash (`unwrap`, `expect`, `panic!` and the rest).
use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

const SPDX: &str = "// SPDX-License-Identifier: GPL-3.0-or-later";
const CRASH_LINTS: &[&str] = &[
    "clippy::unwrap_used",
    "clippy::expect_used",
    "clippy::panic",
    "clippy::unimplemented",
    "clippy::todo",
    "clippy::unreachable",
];

pub fn run_headers() -> ExitCode {
    let mut files = Vec::new();
    for dir in ["crates", "apps", "xtask"] {
        collect_rs(Path::new(dir), &mut files);
    }
    files.sort();
    let mut bad = 0_usize;
    for file in &files {
        let Ok(text) = fs::read_to_string(file) else {
            eprintln!("cannot read {}", file.display());
            return ExitCode::FAILURE;
        };
        if !text.starts_with(SPDX) {
            eprintln!("{}: first line is not `{SPDX}`", file.display());
            bad += 1;
        }
        let is_crate_root = file.ends_with("src/lib.rs")
            || (file.ends_with("src/main.rs") && !file.starts_with("xtask"));
        if is_crate_root {
            for lint in missing_crash_lints(&text) {
                eprintln!("{}: crate root does not deny `{lint}`", file.display());
                bad += 1;
            }
        }
    }
    if bad == 0 {
        println!("headers: {} files checked", files.len());
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The crash lints a crate root does not deny.
fn missing_crash_lints(text: &str) -> Vec<&'static str> {
    let Some(start) = text.find("#![deny(") else {
        return CRASH_LINTS.to_vec();
    };
    let block = text
        .get(start..)
        .and_then(|t| t.split(")]").next())
        .unwrap_or("");
    CRASH_LINTS
        .iter()
        .copied()
        .filter(|lint| !block.contains(lint))
        .collect()
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name != "target" {
                collect_rs(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crate_root_must_deny_every_crash_lint() {
        let full = "#![deny(\n    clippy::unwrap_used,\n    clippy::expect_used,\n    clippy::panic,\n    clippy::unimplemented,\n    clippy::todo,\n    clippy::unreachable\n)]\n";
        assert!(missing_crash_lints(full).is_empty());
        let partial = "#![deny(clippy::unwrap_used)]\nfn f() { clippy::panic; }\n";
        assert_eq!(missing_crash_lints(partial).len(), 5);
        assert_eq!(missing_crash_lints("").len(), CRASH_LINTS.len());
    }
}
