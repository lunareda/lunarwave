// SPDX-License-Identifier: GPL-3.0-or-later
//! Core format-agnostic waveform dataset model (`WaveformDataset`, `Plot`, `Signal`).

use serde::{Deserialize, Serialize};

use crate::WaveformError;

/// Maximum number of plots allowed in a single [`WaveformDataset`].
pub const MAX_PLOTS_PER_DATASET: usize = 256;
/// Maximum number of signals allowed in a single [`Plot`].
pub const MAX_SIGNALS_PER_PLOT: usize = 65_536;
/// Maximum number of sample points allowed per signal.
pub const MAX_POINTS_PER_SIGNAL: usize = 2_000_000;

/// Floor magnitude for decibel conversion (`20 * log10(1e-10) = -200 dB`) so exact zero
/// never produces `-inf` or `NaN`.
const DB_FLOOR_MAG: f64 = 1e-10;
const DB_FLOOR_VAL: f64 = -200.0;

/// Complex sample value used by AC frequency-sweep analyses.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Complex64 {
    pub re: f64,
    pub im: f64,
}

impl Complex64 {
    /// Construct a complex number from real and imaginary parts.
    #[must_use]
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    /// Return `true` when both real and imaginary components are finite.
    #[must_use]
    pub const fn is_finite(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }

    /// Euclidean magnitude `sqrt(re^2 + im^2)`.
    #[must_use]
    pub fn magnitude(self) -> f64 {
        self.re.hypot(self.im)
    }

    /// Magnitude in decibels (`20 * log10(mag)`), clamped at `-200 dB` for tiny/zero values.
    #[must_use]
    pub fn magnitude_db(self) -> f64 {
        let mag = self.magnitude();
        if !mag.is_finite() {
            return f64::NAN;
        }
        if mag <= DB_FLOOR_MAG {
            DB_FLOOR_VAL
        } else {
            20.0 * mag.log10()
        }
    }

    /// Phase angle in degrees in `(-180, 180]`.
    #[must_use]
    pub fn phase_deg(self) -> f64 {
        if !self.is_finite() {
            return f64::NAN;
        }
        self.im.atan2(self.re).to_degrees()
    }
}

/// Physical quantity represented by a [`Signal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    Time,
    Frequency,
    Voltage,
    Current,
    Power,
    Phase,
    Digital,
    #[default]
    Generic,
}

impl SignalKind {
    /// Standard SI base unit symbol for this signal kind.
    #[must_use]
    pub const fn default_unit(self) -> &'static str {
        match self {
            Self::Time => "s",
            Self::Frequency => "Hz",
            Self::Voltage => "V",
            Self::Current => "A",
            Self::Power => "W",
            Self::Phase => "deg",
            Self::Digital | Self::Generic => "",
        }
    }

    /// Map a SPICE `.raw` variable type string (e.g. `"voltage"`, `"time"`) into [`SignalKind`].
    #[must_use]
    pub fn from_spice_type(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "time" => Self::Time,
            "frequency" | "freq" => Self::Frequency,
            "voltage" | "v" => Self::Voltage,
            "current" | "i" => Self::Current,
            "power" | "watts" => Self::Power,
            "phase" => Self::Phase,
            "digital" | "logic" => Self::Digital,
            _ => Self::Generic,
        }
    }
}

/// Axis scale preference (`Linear` vs. base-10 logarithmic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleMode {
    #[default]
    Linear,
    Log10,
}

/// Four-state logic level for future VCD/FST digital waveforms in FerroWave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DigitalLevel {
    Low,
    High,
    Unknown,
    HighZ,
}

/// Sample storage backing a [`Signal`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SignalData {
    Real(Vec<f64>),
    Complex(Vec<Complex64>),
    Digital(Vec<DigitalLevel>),
}

impl SignalData {
    /// Number of samples stored in this vector.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Real(v) => v.len(),
            Self::Complex(v) => v.len(),
            Self::Digital(v) => v.len(),
        }
    }

    /// Return `true` when the signal holds zero samples.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Return `true` when this signal stores complex phasor samples.
    #[must_use]
    pub const fn is_complex(&self) -> bool {
        matches!(self, Self::Complex(_))
    }

    /// Extract a scalar sample at `idx` (converting digital logic levels to `0.0`/`1.0`,
    /// or taking real part for complex values).
    #[must_use]
    pub fn real_at(&self, idx: usize) -> Option<f64> {
        match self {
            Self::Real(v) => v.get(idx).copied(),
            Self::Complex(v) => v.get(idx).map(|c| c.re),
            Self::Digital(v) => v.get(idx).map(|lvl| match lvl {
                DigitalLevel::Low => 0.0,
                DigitalLevel::High => 1.0,
                DigitalLevel::Unknown | DigitalLevel::HighZ => f64::NAN,
            }),
        }
    }

    /// Extract a complex sample at `idx` when available.
    #[must_use]
    pub fn complex_at(&self, idx: usize) -> Option<Complex64> {
        match self {
            Self::Complex(v) => v.get(idx).copied(),
            Self::Real(v) => v.get(idx).map(|&re| Complex64::new(re, 0.0)),
            Self::Digital(_) => None,
        }
    }
}

/// A single named trace (or independent axis) inside a [`Plot`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub name: String,
    pub kind: SignalKind,
    pub unit: String,
    pub data: SignalData,
}

impl Signal {
    /// Construct a real-valued signal using the default unit for `kind`.
    #[must_use]
    pub fn new_real(name: impl Into<String>, kind: SignalKind, samples: Vec<f64>) -> Self {
        Self {
            name: name.into(),
            kind,
            unit: kind.default_unit().to_owned(),
            data: SignalData::Real(samples),
        }
    }

    /// Construct a complex-valued signal using the default unit for `kind`.
    #[must_use]
    pub fn new_complex(name: impl Into<String>, kind: SignalKind, samples: Vec<Complex64>) -> Self {
        Self {
            name: name.into(),
            kind,
            unit: kind.default_unit().to_owned(),
            data: SignalData::Complex(samples),
        }
    }
}

/// One simulation run/plot (e.g., one Transient analysis, one AC sweep, or one DC sweep).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plot {
    pub title: String,
    pub plot_name: String,
    pub date: String,
    pub x_index: usize,
    pub default_x_scale: ScaleMode,
    pub signals: Vec<Signal>,
    #[serde(default)]
    pub corner: Option<String>,
    #[serde(default)]
    pub source_points: Option<usize>,
    #[serde(default)]
    pub downsampled: bool,
}

impl Plot {
    /// Human-readable short label for corner/plot chips (`corner` -> `plot_name` -> `plot_<idx>`).
    #[must_use]
    pub fn display_label(&self, idx: usize) -> String {
        if let Some(corner) = self
            .corner
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return corner.to_owned();
        }
        let name = self.plot_name.trim();
        if !name.is_empty() {
            name.to_owned()
        } else {
            format!("plot_{idx}")
        }
    }

    /// Physical quantity kind of the independent X axis, when present.
    #[must_use]
    pub fn x_kind(&self) -> Option<SignalKind> {
        self.x_signal().map(|s| s.kind)
    }

    /// Return the independent X-axis [`Signal`].
    #[must_use]
    pub fn x_signal(&self) -> Option<&Signal> {
        self.signals.get(self.x_index)
    }

    /// Extract the independent X-axis values as `Vec<f64>` (taking `re` if X is stored as
    /// complex numbers, which is standard for `ngspice` AC `frequency` vectors).
    #[must_use]
    pub fn x_values(&self) -> Option<Vec<f64>> {
        let sig = self.x_signal()?;
        match &sig.data {
            SignalData::Real(v) => Some(v.clone()),
            SignalData::Complex(v) => Some(v.iter().map(|c| c.re).collect()),
            SignalData::Digital(_) => None,
        }
    }

    /// Look up a signal by name. Tries exact match first, then case-insensitive match,
    /// then normalizes bare net names (`out` <-> `v(out)`).
    #[must_use]
    pub fn signal_by_name(&self, query: &str) -> Option<(usize, &Signal)> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(found) = self
            .signals
            .iter()
            .enumerate()
            .find(|(_, s)| s.name == trimmed)
        {
            return Some(found);
        }
        let lower = trimmed.to_ascii_lowercase();
        if let Some(found) = self
            .signals
            .iter()
            .enumerate()
            .find(|(_, s)| s.name.to_ascii_lowercase() == lower)
        {
            return Some(found);
        }
        let wrapped = format!("v({lower})");
        self.signals.iter().enumerate().find(|(_, s)| {
            let sig_lower = s.name.to_ascii_lowercase();
            sig_lower == wrapped
                || sig_lower
                    .strip_prefix("v(")
                    .and_then(|rest| rest.strip_suffix(')'))
                    == Some(lower.as_str())
        })
    }

    /// Number of sample points in this plot.
    #[must_use]
    pub fn point_count(&self) -> usize {
        self.x_signal().map_or(0, |s| s.data.len())
    }

    /// Validate structural invariants, sample limits, consistent vector lengths, and finite X values.
    pub fn validate(&self) -> Result<(), WaveformError> {
        if self.signals.is_empty() {
            return Err(WaveformError::LimitExceeded("plot contains zero signals"));
        }
        if self.signals.len() > MAX_SIGNALS_PER_PLOT {
            return Err(WaveformError::LimitExceeded(
                "signal count exceeds MAX_SIGNALS_PER_PLOT",
            ));
        }
        let Some(x_sig) = self.x_signal() else {
            return Err(WaveformError::SignalNotFound(format!(
                "x_index {}",
                self.x_index
            )));
        };
        let expected = x_sig.data.len();
        if expected > MAX_POINTS_PER_SIGNAL {
            return Err(WaveformError::LimitExceeded(
                "point count exceeds MAX_POINTS_PER_SIGNAL",
            ));
        }
        for sig in &self.signals {
            let actual = sig.data.len();
            if actual != expected {
                return Err(WaveformError::InconsistentLength {
                    signal: sig.name.clone(),
                    expected,
                    actual,
                });
            }
        }
        let Some(xs) = self.x_values() else {
            return Err(WaveformError::NonFiniteAxis);
        };
        if xs.iter().any(|x| !x.is_finite()) {
            return Err(WaveformError::NonFiniteAxis);
        }
        Ok(())
    }
}

/// Top-level container holding one or more [`Plot`]s from a simulation or trace file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WaveformDataset {
    pub plots: Vec<Plot>,
}

impl WaveformDataset {
    /// Create an empty [`WaveformDataset`].
    #[must_use]
    pub const fn new() -> Self {
        Self { plots: Vec::new() }
    }

    /// Append a [`Plot`] after verifying dataset size caps.
    pub fn push_plot(&mut self, plot: Plot) -> Result<(), WaveformError> {
        if self.plots.len() >= MAX_PLOTS_PER_DATASET {
            return Err(WaveformError::LimitExceeded(
                "plot count exceeds MAX_PLOTS_PER_DATASET",
            ));
        }
        plot.validate()?;
        self.plots.push(plot);
        Ok(())
    }

    /// Borrow a plot by index.
    #[must_use]
    pub fn plot(&self, idx: usize) -> Option<&Plot> {
        self.plots.get(idx)
    }

    /// Return all plot indices compatible for overlay with `primary_idx` (matching `x_kind`
    /// and matching single-point vs. multi-point sweep nature).
    #[must_use]
    pub fn compatible_plot_indices(&self, primary_idx: usize) -> Vec<usize> {
        let Some(primary) = self.plots.get(primary_idx) else {
            return Vec::new();
        };
        let primary_kind = primary.x_kind();
        let primary_multi = primary.point_count() > 1;
        self.plots
            .iter()
            .enumerate()
            .filter(|(_, p)| p.x_kind() == primary_kind && (p.point_count() > 1) == primary_multi)
            .map(|(i, _)| i)
            .collect()
    }

    /// Find the first plot matching `name` (case-insensitive substring on `plot_name` or `title`).
    #[must_use]
    pub fn find_plot(&self, name: &str) -> Option<(usize, &Plot)> {
        let needle = name.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return self.plots.first().map(|p| (0, p));
        }
        self.plots.iter().enumerate().find(|(_, p)| {
            p.plot_name.to_ascii_lowercase().contains(&needle)
                || p.title.to_ascii_lowercase().contains(&needle)
        })
    }

    /// Validate that the dataset is non-empty and every plot obeys invariants.
    pub fn validate(&self) -> Result<(), WaveformError> {
        if self.plots.is_empty() {
            return Err(WaveformError::EmptyDataset);
        }
        if self.plots.len() > MAX_PLOTS_PER_DATASET {
            return Err(WaveformError::LimitExceeded(
                "plot count exceeds MAX_PLOTS_PER_DATASET",
            ));
        }
        for plot in &self.plots {
            plot.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complex_magnitude_db_floors_zero_safely_and_computes_quadrants() {
        let zero = Complex64::new(0.0, 0.0);
        assert!((zero.magnitude_db() - (-200.0)).abs() < 1e-12);
        assert!((zero.phase_deg() - 0.0).abs() < 1e-12);

        let unity = Complex64::new(1.0, 0.0);
        assert!(unity.magnitude_db().abs() < 1e-12);

        let half_power = Complex64::new(0.5, -0.5);
        // |0.5 - 0.5j| = 1/sqrt(2) => -3.0103 dB, phase = -45 deg
        assert!((half_power.magnitude_db() - (-3.0102999566)).abs() < 1e-6);
        assert!((half_power.phase_deg() - (-45.0)).abs() < 1e-9);
    }

    #[test]
    fn signal_kind_parses_spice_types_and_maps_default_units() {
        assert_eq!(SignalKind::from_spice_type("Time"), SignalKind::Time);
        assert_eq!(SignalKind::Time.default_unit(), "s");
        assert_eq!(
            SignalKind::from_spice_type("frequency"),
            SignalKind::Frequency
        );
        assert_eq!(SignalKind::Frequency.default_unit(), "Hz");
        assert_eq!(SignalKind::from_spice_type("voltage"), SignalKind::Voltage);
        assert_eq!(SignalKind::Voltage.default_unit(), "V");
        assert_eq!(SignalKind::from_spice_type("current"), SignalKind::Current);
        assert_eq!(SignalKind::Current.default_unit(), "A");
    }

    #[test]
    fn plot_validation_catches_length_mismatch_and_non_finite_axis() {
        let bad_len = Plot {
            title: "Test".to_owned(),
            plot_name: "Transient Analysis".to_owned(),
            date: String::new(),
            x_index: 0,
            default_x_scale: ScaleMode::Linear,
            signals: vec![
                Signal::new_real("time", SignalKind::Time, vec![0.0, 1e-3]),
                Signal::new_real("v(out)", SignalKind::Voltage, vec![1.0]),
            ],
            corner: None,
            source_points: None,
            downsampled: false,
        };
        assert!(matches!(
            bad_len.validate(),
            Err(WaveformError::InconsistentLength { .. })
        ));

        let bad_axis = Plot {
            title: "Test".to_owned(),
            plot_name: "Transient Analysis".to_owned(),
            date: String::new(),
            x_index: 0,
            default_x_scale: ScaleMode::Linear,
            signals: vec![
                Signal::new_real("time", SignalKind::Time, vec![0.0, f64::NAN]),
                Signal::new_real("v(out)", SignalKind::Voltage, vec![0.0, 1.0]),
            ],
            corner: None,
            source_points: None,
            downsampled: false,
        };
        assert_eq!(bad_axis.validate(), Err(WaveformError::NonFiniteAxis));
    }

    #[test]
    fn signal_lookup_handles_case_and_v_net_wrapper() {
        let plot = Plot {
            title: "RC".to_owned(),
            plot_name: "AC Analysis".to_owned(),
            date: String::new(),
            x_index: 0,
            default_x_scale: ScaleMode::Log10,
            signals: vec![
                Signal::new_complex(
                    "frequency",
                    SignalKind::Frequency,
                    vec![Complex64::new(100.0, 0.0)],
                ),
                Signal::new_complex(
                    "V(vout)",
                    SignalKind::Voltage,
                    vec![Complex64::new(0.9, -0.1)],
                ),
            ],
            corner: None,
            source_points: None,
            downsampled: false,
        };
        assert!(plot.validate().is_ok());
        assert_eq!(plot.x_values(), Some(vec![100.0]));
        assert_eq!(plot.signal_by_name("V(vout)").map(|(i, _)| i), Some(1));
        assert_eq!(plot.signal_by_name("v(VOUT)").map(|(i, _)| i), Some(1));
        assert_eq!(plot.signal_by_name("vout").map(|(i, _)| i), Some(1));
    }
}
