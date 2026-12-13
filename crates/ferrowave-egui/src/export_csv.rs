// SPDX-License-Identifier: GPL-3.0-or-later
//! Copy the visible traces of the active plot, or the measurement table, as CSV text.

use ferrowave::WaveformDataset;

use crate::analysis::{MeasureRow, MeasureValue, real_trace};
use crate::state::WaveformUiState;

/// CSV of the visible real traces of the active plot over the visible X range.
#[must_use]
pub fn visible_traces_csv(dataset: &WaveformDataset, wf: &WaveformUiState) -> Option<String> {
    let plot = dataset.plots.get(wf.active_plot_idx)?;
    let xs = plot.x_values()?;
    let x_name = plot.signals.first().map_or("x", |s| s.name.as_str());
    let mut columns: Vec<(String, Vec<f64>)> = Vec::new();
    for tr in wf.panes.iter().flat_map(|p| p.traces.iter()) {
        if !tr.visible || columns.iter().any(|(n, _)| *n == tr.expr) {
            continue;
        }
        if let Some((txs, ys, _)) = real_trace(plot, &tr.expr)
            && txs.len() == xs.len()
        {
            columns.push((tr.expr.clone(), ys));
        }
    }
    if columns.is_empty() {
        return None;
    }
    let (lo, hi) = wf.x_range.unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
    let mut out = String::new();
    out.push_str(&csv_field(x_name));
    for (name, _) in &columns {
        out.push(',');
        out.push_str(&csv_field(name));
    }
    out.push('\n');
    for (i, &x) in xs.iter().enumerate() {
        if x < lo.min(hi) || x > hi.max(lo) {
            continue;
        }
        out.push_str(&format!("{x:e}"));
        for (_, ys) in &columns {
            out.push(',');
            if let Some(y) = ys.get(i).filter(|y| y.is_finite()) {
                out.push_str(&format!("{y:e}"));
            }
        }
        out.push('\n');
    }
    Some(out)
}

/// CSV of the measurement table: one line per row and corner.
#[must_use]
pub fn measurements_csv(rows: &[MeasureRow], results: &[Vec<MeasureValue>]) -> String {
    let mut out = String::from("measurement,trace,corner,value,unit\n");
    for (row, values) in rows.iter().zip(results) {
        for value in values {
            out.push_str(&format!(
                "{},{},{},{},{}\n",
                csv_field(row.kind.label()),
                csv_field(&row.trace),
                csv_field(value.corner.as_deref().unwrap_or("")),
                value.value.map(|v| format!("{v:e}")).unwrap_or_default(),
                csv_field(&value.unit),
            ));
        }
    }
    out
}

fn csv_field(raw: &str) -> String {
    if raw.contains([',', '"', '\n']) {
        format!("\"{}\"", raw.replace('"', "\"\""))
    } else {
        raw.to_owned()
    }
}

pub fn copy_visible_traces_csv(ui: &egui::Ui, dataset: &WaveformDataset, wf: &WaveformUiState) {
    if let Some(csv) = visible_traces_csv(dataset, wf) {
        ui.ctx().copy_text(csv);
    }
}
