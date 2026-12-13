// SPDX-License-Identifier: GPL-3.0-or-later
//! `cargo xtask brand-check --message <file>` and `--commits <range>`: the same
//! brand check over a commit message about to be used, and over the messages
//! and added lines of commits already made.

use std::fs;
use std::process::{Command, ExitCode};

use crate::brand::find_in_text;

/// Check a commit message before it is used, such as `.git/COMMIT_EDITMSG`.
pub fn check_message_file(path: Option<&String>) -> ExitCode {
    let Some(path) = path else {
        eprintln!("usage: cargo xtask brand-check --message <file>");
        return ExitCode::FAILURE;
    };
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("brand-check: cannot read {path}: {e}");
            return ExitCode::FAILURE;
        }
    };
    report(
        find_in_text(&text)
            .into_iter()
            .map(|(line, word)| format!("{path}:{line}: commit message names `{word}`"))
            .collect(),
    )
}

/// Check every commit in `range` (for example `origin/main..HEAD`): its
/// message and each line it adds.
pub fn check_commits(range: Option<&String>) -> ExitCode {
    let Some(range) = range else {
        eprintln!("usage: cargo xtask brand-check --commits <range>");
        return ExitCode::FAILURE;
    };
    let commits = match git(&["rev-list", "--reverse", range]) {
        Ok(out) => out,
        Err(e) => {
            eprintln!("brand-check: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut hits = Vec::new();
    for commit in commits.lines().filter(|c| !c.is_empty()) {
        let short = commit.get(..10).unwrap_or(commit);
        match git(&["log", "-1", "--format=%B", commit]) {
            Ok(message) => hits.extend(
                find_in_text(&message)
                    .into_iter()
                    .map(|(line, word)| format!("{short} message:{line}: names `{word}`")),
            ),
            Err(e) => hits.push(format!("{short}: {e}")),
        }
        match git(&["show", "--format=", "--unified=0", "--no-color", commit]) {
            Ok(diff) => hits.extend(added_line_hits(short, &diff, find_in_text)),
            Err(e) => hits.push(format!("{short}: {e}")),
        }
    }
    report(hits)
}

/// Hits among the lines a diff adds, named by file.
fn added_line_hits(
    short: &str,
    diff: &str,
    find: impl Fn(&str) -> Vec<(usize, String)>,
) -> Vec<String> {
    let mut file = String::new();
    let mut hits = Vec::new();
    for line in diff.lines() {
        if let Some(path) = line.strip_prefix("+++ ") {
            file = path.strip_prefix("b/").unwrap_or(path).to_owned();
        } else if let Some(added) = line.strip_prefix('+')
            && !is_skipped(&file)
        {
            for (_, word) in find(added) {
                hits.push(format!("{short} {file}: adds a line naming `{word}`"));
            }
        }
    }
    hits
}

/// Files the working-tree check leaves out too.
fn is_skipped(file: &str) -> bool {
    file.starts_with("reference/") || file.contains("__pycache__/") || file == "/dev/null"
}

fn git(args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn report(hits: Vec<String>) -> ExitCode {
    for hit in &hits {
        eprintln!("{hit}");
    }
    if hits.is_empty() {
        ExitCode::SUCCESS
    } else {
        eprintln!("brand-check: {} hit(s)", hits.len());
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::added_line_hits;

    /// A made-up vendor, so that this file names no real one.
    fn find(text: &str) -> Vec<(usize, String)> {
        text.contains("Acmesim")
            .then(|| (1, "Acmesim".to_owned()))
            .into_iter()
            .collect()
    }

    #[test]
    fn only_added_lines_of_checked_files_count() {
        let diff = "+++ b/docs/a.md\n-old Acmesim line\n+new Acmesim line\n+++ b/reference/x.tcl\n+Acmesim\n";
        assert_eq!(
            added_line_hits("abc", diff, find),
            ["abc docs/a.md: adds a line naming `Acmesim`"]
        );
    }
}
