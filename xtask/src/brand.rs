// SPDX-License-Identifier: GPL-3.0-or-later
//! Commercial EDA/CAD trademark & brand name check (`cargo xtask brand-check`).
//!
//! Scans tracked source, documentation, and planning files using a hashed denylist
//! so no closed-source/commercial EDA/CAD trademarks appear anywhere in FerroSignal.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

const SCAN_DIRS: &[&str] = &[
    "crates", "apps", "xtask", "plan", "docs", "python", "scripts", "books", ".cargo", ".github",
    ".vscode",
];

const SKIP_DIR_NAMES: &[&str] = &[
    ".git",
    "target",
    "dist",
    "pkg",
    "reference",
    "memory_bank",
    "node_modules",
    "__pycache__",
];

const BINARY_EXTENSIONS: &[&str] = &[
    "wasm", "png", "ico", "raw", "osdi", "jpg", "jpeg", "gif", "pdf", "zip", "gz", "tar", "epub",
    "ttf", "otf", "woff", "woff2", "pyc",
];

/// 64-bit FNV-1a hashes of lowercase commercial/closed-source EDA/CAD product names.
const FORBIDDEN_BRAND_HASHES: &[u64] = &[
    0x6f29_b900_0e3a_2bda,
    0x1af5_5d8d_c7b9_9965,
    0xe4d1_7287_1a32_2a54,
    0xd9fc_4b15_1dfd_34bc,
    0xe045_62cd_da14_3bf7,
    0x0dd4_d4c8_1490_3dd9,
    0xa94e_1472_a4a8_8938,
    0x9839_5059_1c89_5983,
    0x6e9d_a608_6602_a633,
    0x7c15_4bb2_e0a6_7569,
    0x00b6_8308_1a22_0beb,
    0xe410_1c5f_3382_41f3,
    0x6bb0_6a51_0ed0_1f5d,
    0x5594_16e9_c3ad_ef7f,
    0xf2be_b047_b2da_f2e1,
    0x1dd4_af9e_2589_cf9b,
    0xbde2_ba61_4a96_4b34,
    0x52bf_4c8a_87c5_5d47,
    0x3018_eb24_1691_9e21,
    0x7b92_3f27_7ed8_1996,
    0x8934_490d_52d6_fc90,
    0xa89c_7762_4881_5854,
    0xd1e6_beae_9748_c1c1,
    0x1a8b_d510_ea87_ebbd,
    0x8488_d23b_fd8f_062a,
    0xb153_6cb4_be08_4d51,
    0xa6b4_4f54_51f9_3158,
    0xff87_2560_a7ed_1244,
    0x18fe_29f5_be23_9b3f,
    0x31cb_7cc8_294e_8f1e,
    0xed46_eacd_6826_4443,
    0x02e7_d6cc_5b8d_6e39,
    0x481d_747c_84d9_072c,
    0x8c73_5c72_d6e7_e616,
    0x6466_39b4_32be_c04e,
    0x7aa0_305b_db91_f8ac,
    0x3443_b04d_f7e2_8897,
    0x3ebd_317f_ff9c_57eb,
    0xf29e_5910_1fa4_d04f,
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct BrandHit {
    path: String,
    line: usize,
    matched: String,
}

/// Entry point for `cargo xtask brand-check`.
pub fn run_brand_check(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("--message") => return crate::brand_git::check_message_file(args.get(1)),
        Some("--commits") => return crate::brand_git::check_commits(args.get(1)),
        Some(other) => {
            eprintln!(
                "brand-check: unknown option `{other}` (use --message <file> or --commits <range>)"
            );
            return ExitCode::FAILURE;
        }
        None => {}
    }
    let mut hits = Vec::new();
    let mut io_errors = Vec::new();

    // Every file at the top: README, AGENTS.md, CLAUDE.md, NOTICE and the rest.
    match fs::read_dir(".") {
        Ok(entries) => {
            let mut files: Vec<_> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect();
            files.sort();
            for path in files {
                scan_file(&path, &mut hits, &mut io_errors);
            }
        }
        Err(e) => io_errors.push(format!("cannot read the workspace root: {e}")),
    }

    for dir in SCAN_DIRS {
        let path = Path::new(dir);
        if path.is_dir() {
            scan_dir(path, &mut hits, &mut io_errors);
        }
    }

    for err in &io_errors {
        eprintln!("brand-check error: {err}");
    }
    for hit in &hits {
        eprintln!(
            "{}:{}: matched restricted commercial brand term `{}`",
            hit.path, hit.line, hit.matched
        );
    }

    if !io_errors.is_empty() || !hits.is_empty() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn scan_dir(dir: &Path, hits: &mut Vec<BrandHit>, io_errors: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        io_errors.push(format!("cannot read directory {}", dir.display()));
        return;
    };

    let mut paths: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();

    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if !SKIP_DIR_NAMES.contains(&name) {
                scan_dir(&path, hits, io_errors);
            }
        } else if path.is_file() {
            scan_file(&path, hits, io_errors);
        }
    }
}

fn scan_file(path: &Path, hits: &mut Vec<BrandHit>, io_errors: &mut Vec<String>) {
    let normalized = path.to_string_lossy().replace('\\', "/");

    if let Some(ext) = path.extension().and_then(|e| e.to_str())
        && BINARY_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
    {
        return;
    }

    let Ok(bytes) = fs::read(path) else {
        io_errors.push(format!("cannot read file {}", path.display()));
        return;
    };

    let Ok(text) = std::str::from_utf8(&bytes) else {
        return;
    };

    for (line, matched) in find_in_text(text) {
        hits.push(BrandHit {
            path: normalized.clone(),
            line,
            matched,
        });
    }
}

/// Lines that carry this marker are skipped: a file format key that xschem
/// itself defines may happen to be a product name, and must stay as it is.
pub(crate) const ALLOW_MARKER: &str = "brand-check: allow";

/// Every line of `text` (counted from 1) that names a restricted brand, with
/// the word found.
pub(crate) fn find_in_text(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.contains(ALLOW_MARKER))
        .filter_map(|(idx, line)| {
            find_forbidden_word_in_line(line, FORBIDDEN_BRAND_HASHES)
                .map(|word| (idx + 1, word.to_owned()))
        })
        .collect()
}

/// Compute the 64-bit FNV-1a hash of an ASCII-lowercased word.
#[must_use]
fn fnv1a_64_ascii_lower(word: &str) -> u64 {
    const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

    let mut hash = FNV_OFFSET_BASIS;
    for byte in word.bytes() {
        hash ^= u64::from(byte.to_ascii_lowercase());
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Return the first word in `line` (bounded by non-ASCII-alphanumeric chars) whose
/// ASCII-lowercased 64-bit FNV-1a hash is present in `hashes`.
fn find_forbidden_word_in_line<'a>(line: &'a str, hashes: &[u64]) -> Option<&'a str> {
    line.split(|ch: char| !ch.is_ascii_alphanumeric())
        .find(|&word| !word.is_empty() && hashes.contains(&fnv1a_64_ascii_lower(word)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{FORBIDDEN_BRAND_HASHES, find_forbidden_word_in_line, fnv1a_64_ascii_lower};

    #[test]
    fn catches_case_insensitive_whole_word_hashes_without_substring_false_positives() {
        let synthetic = [fnv1a_64_ascii_lower("examplevendor")];

        assert_eq!(
            find_forbidden_word_in_line("Uses ExampleVendor-style blocks", &synthetic),
            Some("ExampleVendor")
        );
        assert_eq!(
            find_forbidden_word_in_line("(KiCad, EXAMPLEVENDOR, EDIF)", &synthetic),
            Some("EXAMPLEVENDOR")
        );
        assert_eq!(
            find_forbidden_word_in_line("Allows myexamplevendorx substring", &synthetic),
            None
        );
    }

    #[test]
    fn allows_clean_open_source_and_engineering_terms() {
        assert_eq!(
            find_forbidden_word_in_line(
                "ngspice, xschem, Magic, KLayout, Netgen, OpenVAF, OSDI",
                FORBIDDEN_BRAND_HASHES,
            ),
            None
        );
        assert_eq!(
            find_forbidden_word_in_line(
                "SPICE B-source and XSPICE code models in KiCad/EDIF",
                FORBIDDEN_BRAND_HASHES,
            ),
            None
        );
    }

    #[test]
    fn forbidden_brand_hashes_are_unique_and_nonzero() {
        let mut unique = BTreeSet::new();
        for &hash in FORBIDDEN_BRAND_HASHES {
            assert_ne!(hash, 0);
            assert!(unique.insert(hash), "duplicate brand hash {hash:#018x}");
        }
    }
}
