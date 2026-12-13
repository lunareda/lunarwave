// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive egui waveform viewer widget, part of FerroWave.
//!
//! The widget holds the viewer state and draws the plot, its cursors, notes, context menus,
//! overview strip and analysis tabs. A host application draws the panel around it and passes in
//! the dataset, the plot and chrome colours ([`chrome::WaveChrome`]) and a place to record
//! control ids ([`chrome::ControlSink`]). It depends only on egui and `ferrowave`.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod analysis;
pub mod chrome;
pub mod controls;
pub mod dialog_state;
pub mod drawer_analysis;
pub mod export_csv;
pub mod extras;
pub mod interact;
pub mod interact_extras;
pub mod keys;
pub mod menus;
pub mod menus_extras;
pub mod options;
pub mod overview;
pub mod paint;
pub mod paint_extras;
pub mod phone_state;
pub mod spec;
pub mod spec_extras;
pub mod state;
pub mod text;
pub mod view;

pub use chrome::{ControlSink, Placement, WaveChrome};
pub use options::{BodeDisplayMode, WaveformSideTab, WaveformThemeChoice};
pub use state::{WaveformPaneConfig, WaveformTraceConfig, WaveformUiState};
pub use view::WaveformView;
