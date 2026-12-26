// SPDX-License-Identifier: GPL-3.0-or-later
//! Traces that fill in while data arrives: new samples are appended to a [`Plot`] in place,
//! whether they come from a running simulation or from a file that grew since it was read.

use crate::WaveformError;
use crate::model::{Complex64, MAX_POINTS_PER_SIGNAL, Plot, SignalData};

/// Append `rows` to `plot`, each row holding one value per signal in the plot's signal order
/// (the X value included). Complex signals take the value as their real part, and digital ones
/// cannot be appended to this way.
///
/// When the plot would pass [`MAX_POINTS_PER_SIGNAL`], every second sample is dropped first, so a
/// long run keeps its whole span at a coarser step. Returns how many points the plot now has.
pub fn append_samples(plot: &mut Plot, rows: &[Vec<f64>]) -> Result<usize, WaveformError> {
    let width = plot.signals.len();
    let mut last_x = plot
        .signals
        .get(plot.x_index)
        .and_then(|s| s.data.real_at(s.data.len().wrapping_sub(1)));
    for row in rows {
        if row.len() != width {
            return Err(WaveformError::InconsistentLength {
                signal: "appended row".to_owned(),
                expected: width,
                actual: row.len(),
            });
        }
        let x = row.get(plot.x_index).copied().unwrap_or(f64::NAN);
        if !x.is_finite() || last_x.is_some_and(|prev| x < prev) {
            return Err(WaveformError::NonFiniteAxis);
        }
        last_x = Some(x);
    }
    if plot
        .signals
        .iter()
        .any(|s| matches!(s.data, SignalData::Digital(_)))
    {
        return Err(WaveformError::InvalidExpression(
            "digital signals cannot take appended samples".to_owned(),
        ));
    }

    let existing = plot.point_count();
    if existing.saturating_add(rows.len()) > MAX_POINTS_PER_SIGNAL {
        thin_by_half(plot);
    }
    for (col, signal) in plot.signals.iter_mut().enumerate() {
        let values = rows.iter().filter_map(|row| row.get(col).copied());
        match &mut signal.data {
            SignalData::Real(v) => v.extend(values),
            SignalData::Complex(v) => v.extend(values.map(|re| Complex64::new(re, 0.0))),
            SignalData::Digital(_) => {}
        }
    }
    let count = plot.point_count();
    if count > MAX_POINTS_PER_SIGNAL {
        return Err(WaveformError::LimitExceeded("points per signal"));
    }
    if let Some(source) = plot.source_points.as_mut() {
        *source = source.saturating_add(rows.len());
    }
    Ok(count)
}

/// Keep every second sample of every signal.
fn thin_by_half(plot: &mut Plot) {
    fn keep_even<T: Copy>(v: &mut Vec<T>) {
        let mut i = 0usize;
        v.retain(|_| {
            let keep = i % 2 == 0;
            i += 1;
            keep
        });
    }
    for signal in &mut plot.signals {
        match &mut signal.data {
            SignalData::Real(v) => keep_even(v),
            SignalData::Complex(v) => keep_even(v),
            SignalData::Digital(v) => keep_even(v),
        }
    }
    plot.downsampled = true;
}
