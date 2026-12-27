// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only numbers beside the plot: the one-line cursor readout above it and the statistics
//! of every shown trace (minimum, maximum, average and RMS, or the Bode summary of an AC trace).

use egui::{RichText, Ui};
use lunarwave::{
    CursorReadout, SignalData, WaveformDataset, analyze_bode, compute_stats, evaluate_cursors,
    evaluate_multi_plot_cursors, figures_between, format_si, resolve_trace_signal,
};

use crate::analysis::cursor_curves;
use crate::menus::chrome::WaveChrome;
use crate::paint::text::{section_heading_style, small_mono_font_id};
use crate::state::WaveformUiState;

/// The cursor values of every analog trace shown (magnitude and phase for AC), across the overlaid corners when there are
/// several. `None` when the active plot has no X axis.
#[must_use]
pub fn cursor_readout(wf: &WaveformUiState, dataset: &WaveformDataset) -> Option<CursorReadout> {
    let active_idx = wf
        .active_plot_idx
        .min(dataset.plots.len().saturating_sub(1));
    let plot = dataset.plots.get(active_idx)?;
    let overlay_plots = wf.effective_overlay_plots(dataset);
    if overlay_plots.len() > 1 {
        let mut owned: Vec<(String, String, Vec<f64>, Vec<f64>)> = Vec::new();
        for tr in wf
            .panes
            .iter()
            .flat_map(|p| p.traces.iter())
            .filter(|t| t.visible)
        {
            for &p_idx in &overlay_plots {
                if let Some(src) = dataset.plots.get(p_idx)
                    && let Some(xs) = src.x_values()
                    && let Ok(sig) = resolve_trace_signal(src, &tr.expr)
                {
                    let corner = src.display_label(p_idx);
                    for (name, unit, ys) in cursor_curves(tr.display_name(), &sig.data, &sig.unit) {
                        owned.push((format!("{name} [{corner}]"), unit, xs.clone(), ys));
                    }
                }
            }
        }
        let refs: Vec<(&str, &str, &[f64], &[f64])> = owned
            .iter()
            .map(|(n, u, x, y)| (n.as_str(), u.as_str(), x.as_slice(), y.as_slice()))
            .collect();
        return Some(evaluate_multi_plot_cursors(&refs, wf.cursor_a, wf.cursor_b));
    }
    let xs = plot.x_values()?;
    let mut owned: Vec<(String, String, Vec<f64>)> = Vec::new();
    for tr in wf
        .panes
        .iter()
        .flat_map(|p| p.traces.iter())
        .filter(|t| t.visible)
    {
        if let Ok(sig) = resolve_trace_signal(plot, &tr.expr) {
            let curves = cursor_curves(tr.display_name(), &sig.data, &sig.unit);
            owned.extend(curves.into_iter().filter(|(_, _, ys)| ys.len() == xs.len()));
        }
    }
    let refs: Vec<(&str, &str, &[f64])> = owned
        .iter()
        .map(|(n, u, y)| (n.as_str(), u.as_str(), y.as_slice()))
        .collect();
    Some(evaluate_cursors(&xs, &refs, wf.cursor_a, wf.cursor_b))
}

/// Whether ΔY/ΔX means something for a curve in `unit`. A Bode curve runs over decades, so its
/// change per hertz does not.
pub(crate) fn has_slope(unit: &str) -> bool {
    !matches!(unit, "dB" | "deg")
}

/// One wrapping line of cursor values above the plot: A, B, their distance, and up to four
/// curves (six across corners).
pub fn show_cursor_readout(
    wf: &WaveformUiState,
    ui: &mut Ui,
    chrome: &WaveChrome,
    dataset: &WaveformDataset,
) {
    let Some(readout) = cursor_readout(wf, dataset) else {
        return;
    };
    let x_unit = dataset
        .plots
        .get(wf.active_plot_idx)
        .and_then(|p| p.x_signal())
        .map_or("", |s| s.unit.as_str());
    let multi_corner = wf.effective_overlay_plots(dataset).len() > 1;
    let font = small_mono_font_id(ui);
    let figs = figures_between(readout.cursor_a, readout.cursor_b, 3);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!(
                "A: {}  B: {}  ΔX: {}",
                format_si(readout.cursor_a, x_unit, figs),
                format_si(readout.cursor_b, x_unit, figs),
                format_si(readout.delta_x, x_unit, 3),
            ))
            .font(font.clone())
            .color(chrome.text_primary),
        );
        if let Some(inv) = readout.inv_delta_x
            && x_unit.eq_ignore_ascii_case("s")
        {
            ui.label(
                RichText::new(format!("1/ΔX: {}", format_si(inv, "Hz", 3)))
                    .font(font.clone())
                    .color(chrome.accent),
            );
        }
        let max_traces = if multi_corner { 6 } else { 4 };
        for tr in readout.traces.iter().take(max_traces) {
            if let (Some(va), Some(vb), Some(dy)) = (tr.value_a, tr.value_b, tr.delta_y) {
                let figs = figures_between(va, vb, 3);
                let slope =
                    tr.slope
                        .filter(|_| has_slope(&tr.unit))
                        .map_or_else(String::new, |m| {
                            format!(
                                " slope={}",
                                format_si(m, &format!("{}/{x_unit}", tr.unit), 3)
                            )
                        });
                ui.label(
                    RichText::new(format!(
                        "{} [A={} B={} Δ={}{slope}]",
                        tr.name,
                        format_si(va, &tr.unit, figs),
                        format_si(vb, &tr.unit, figs),
                        format_si(dy, &tr.unit, 3),
                    ))
                    .font(font.clone())
                    .color(chrome.text_muted),
                );
            }
        }
    });
}

/// The statistics of every shown trace over the visible X range, `height` points tall.
pub fn show_stats_tab(
    wf: &WaveformUiState,
    ui: &mut Ui,
    chrome: &WaveChrome,
    dataset: &WaveformDataset,
    height: f32,
) {
    crate::paint::text::ensure_text_styles(ui);
    let overlay_plots = wf.effective_overlay_plots(dataset);
    let multi_corner = overlay_plots.len() > 1;
    egui::ScrollArea::vertical()
        .id_salt("waveform_measurements_drawer")
        .max_height((height - 36.0).max(40.0))
        .show(ui, |ui| {
            let mut any = false;
            for tr in wf
                .panes
                .iter()
                .flat_map(|p| p.traces.iter())
                .filter(|t| t.visible)
            {
                for &p_idx in &overlay_plots {
                    let Some(src) = dataset.plots.get(p_idx) else {
                        continue;
                    };
                    let Some(xs) = src.x_values() else {
                        continue;
                    };
                    let Ok(sig) = resolve_trace_signal(src, &tr.expr) else {
                        continue;
                    };
                    let Some(text) = stats_text(&xs, &sig.data, &sig.unit, wf.x_range) else {
                        continue;
                    };
                    let label = if multi_corner {
                        format!("{} [{}]", tr.display_name(), src.display_label(p_idx))
                    } else {
                        tr.display_name().to_owned()
                    };
                    ui.label(
                        RichText::new(label)
                            .text_style(section_heading_style())
                            .color(chrome.accent),
                    );
                    ui.label(
                        RichText::new(text)
                            .font(small_mono_font_id(ui))
                            .color(chrome.text_muted),
                    );
                    ui.add_space(4.0);
                    any = true;
                }
            }
            if !any {
                ui.label(
                    RichText::new("Show a trace to see its statistics.")
                        .small()
                        .color(chrome.text_muted),
                );
            }
        });
}

fn stats_text(
    xs: &[f64],
    data: &SignalData,
    unit: &str,
    x_range: Option<(f64, f64)>,
) -> Option<String> {
    match data {
        SignalData::Real(ys) => {
            let s = compute_stats(xs, ys, x_range)?;
            let figs = figures_between(s.min, s.max, 3);
            Some(format!(
                "min: {}\nmax: {}\npp:  {}\navg: {}\nrms: {}",
                format_si(s.min, unit, figs),
                format_si(s.max, unit, figs),
                format_si(s.peak_to_peak, unit, 3),
                format_si(s.mean, unit, figs),
                format_si(s.rms, unit, figs),
            ))
        }
        SignalData::Complex(cs) => {
            let bode = analyze_bode(xs, cs)?;
            let none = || "—".to_owned();
            let bw = bode
                .cutoff_3db_hz
                .map_or_else(none, |f| format_si(f, "Hz", 3));
            let ug = bode
                .unity_gain_hz
                .map_or_else(none, |f| format_si(f, "Hz", 3));
            let pm = bode
                .phase_margin_deg
                .map_or_else(none, |p| format!("{p:.1}°"));
            Some(format!(
                "DC:   {:.2} dB\n-3dB: {bw}\nUGBW: {ug}\nPM:   {pm}",
                bode.passband_gain_db
            ))
        }
        SignalData::Digital(_) => None,
    }
}
