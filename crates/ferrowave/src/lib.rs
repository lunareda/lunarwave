// SPDX-License-Identifier: GPL-3.0-or-later
//! Format-agnostic EDA waveform dataset, engineering measurements, plot layout,
//! and pure-Rust offscreen SVG/PNG renderer: the core of FerroWave.
//!
//! This crate has **no UI dependencies** and no dependency on another FerroWave crate, so
//! readers, the viewer widget, the app and FerroSchem can all build on it.
//!
//! ### Module Layout
//! - [`model`] — [`WaveformDataset`], [`Plot`], [`Signal`], [`SignalData`], [`Complex64`],
//!   [`SignalKind`], and [`ScaleMode`].
//! - [`units`] — Engineering SI prefix formatting ([`format_si`]) and linear / log10 axis ticks.
//! - [`measure`] — Non-uniform trapezoidal [`compute_stats`], [`value_at_x`], [`find_crossings`],
//!   [`analyze_bode`], and dual-cursor evaluation ([`evaluate_cursors`]).
//! - [`expr`] — Safe bounded trace-math expression evaluator (`v(a)-v(b)`, `db()`, `ph()`, `d()`, `integ()`).
//! - [`spec`] — Declarative [`PlotSpec`], [`PaneSpec`], [`TraceSpec`], [`PlotTheme`], and screen geometry types.
//! - [`layout`] — Renderer-agnostic [`PlotLayout`] builder, dual-axis Bode overlay, and min-max decimation.
//! - [`render`] — Pure-Rust offscreen [`render_plot_svg`] and [`render_plot_png`] (`tiny-skia`).
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use thiserror::Error;

pub mod digital;
pub mod expr;
mod expr_eval;
pub mod layout;
mod layout_extra;
mod layout_notes;
mod layout_project;
pub mod live;
pub mod measure;
pub mod model;
pub mod notes;
pub mod render;
mod render_extra;
pub mod spec;
pub mod spectrum;
pub mod stroke_text;
pub mod sweep;
pub mod timing;
pub mod units;

pub use digital::{DigitalChange, DigitalTrace, LogicWord, Radix, format_word};
pub use expr::{eval_expression, resolve_trace_signal};
pub use layout::{
    LaneLevel, LayoutCursor, LayoutLane, LayoutLaneSegment, LayoutNote, LayoutOwnX, LayoutPane,
    LayoutPolyline, LayoutRightAxis, LayoutTick, LayoutYCursor, PlotLayout,
    build_layout_with_extra, build_multi_plot_layout, build_plot_layout, clean_plot_title,
};
pub use layout_extra::{nearest_polyline, pane_value_at};
pub use live::append_samples;
pub use measure::{
    BodeSummary, CursorReadout, EdgeKind, ScalarStats, TraceCursorDelta, analyze_bode,
    compute_stats, evaluate_cursors, evaluate_multi_plot_cursors, find_crossings, value_at_x,
};
pub use model::{
    Complex64, DigitalLevel, MAX_PLOTS_PER_DATASET, MAX_POINTS_PER_SIGNAL, MAX_SIGNALS_PER_PLOT,
    Plot, ScaleMode, Signal, SignalData, SignalKind, WaveformDataset,
};
pub use notes::{NoteAnchor, PlotNote, note_at};
pub use render::{render_multi_plot_png, render_multi_plot_svg, render_plot_png, render_plot_svg};
pub use spec::{
    LineStyle, MAX_PLOT_DIM, MIN_PLOT_DIM, NoteSpec, PaneMode, PaneSpec, PlotColor, PlotPoint,
    PlotRect, PlotSpec, PlotTheme, ThemePalette, TraceProjection, TraceSpec, YAxisSide,
    YCursorSpec,
};
pub use spectrum::{Harmonic, Spectrum, SpectrumWindow, compute_spectrum};
pub use sweep::{FamilyMember, SweepFamily, SweepValue, parse_sweep_label, sweep_family};
pub use timing::{
    MeasureKind, MeasureParams, MeasureUnit, measure, nearest_sample, next_crossing, next_extremum,
    step_sample, window_samples,
};
pub use units::{
    AxisTick, AxisTickSet, MAX_MINOR_TICKS, MAX_TICKS, compute_linear_ticks,
    compute_linear_ticks_with_step, compute_log10_ticks, compute_log10_ticks_with_minor, format_si,
};

/// Errors produced while validating datasets, computing plot layouts, or rendering waveforms.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum WaveformError {
    #[error("waveform dataset has no plots")]
    EmptyDataset,
    #[error("plot not found")]
    PlotNotFound,
    #[error("signal not found: {0}")]
    SignalNotFound(String),
    #[error("invalid render dimensions {width}x{height} (must be 64..={max})")]
    InvalidDimensions { width: u32, height: u32, max: u32 },
    #[error("waveform limit exceeded: {0}")]
    LimitExceeded(&'static str),
    #[error("signal `{signal}` length {actual} does not match plot point count {expected}")]
    InconsistentLength {
        signal: String,
        expected: usize,
        actual: usize,
    },
    #[error("plot X axis contains non-finite values")]
    NonFiniteAxis,
    #[error("invalid or empty axis range")]
    InvalidRange,
    #[error("invalid trace expression: {0}")]
    InvalidExpression(String),
    #[error("PNG encoding failed: {0}")]
    EncodeFailed(String),
}
