// SPDX-License-Identifier: GPL-3.0-or-later
//! Viewer state added in phase 8: cursor snapping, saved measurements, notes
//! on the plot, the spectrum view and the previous run kept as a reference.

pub mod drawer;
pub mod export_csv;
pub mod op_table;
pub mod readouts;
pub mod side_panel;
pub mod signals;

use ferrosignal::{
    DigitalLevel, EdgeKind, MeasureKind, MeasureParams, MeasureUnit, Plot, SignalData, Spectrum,
    SpectrumWindow, WaveformDataset, compute_spectrum, measure, nearest_sample, next_crossing,
    next_extremum, resolve_trace_signal,
};
use serde::{Deserialize, Serialize};

/// Where a dragged or nudged cursor lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorSnap {
    #[default]
    Free,
    Sample,
    Peak,
    Valley,
    Rising,
    Falling,
}

impl CursorSnap {
    #[must_use]
    pub const fn all() -> [Self; 6] {
        [
            Self::Free,
            Self::Sample,
            Self::Peak,
            Self::Valley,
            Self::Rising,
            Self::Falling,
        ]
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Sample => "Nearest sample",
            Self::Peak => "Next peak",
            Self::Valley => "Next valley",
            Self::Rising => "Next rising crossing",
            Self::Falling => "Next falling crossing",
        }
    }
}

/// Which cursor the arrow keys move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveCursor {
    #[default]
    A,
    B,
}

/// One saved measurement row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasureRow {
    pub kind: MeasureKind,
    pub trace: String,
    #[serde(default)]
    pub reference: Option<String>,
    /// Between the cursors instead of over the whole run.
    #[serde(default)]
    pub use_cursors: bool,
    #[serde(default)]
    pub params: MeasureParams,
}

impl MeasureRow {
    #[must_use]
    pub fn new(kind: MeasureKind, trace: impl Into<String>) -> Self {
        Self {
            kind,
            trace: trace.into(),
            reference: None,
            use_cursors: false,
            params: MeasureParams::default(),
        }
    }
}

/// One computed value of a row: one per corner when overlays are on.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasureValue {
    pub corner: Option<String>,
    pub value: Option<f64>,
    pub unit: String,
}

pub use ferrosignal::{NoteAnchor, PlotNote};

/// What the spectrum view analyses.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SpectrumSettings {
    pub trace: Option<String>,
    #[serde(default)]
    pub window: SpectrumWindow,
    #[serde(default)]
    pub use_cursors: bool,
}

/// Inputs the cached results were computed from.
type ResultsKey = (u64, u64, Vec<usize>, Option<(u64, u64)>);

/// Phase 8 viewer state, one per waveform viewer.
#[derive(Debug, Clone, Default)]
pub struct WaveformAnalysis {
    pub snap: CursorSnap,
    /// Level for crossing snaps, as typed (SI suffixes allowed).
    pub snap_level: String,
    pub active_cursor: ActiveCursor,
    pub measurements: Vec<MeasureRow>,
    /// Bumped whenever `measurements` changes, so results recompute.
    pub rows_generation: u64,
    pub draft: Option<MeasureRow>,
    results: Vec<Vec<MeasureValue>>,
    results_key: Option<ResultsKey>,
    pub notes: Vec<PlotNote>,
    pub note_draft: String,
    pub note_on_trace: bool,
    /// The next click on a pane places `note_draft` there.
    pub placing_note: bool,
    pub spectrum: SpectrumSettings,
    spectrum_cache: Option<(ResultsKey, SpectrumSettings, Option<Spectrum>)>,
    /// Keep the previous run's active plot as a faint reference.
    pub keep_reference: bool,
    pub reference: Option<Plot>,
    /// The newest run, kept so it can become the reference after a rerun.
    latest: Option<Plot>,
    pub show_overview: bool,
    /// The design's saved view was put back (or there was none).
    pub view_restored: bool,
}

/// `expr` in `plot` as one curve (X, Y, unit), the way its pane draws it: a complex (AC) trace is
/// its magnitude in dB.
#[must_use]
pub fn real_trace(plot: &Plot, expr: &str) -> Option<(Vec<f64>, Vec<f64>, String)> {
    let xs = plot.x_values()?;
    let sig = resolve_trace_signal(plot, expr).ok()?;
    match sig.data {
        SignalData::Real(ys) => Some((xs, ys, sig.unit)),
        SignalData::Digital(levels) => {
            let ys = levels
                .iter()
                .map(|l| match l {
                    DigitalLevel::High => 1.0,
                    DigitalLevel::Low => 0.0,
                    DigitalLevel::Unknown | DigitalLevel::HighZ => f64::NAN,
                })
                .collect();
            Some((xs, ys, sig.unit))
        }
        SignalData::Complex(values) => {
            let ys = values.iter().map(|c| c.magnitude_db()).collect();
            Some((xs, ys, "dB".to_owned()))
        }
    }
}

/// What the cursors read on a signal shown as `name`, as (label, unit, values): the curve
/// itself, or the magnitude and the phase of a complex (AC) one.
#[must_use]
pub fn cursor_curves(name: &str, data: &SignalData, unit: &str) -> Vec<(String, String, Vec<f64>)> {
    match data {
        SignalData::Real(ys) => vec![(name.to_owned(), unit.to_owned(), ys.clone())],
        SignalData::Digital(_) => Vec::new(),
        SignalData::Complex(values) => vec![
            (
                format!("|{name}|"),
                "dB".to_owned(),
                values.iter().map(|c| c.magnitude_db()).collect(),
            ),
            (
                format!("\u{2220}{name}"),
                "deg".to_owned(),
                values.iter().map(|c| c.phase_deg()).collect(),
            ),
        ],
    }
}

/// The unit a result of `kind` reads in, given the trace and X units.
#[must_use]
pub fn result_unit(kind: MeasureKind, trace_unit: &str, x_unit: &str) -> String {
    match kind.unit() {
        MeasureUnit::Trace => trace_unit.to_owned(),
        MeasureUnit::X => x_unit.to_owned(),
        MeasureUnit::InverseX if x_unit.eq_ignore_ascii_case("s") => "Hz".to_owned(),
        MeasureUnit::InverseX => format!("1/{x_unit}"),
        MeasureUnit::Percent => "%".to_owned(),
        MeasureUnit::TracePerX => format!("{trace_unit}/{x_unit}"),
    }
}

impl WaveformAnalysis {
    /// Add a row and recompute.
    pub fn add_measurement(&mut self, row: MeasureRow) {
        self.measurements.push(row);
        self.rows_generation = self.rows_generation.wrapping_add(1);
    }

    /// Remove row `idx`.
    pub fn remove_measurement(&mut self, idx: usize) {
        if idx < self.measurements.len() {
            self.measurements.remove(idx);
            self.rows_generation = self.rows_generation.wrapping_add(1);
        }
    }

    /// The results of every row, recomputed when the data, the rows, the
    /// overlays or (for cursor rows) the cursors changed.
    pub fn results(
        &mut self,
        dataset: &WaveformDataset,
        revision: u64,
        plots: &[usize],
        cursors: (f64, f64),
    ) -> &[Vec<MeasureValue>] {
        let uses_cursors = self.measurements.iter().any(|r| r.use_cursors);
        let key = (
            revision,
            self.rows_generation,
            plots.to_vec(),
            uses_cursors.then(|| (cursors.0.to_bits(), cursors.1.to_bits())),
        );
        if self.results_key.as_ref() != Some(&key) {
            self.results = self
                .measurements
                .iter()
                .map(|row| compute_row(row, dataset, plots, cursors))
                .collect();
            self.results_key = Some(key);
        }
        &self.results
    }

    /// The spectrum for the current settings, recomputed only when they or
    /// the data change.
    pub fn spectrum_result(
        &mut self,
        dataset: &WaveformDataset,
        revision: u64,
        plot_idx: usize,
        cursors: (f64, f64),
    ) -> Option<&Spectrum> {
        let key = (
            revision,
            0,
            vec![plot_idx],
            self.spectrum
                .use_cursors
                .then(|| (cursors.0.to_bits(), cursors.1.to_bits())),
        );
        let fresh = self
            .spectrum_cache
            .as_ref()
            .is_some_and(|(k, s, _)| *k == key && *s == self.spectrum);
        if !fresh {
            let result = self.spectrum.trace.as_deref().and_then(|expr| {
                let plot = dataset.plots.get(plot_idx)?;
                // An AC trace is a spectrum already.
                if matches!(
                    resolve_trace_signal(plot, expr).ok()?.data,
                    SignalData::Complex(_)
                ) {
                    return None;
                }
                let (xs, ys, _) = real_trace(plot, expr)?;
                let range = self.spectrum.use_cursors.then_some(cursors);
                compute_spectrum(&xs, &ys, range, self.spectrum.window)
            });
            self.spectrum_cache = Some((key, self.spectrum.clone(), result));
        }
        self.spectrum_cache
            .as_ref()
            .and_then(|(_, _, s)| s.as_ref())
    }

    /// Move a cursor at `x` to where the snap mode puts it on `trace`.
    #[must_use]
    pub fn snap_x(&self, plot: &Plot, trace: Option<&str>, x: f64) -> f64 {
        let Some((xs, ys, _)) = trace.and_then(|t| real_trace(plot, t)).or_else(|| {
            let xs = plot.x_values()?;
            Some((xs, Vec::new(), String::new()))
        }) else {
            return x;
        };
        let level = || {
            crate::state::parse_si_number(&self.snap_level).or_else(|| {
                let (lo, hi) = ys
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &y| {
                        (lo.min(y), hi.max(y))
                    });
                (lo.is_finite() && hi.is_finite()).then(|| (lo + hi) / 2.0)
            })
        };
        let snapped = match self.snap {
            CursorSnap::Free => None,
            CursorSnap::Sample => nearest_sample(&xs, x),
            CursorSnap::Peak => next_extremum(&xs, &ys, x, true),
            CursorSnap::Valley => next_extremum(&xs, &ys, x, false),
            CursorSnap::Rising => {
                level().and_then(|l| next_crossing(&xs, &ys, x, l, EdgeKind::Rising))
            }
            CursorSnap::Falling => {
                level().and_then(|l| next_crossing(&xs, &ys, x, l, EdgeKind::Falling))
            }
        };
        snapped.unwrap_or(x)
    }

    /// A new run arrived: the run before it becomes the reference, when asked.
    pub fn rotate_runs(&mut self, newest: &Plot) {
        if self.keep_reference {
            self.reference = self.latest.replace(newest.clone());
        } else {
            self.reference = None;
            self.latest = None;
        }
    }

    /// Start or stop keeping the previous run.
    pub fn set_keep_reference(&mut self, keep: bool, current: Option<&Plot>) {
        self.keep_reference = keep;
        self.reference = None;
        self.latest = if keep { current.cloned() } else { None };
    }
}

fn compute_row(
    row: &MeasureRow,
    dataset: &WaveformDataset,
    plots: &[usize],
    cursors: (f64, f64),
) -> Vec<MeasureValue> {
    let multi = plots.len() > 1;
    plots
        .iter()
        .filter_map(|&idx| {
            let plot = dataset.plots.get(idx)?;
            let corner = multi.then(|| plot.display_label(idx));
            let x_unit = plot.x_signal().map_or("", |s| s.unit.as_str()).to_owned();
            let Some((xs, ys, unit)) = real_trace(plot, &row.trace) else {
                return Some(MeasureValue {
                    corner,
                    value: None,
                    unit: String::new(),
                });
            };
            let reference = row.reference.as_deref().and_then(|r| real_trace(plot, r));
            let window = row.use_cursors.then_some(cursors);
            let value = measure(
                row.kind,
                (&xs, &ys),
                reference
                    .as_ref()
                    .map(|(rx, ry, _)| (rx.as_slice(), ry.as_slice())),
                window,
                &row.params,
            );
            Some(MeasureValue {
                corner,
                value,
                unit: result_unit(row.kind, &unit, &x_unit),
            })
        })
        .collect()
}
