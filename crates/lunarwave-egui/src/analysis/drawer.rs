// SPDX-License-Identifier: GPL-3.0-or-later
//! Side panel tabs for cursors, saved measurements, the spectrum and notes.

use egui::{RichText, Stroke, Vec2};
use lunarwave::{
    MeasureKind, SignalData, SpectrumWindow, WaveformDataset, evaluate_cursors, figures_between,
    format_si, resolve_trace_signal,
};

use crate::analysis::export_csv::measurements_csv;
use crate::analysis::readouts::has_slope;
use crate::analysis::{
    ActiveCursor, CursorSnap, MeasureRow, MeasureValue, NoteAnchor, cursor_curves, real_trace,
};
use crate::menus::chrome::ControlSink;
use crate::menus::chrome::WaveChrome;
use crate::menus::controls::Select;
use crate::paint::text::{section_heading_style, small_mono_font_id};
use crate::state::WaveformUiState;

/// Shared inputs for the tabs.
pub struct TabCtx<'a> {
    pub theme: &'a WaveChrome,
    pub dataset: &'a WaveformDataset,
    pub width: f32,
    pub height: f32,
}

fn trace_names(wf: &WaveformUiState) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tr in wf
        .panes
        .iter()
        .flat_map(|p| p.traces.iter())
        .filter(|t| t.visible)
    {
        if !out.contains(&tr.expr) {
            out.push(tr.expr.clone());
        }
    }
    out
}

fn heading(ui: &mut egui::Ui, theme: &WaveChrome, text: &str) {
    ui.label(
        RichText::new(text)
            .text_style(section_heading_style())
            .color(theme.accent),
    );
}

pub fn show_cursors_tab(
    wf: &mut WaveformUiState,
    ui: &mut egui::Ui,
    ctx: &TabCtx<'_>,
    layout: &mut dyn ControlSink,
) {
    crate::paint::text::ensure_text_styles(ui);
    let theme = ctx.theme;
    let mut horizontal = wf.extras.y_cursors.is_some();
    if ui
        .checkbox(&mut horizontal, "Horizontal cursors on the active pane")
        .changed()
    {
        wf.toggle_y_cursors();
    }
    layout.register("waveform.y_cursors");
    if !wf.cursors_enabled {
        if ui.button("Show cursors").clicked() {
            wf.push_undo_snapshot();
            wf.cursors_enabled = true;
            if let Some(plot) = ctx.dataset.plots.get(wf.active_plot_idx) {
                wf.reset_cursors_to_plot(plot);
            }
        }
        layout.register("waveform.cursor_table.enable");
        return;
    }
    ui.horizontal(|ui| {
        ui.label("Active");
        ui.selectable_value(&mut wf.analysis.active_cursor, ActiveCursor::A, "A");
        ui.selectable_value(&mut wf.analysis.active_cursor, ActiveCursor::B, "B");
    });
    let width = (ctx.width - 16.0).max(80.0);
    Select::new("waveform.snap_select", &mut wf.analysis.snap)
        .options(CursorSnap::all().map(|m| (m, m.label())))
        .width(width)
        .show(ui);
    layout.register("waveform.cursor_table.snap");
    if matches!(wf.analysis.snap, CursorSnap::Rising | CursorSnap::Falling) {
        ui.add(
            egui::TextEdit::singleline(&mut wf.analysis.snap_level)
                .margin(crate::menus::controls::INPUT_MARGIN)
                .hint_text("Level, blank for mid level")
                .desired_width(width),
        );
    }
    let Some(plot) = ctx.dataset.plots.get(wf.active_plot_idx) else {
        return;
    };
    let Some(xs) = plot.x_values() else {
        return;
    };
    let x_unit = plot.x_signal().map_or("", |s| s.unit.as_str());
    // Overlaid corners: one row per trace and corner, as in the readout above the plot.
    let overlay = wf.effective_overlay_plots(ctx.dataset).len() > 1;
    let readout = match overlay
        .then(|| crate::analysis::readouts::cursor_readout(wf, ctx.dataset))
        .flatten()
    {
        Some(readout) => readout,
        None => {
            let owned: Vec<(String, String, Vec<f64>)> = trace_names(wf)
                .into_iter()
                .filter_map(|expr| {
                    let sig = resolve_trace_signal(plot, &expr).ok()?;
                    if matches!(sig.data, SignalData::Digital(_)) {
                        let (_, ys, unit) = real_trace(plot, &expr)?;
                        return Some(vec![(expr, unit, ys)]);
                    }
                    Some(cursor_curves(&expr, &sig.data, &sig.unit))
                })
                .flatten()
                .filter(|(_, _, ys)| ys.len() == xs.len())
                .collect();
            let refs: Vec<(&str, &str, &[f64])> = owned
                .iter()
                .map(|(n, u, y)| (n.as_str(), u.as_str(), y.as_slice()))
                .collect();
            evaluate_cursors(&xs, &refs, wf.cursor_a, wf.cursor_b)
        }
    };
    let font = small_mono_font_id(ui);
    let figs = figures_between(readout.cursor_a, readout.cursor_b, 4);
    let mut lines = format!(
        "A   {}\nB   {}\nΔX  {}",
        format_si(readout.cursor_a, x_unit, figs),
        format_si(readout.cursor_b, x_unit, figs),
        format_si(readout.delta_x, x_unit, 4),
    );
    // A frequency only means something across time; over a voltage or other sweep it is left
    // out, as in the readout above the plot (issue #19).
    if let Some(inv) = readout.inv_delta_x
        && x_unit.eq_ignore_ascii_case("s")
    {
        lines.push_str(&format!("\n1/ΔX {}", format_si(inv, "Hz", 4)));
    }
    ui.label(
        RichText::new(lines)
            .font(font.clone())
            .color(theme.text_primary),
    );
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("waveform_cursor_table")
        .max_height((ctx.height - 150.0).max(40.0))
        .show(ui, |ui| {
            for tr in &readout.traces {
                heading(ui, theme, &tr.name);
                let figs = match (tr.value_a, tr.value_b) {
                    (Some(a), Some(b)) => figures_between(a, b, 4),
                    _ => 4,
                };
                let show = |v: Option<f64>, unit: &str, figs: usize| {
                    v.map_or_else(|| "—".to_owned(), |v| format_si(v, unit, figs))
                };
                let slope_unit = if x_unit.is_empty() {
                    tr.unit.clone()
                } else {
                    format!("{}/{x_unit}", tr.unit)
                };
                let mut values = format!(
                    "A   {}\nB   {}\nΔY  {}",
                    show(tr.value_a, &tr.unit, figs),
                    show(tr.value_b, &tr.unit, figs),
                    show(tr.delta_y, &tr.unit, 4),
                );
                if has_slope(&tr.unit) {
                    values.push_str(&format!("\nΔY/ΔX {}", show(tr.slope, &slope_unit, 4)));
                }
                ui.label(
                    RichText::new(values)
                        .font(font.clone())
                        .color(theme.text_muted),
                );
            }
        });
    layout.register("waveform.cursor_table");
}

pub fn show_measure_tab(
    wf: &mut WaveformUiState,
    ui: &mut egui::Ui,
    ctx: &TabCtx<'_>,
    layout: &mut dyn ControlSink,
) {
    crate::paint::text::ensure_text_styles(ui);
    let theme = ctx.theme;
    let top = ui.cursor().top();
    let names = trace_names(wf);
    let width = (ctx.width - 16.0).max(80.0);
    if let Some(mut draft) = wf.analysis.draft.take() {
        Select::new("waveform.measure.kind", &mut draft.kind)
            .options(MeasureKind::all().map(|k| (k, k.label())))
            .width(width)
            .show(ui);
        Select::new("waveform.measure.trace", &mut draft.trace)
            .options(names.iter().map(|n| (n.clone(), n.clone())))
            .width(width)
            .show(ui);
        if draft.kind.needs_reference() {
            ui.label("Measured from");
            let mut reference = draft.reference.clone().unwrap_or_default();
            Select::new("waveform.measure.reference", &mut reference)
                .options(names.iter().map(|n| (n.clone(), n.clone())))
                .width(width)
                .fallback_text("Pick a reference trace")
                .show(ui);
            draft.reference = (!reference.is_empty()).then_some(reference);
        }
        if matches!(draft.kind, MeasureKind::RiseTime | MeasureKind::FallTime) {
            ui.horizontal(|ui| {
                ui.add(
                    egui::DragValue::new(&mut draft.params.low_pct)
                        .range(0.0..=50.0)
                        .suffix(" %"),
                );
                ui.label("to");
                ui.add(
                    egui::DragValue::new(&mut draft.params.high_pct)
                        .range(50.0..=100.0)
                        .suffix(" %"),
                );
            });
        }
        if draft.kind == MeasureKind::SettlingTime {
            ui.horizontal(|ui| {
                ui.label("Band");
                ui.add(
                    egui::DragValue::new(&mut draft.params.band_pct)
                        .range(0.1..=20.0)
                        .suffix(" %"),
                );
            });
        }
        ui.checkbox(&mut draft.use_cursors, "Only between the cursors");
        let mut keep_open = true;
        ui.horizontal(|ui| {
            let ready = !draft.trace.is_empty()
                && (!draft.kind.needs_reference() || draft.reference.is_some());
            if ui.add_enabled(ready, egui::Button::new("Add")).clicked() {
                wf.push_undo_snapshot();
                wf.analysis.add_measurement(draft.clone());
                keep_open = false;
            }
            if ui.button("Cancel").clicked() {
                keep_open = false;
            }
        });
        if keep_open {
            wf.analysis.draft = Some(draft);
        }
        layout.register("waveform.measure.draft");
        ui.separator();
    } else {
        let add = ui.add_enabled(!names.is_empty(), egui::Button::new("+ Measurement"));
        if add.clicked() {
            let trace = names.first().cloned().unwrap_or_default();
            wf.analysis.draft = Some(MeasureRow::new(MeasureKind::RiseTime, trace));
        }
        layout.register_rect("waveform.measure.add", add.rect);
    }
    let plots = wf.effective_overlay_plots(ctx.dataset);
    let revision = wf.dataset_revision.unwrap_or(0);
    let cursors = (wf.cursor_a, wf.cursor_b);
    let results = wf
        .analysis
        .results(ctx.dataset, revision, &plots, cursors)
        .to_vec();
    if wf.analysis.measurements.is_empty() {
        ui.label(
            RichText::new("No measurements yet. They recompute after every run.")
                .color(theme.text_muted),
        );
        return;
    }
    let font = small_mono_font_id(ui);
    let line = |value: &MeasureValue| {
        let text = value
            .value
            .map_or_else(|| "—".to_owned(), |v| format_si(v, &value.unit, 4));
        let line = match &value.corner {
            Some(c) => format!("{c}: {text}"),
            None => text,
        };
        RichText::new(line)
            .font(font.clone())
            .color(theme.text_primary)
    };
    let mut remove = None;
    // The list takes what the parts above it and the button below leave of the panel.
    let used = ui.cursor().top() - top;
    let below = ui.spacing().interact_size.y + ui.spacing().item_spacing.y * 2.0;
    let list_height = (ctx.height - used - below).max(40.0);
    egui::ScrollArea::vertical()
        .id_salt("waveform_measure_table")
        .max_height(list_height)
        .show(ui, |ui| {
            for (idx, (row, values)) in wf.analysis.measurements.iter().zip(&results).enumerate() {
                ui.horizontal(|ui| {
                    heading(ui, theme, &format!("{} of {}", row.kind.label(), row.trace));
                    // One result fits beside its name, so that a low panel shows it.
                    if let [only] = values.as_slice()
                        && only.corner.is_none()
                    {
                        ui.label(line(only));
                    }
                    if ui.small_button("×").on_hover_text("Remove").clicked() {
                        remove = Some(idx);
                    }
                });
                for value in values.iter().filter(|v| v.corner.is_some()) {
                    ui.label(line(value));
                }
            }
        });
    if let Some(idx) = remove {
        wf.push_undo_snapshot();
        wf.analysis.remove_measurement(idx);
    }
    if ui.button("Copy as CSV").clicked() {
        ui.ctx()
            .copy_text(measurements_csv(&wf.analysis.measurements, &results));
    }
    layout.register("waveform.measure.table");
}

pub fn show_spectrum_tab(
    wf: &mut WaveformUiState,
    ui: &mut egui::Ui,
    ctx: &TabCtx<'_>,
    layout: &mut dyn ControlSink,
) {
    crate::paint::text::ensure_text_styles(ui);
    let theme = ctx.theme;
    let names = trace_names(wf);
    let width = (ctx.width - 16.0).max(80.0);
    if wf
        .analysis
        .spectrum
        .trace
        .as_ref()
        .is_none_or(|t| !names.contains(t))
    {
        wf.analysis.spectrum.trace = names.first().cloned();
    }
    let mut trace = wf.analysis.spectrum.trace.clone().unwrap_or_default();
    Select::new("waveform.spectrum.trace", &mut trace)
        .options(names.iter().map(|n| (n.clone(), n.clone())))
        .width(width)
        .fallback_text("Add a trace first")
        .show(ui);
    wf.analysis.spectrum.trace = (!trace.is_empty()).then_some(trace);
    Select::new("waveform.spectrum.window", &mut wf.analysis.spectrum.window)
        .options(SpectrumWindow::all().map(|w| (w, w.label())))
        .width(width)
        .show(ui);
    ui.checkbox(
        &mut wf.analysis.spectrum.use_cursors,
        "Only between the cursors",
    );
    layout.register("waveform.spectrum.settings");
    let revision = wf.dataset_revision.unwrap_or(0);
    let cursors = (wf.cursor_a, wf.cursor_b);
    let plot_idx = wf.active_plot_idx;
    let Some(spectrum) = wf
        .analysis
        .spectrum_result(ctx.dataset, revision, plot_idx, cursors)
        .cloned()
    else {
        ui.label(
            RichText::new("Needs a transient trace with at least a few periods.")
                .color(theme.text_muted),
        );
        return;
    };
    let unit = wf
        .analysis
        .spectrum
        .trace
        .as_deref()
        .and_then(|t| {
            ctx.dataset
                .plots
                .get(plot_idx)
                .and_then(|p| real_trace(p, t))
        })
        .map(|(_, _, u)| u)
        .unwrap_or_default();
    let font = small_mono_font_id(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 90.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0_f32, theme.border_subtle),
        egui::StrokeKind::Inside,
    );
    let db = spectrum.amplitudes_db();
    let shown = spectrum.harmonics.first().map_or(db.len(), |h| {
        let bin = spectrum
            .frequencies
            .get(1)
            .copied()
            .unwrap_or(1.0)
            .max(f64::MIN_POSITIVE);
        ((h.frequency * 11.0 / bin) as usize).clamp(8, db.len())
    });
    if shown > 1 {
        let points: Vec<egui::Pos2> = db
            .iter()
            .take(shown)
            .enumerate()
            .map(|(i, d)| {
                let u = i as f32 / (shown - 1) as f32;
                let v = ((d.max(-120.0) + 120.0) / 120.0) as f32;
                egui::pos2(
                    rect.left() + u * rect.width(),
                    rect.bottom() - v * rect.height(),
                )
            })
            .collect();
        painter.add(egui::Shape::line(
            points,
            Stroke::new(1.2_f32, theme.accent),
        ));
    }
    let mut text = format!(
        "{} points\nTHD {:.3} %",
        spectrum.points,
        spectrum.thd_pct.unwrap_or(f64::NAN)
    );
    for h in spectrum.harmonics.iter().take(6) {
        text.push_str(&format!(
            // A non-breaking space keeps "dBc" on its number's line.
            "\nH{} {}  {}  {:.1}\u{a0}dBc",
            h.order,
            format_si(h.frequency, "Hz", 3),
            format_si(h.amplitude, &unit, 3),
            h.dbc
        ));
    }
    ui.label(RichText::new(text).font(font).color(theme.text_primary));
    layout.register("waveform.spectrum.result");
}

pub fn show_notes_tab(
    wf: &mut WaveformUiState,
    ui: &mut egui::Ui,
    ctx: &TabCtx<'_>,
    layout: &mut dyn ControlSink,
) {
    crate::paint::text::ensure_text_styles(ui);
    let theme = ctx.theme;
    let width = (ctx.width - 16.0).max(80.0);
    let edit = ui.add(
        egui::TextEdit::singleline(&mut wf.analysis.note_draft)
            .margin(crate::menus::controls::INPUT_MARGIN)
            .hint_text("Note text")
            .desired_width(width),
    );
    layout.register_rect("waveform.note.text", edit.rect);
    ui.checkbox(&mut wf.analysis.note_on_trace, "Stick to the trace");
    let ready = !wf.analysis.note_draft.trim().is_empty();
    let label = if wf.analysis.placing_note {
        "Click the plot to place it"
    } else {
        "Place on the plot"
    };
    let place = ui.add_enabled(ready || wf.analysis.placing_note, egui::Button::new(label));
    if place.clicked() {
        wf.analysis.placing_note = !wf.analysis.placing_note;
    }
    layout.register_rect("waveform.note.place", place.rect);
    ui.separator();
    if wf.analysis.notes.is_empty() {
        ui.label(
            RichText::new("Notes show on the plot and in SVG and PNG exports.")
                .color(theme.text_muted),
        );
        return;
    }
    ui.label(
        RichText::new("Drag a note on the plot to move it, or double-click it to edit.")
            .color(theme.text_muted),
    );
    let mut remove = None;
    let mut commit_text: Option<(usize, String)> = None;
    egui::ScrollArea::vertical()
        .id_salt("waveform_notes_list")
        .max_height((ctx.height - 150.0).max(60.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (idx, note) in wf.analysis.notes.iter().enumerate() {
                let where_ = match &note.anchor {
                    NoteAnchor::Trace { expr, .. } => format!("on {expr}"),
                    NoteAnchor::Point { pane, .. } => format!("pane {}", pane + 1),
                };
                ui.label(RichText::new(where_).color(theme.text_muted));
                ui.horizontal(|ui| {
                    // The text being typed is kept aside until the field loses focus, so spaces
                    // and an emptied field survive while typing.
                    let draft_id = ui.id().with(("note_draft", idx));
                    let mut text = ui
                        .data(|d| d.get_temp::<String>(draft_id))
                        .unwrap_or_else(|| note.text.clone());
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .margin(crate::menus::controls::INPUT_MARGIN)
                            .desired_width((width - 28.0).max(60.0)),
                    );
                    if field.changed() {
                        ui.data_mut(|d| d.insert_temp(draft_id, text.clone()));
                    }
                    if field.lost_focus() {
                        if text.trim() != note.text {
                            commit_text = Some((idx, text));
                        }
                        ui.data_mut(|d| d.remove::<String>(draft_id));
                    }
                    if ui.small_button("×").on_hover_text("Remove").clicked() {
                        remove = Some(idx);
                    }
                });
            }
        });
    if let Some((idx, text)) = commit_text {
        wf.push_undo_snapshot();
        if let Some(note) = wf.analysis.notes.get_mut(idx) {
            note.set_text(&text);
        }
    }
    if let Some(idx) = remove {
        wf.push_undo_snapshot();
        wf.analysis.notes.remove(idx);
    }
}
