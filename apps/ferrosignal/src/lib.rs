// SPDX-License-Identifier: GPL-3.0-or-later
//! FerroSignal, the standalone waveform viewer: a window around the `ferrosignal-egui` widget
//! that opens result files as tabs, follows them as a simulator rewrites them, keeps each
//! file's view beside it, and draws plots from the command line.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod app;
pub mod brand;
pub mod cli;
pub mod document;
pub mod formats;
pub mod loader;
pub mod menu;
pub mod render;
pub mod session;
pub mod settings;
pub mod viewer;

pub use app::{Command, FerroSignalApp};

/// The legal notices GPLv3 section 5(d) asks a program to show, for `--version` and the About
/// window.
pub const LEGAL_NOTICE: &str = "\
Copyright (C) 2026 FerroMicro Contributors
License GPL-3.0-or-later: GNU GPL version 3 or later <https://www.gnu.org/licenses/gpl.html>.
This is free software: you are free to change and redistribute it.
There is NO WARRANTY, to the extent permitted by law.
Waveforms and measurements can contain errors: check them before you rely on them.
Source: https://github.com/ferromicro/ferrosignal";
