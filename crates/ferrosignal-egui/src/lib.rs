// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive egui waveform viewer widget, part of FerroSignal.
//!
//! The widget holds the viewer state and draws the plot, its cursors, notes, context menus,
//! overview strip and analysis tabs. A host application draws the panel around it and passes in
//! the dataset, the plot and chrome colours ([`WaveChrome`]) and a place to record
//! control ids ([`ControlSink`]). It depends only on egui and `ferrosignal`.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod analysis;
pub mod interact;
pub mod menus;
pub mod paint;
pub mod spec;
pub mod state;

pub use menus::chrome::{ControlSink, Placement, WaveChrome};
pub use menus::toolbar::{ToolbarOptions, WaveEvent};
pub use state::options::{BodeDisplayMode, WaveformSideTab, WaveformThemeChoice};
pub use state::saved_view::WaveformView;
pub use state::{WaveformPaneConfig, WaveformTraceConfig, WaveformUiState};
