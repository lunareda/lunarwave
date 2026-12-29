// SPDX-License-Identifier: GPL-3.0-or-later
//! Declarative [`PlotSpec`] assembly from [`WaveformUiState`] (Overlay/Stacked/Mag/Phase Bode).

use lunarwave::{
    LineStyle, MAX_PLOT_DIM, MIN_PLOT_DIM, NoteSpec, PaneMode, PaneSpec, Plot, PlotColor, PlotSpec,
    PlotTheme, SignalData, SweepFamily, ThemePalette, TraceProjection, TraceSpec, WaveformDataset,
    YCursorSpec, resolve_trace_signal, sweep_family, value_at_x,
};

use crate::analysis::{NoteAnchor, real_trace};
use crate::interact::PaneMapping;
use crate::state::{BodeDisplayMode, WaveformPaneConfig, WaveformUiState};

const CORNER_LINE_STYLES: [LineStyle; 3] = [LineStyle::Solid, LineStyle::Dashed, LineStyle::Dotted];

#[derive(Clone)]
struct ComplexEntry {
    trace_idx: usize,
    expr: String,
    label: String,
    color: PlotColor,
    line_width: f32,
    line_style: LineStyle,
    visible: bool,
    plot_index: Option<usize>,
}

/// Build a [`PlotSpec`] for `dataset`'s active plot (and any compatible overlays)
/// from `state` at pixel size `width × height`.
#[must_use]
pub fn build_active_plot_spec(
    dataset: &WaveformDataset,
    state: &WaveformUiState,
    width: u32,
    height: u32,
    theme: PlotTheme,
) -> Option<PlotSpec> {
    build_active_plot_spec_with_map(dataset, state, width, height, theme).map(|(spec, _)| spec)
}

pub fn build_active_plot_spec_with_map(
    dataset: &WaveformDataset,
    state: &WaveformUiState,
    width: u32,
    height: u32,
    theme: PlotTheme,
) -> Option<(PlotSpec, Vec<PaneMapping>)> {
    if dataset.plots.is_empty() {
        return None;
    }
    let overlay_plots = state.effective_overlay_plots(dataset);
    if overlay_plots.is_empty() {
        return None;
    }
    let multi_corner = overlay_plots.len() > 1;
    let family = sweep_family(dataset, &overlay_plots);

    let clamped_w = width.clamp(MIN_PLOT_DIM, MAX_PLOT_DIM);
    let clamped_h = height.clamp(MIN_PLOT_DIM, MAX_PLOT_DIM);

    let mut pane_specs: Vec<PaneSpec> = Vec::new();
    let mut mappings: Vec<PaneMapping> = Vec::new();
    let mut color_offset = 0usize;
    let palette = theme.palette();

    let solo = state.phone_solo_pane();
    for (ui_pane_idx, pane) in state.panes.iter().enumerate() {
        if solo.is_some_and(|shown| shown != ui_pane_idx) {
            // A phone shows one pane: the others keep their trace colours.
            if special_pane_spec(pane).is_none() {
                color_offset += pane
                    .traces
                    .iter()
                    .filter(|tr| {
                        overlay_plots.iter().any(|&p_idx| {
                            dataset
                                .plots
                                .get(p_idx)
                                .is_some_and(|p| resolve_trace_signal(p, &tr.expr).is_ok())
                        })
                    })
                    .count();
            }
            continue;
        }
        if let Some((mut ps, trace_indices)) = special_pane_spec(pane) {
            ps.height_weight = pane.height_weight;
            pane_specs.push(ps);
            mappings.push(PaneMapping {
                ui_pane_idx,
                is_phase_pane: false,
                is_bode_overlay: false,
                has_complex: false,
                trace_indices,
            });
            continue;
        }
        let mut real_traces: Vec<(usize, TraceSpec)> = Vec::new();
        let mut complex_entries: Vec<ComplexEntry> = Vec::new();
        let visible_signal_count = pane.traces.iter().filter(|t| t.visible).count();
        let use_color_per_corner =
            !multi_corner || visible_signal_count <= 1 || state.color_by_corner;

        // The signal along an X-Y pane's own axis.
        let against = match &pane.mode {
            PaneMode::Xy { x_signal } => Some(x_signal),
            _ => None,
        };

        for (trace_idx, tr) in pane.traces.iter().enumerate() {
            let exists_in_any = overlay_plots.iter().any(|&p_idx| {
                dataset
                    .plots
                    .get(p_idx)
                    .is_some_and(|p| resolve_trace_signal(p, &tr.expr).is_ok())
            });
            if !exists_in_any {
                continue;
            }
            let base_color = tr
                .color
                .unwrap_or_else(|| palette.trace_colors[color_offset % palette.trace_colors.len()]);
            color_offset = color_offset.saturating_add(1);

            for (corner_ord, &p_idx) in overlay_plots.iter().enumerate() {
                let Some(src_plot) = dataset.plots.get(p_idx) else {
                    continue;
                };
                let Ok(sig) = resolve_trace_signal(src_plot, &tr.expr) else {
                    continue;
                };
                if corner_ord > 0
                    && against.is_some_and(|x| resolve_trace_signal(src_plot, x).is_err())
                {
                    continue;
                }
                let base_label = tr.label.clone().unwrap_or_else(|| sig.name.clone());
                let swept = family
                    .as_ref()
                    .and_then(|f| family_style(f, &palette, p_idx, state.extras.family_pick));
                let label = match (&swept, multi_corner) {
                    (Some((_, tag, _)), _) => format!("{base_label} [{tag}]"),
                    (None, true) => {
                        let corner_tag = src_plot.display_label(p_idx);
                        format!("{base_label} [{corner_tag}]")
                    }
                    (None, false) => base_label,
                };
                let color = match &swept {
                    Some((color, _, _)) => *color,
                    None if multi_corner && use_color_per_corner => {
                        palette.trace_colors[corner_ord % palette.trace_colors.len()]
                    }
                    None => base_color,
                };
                let line_style = if multi_corner && !use_color_per_corner && swept.is_none() {
                    CORNER_LINE_STYLES[corner_ord % CORNER_LINE_STYLES.len()]
                } else if state.auto_line_styles && tr.line_style == LineStyle::Solid {
                    CORNER_LINE_STYLES[trace_idx % CORNER_LINE_STYLES.len()]
                } else {
                    tr.line_style
                };
                let thick_boost = if state.thick_traces { 0.9 } else { 0.0 };
                let line_width = tr.line_width + thick_boost + swept.as_ref().map_or(0.0, |s| s.2);
                let plot_index = multi_corner.then_some(p_idx);

                if sig.data.is_complex() && against.is_none() {
                    complex_entries.push(ComplexEntry {
                        trace_idx,
                        expr: tr.expr.clone(),
                        label,
                        color,
                        line_width,
                        line_style,
                        visible: tr.visible,
                        plot_index,
                    });
                } else {
                    let mut ts = TraceSpec::real(tr.expr.clone());
                    ts.label = if multi_corner {
                        Some(label)
                    } else {
                        tr.label.clone()
                    };
                    ts.color = Some(color);
                    ts.line_width = line_width;
                    ts.line_style = line_style;
                    ts.visible = tr.visible;
                    ts.plot_index = plot_index;
                    real_traces.push((trace_idx, ts));
                }
            }
        }

        if !multi_corner
            && against.is_none()
            && let Some(reference) = state.analysis.reference.as_ref()
        {
            let extra = reference_traces(&real_traces, reference, dataset.plots.len());
            real_traces.extend(extra.into_iter().map(|t| (usize::MAX, t)));
        }

        if complex_entries.is_empty() {
            let trace_indices = real_traces
                .iter()
                .filter(|(i, t)| t.visible && *i != usize::MAX)
                .map(|(i, _)| *i)
                .collect();
            let mut ps = PaneSpec::new(real_traces.into_iter().map(|(_, t)| t).collect());
            ps.title = pane.title.clone();
            ps.y_range = pane.y_range;
            ps.y_tick_step = pane.y_tick_step;
            ps.height_weight = pane.height_weight;
            if against.is_some() {
                // Both axes of an X-Y pane are linear.
                ps.mode = pane.mode.clone();
                ps.own_x_range = pane.own_x_range;
            } else {
                ps.y_scale = pane.y_scale;
            }
            pane_specs.push(ps);
            mappings.push(PaneMapping {
                ui_pane_idx,
                is_phase_pane: false,
                is_bode_overlay: false,
                has_complex: false,
                trace_indices,
            });
            continue;
        }

        if !real_traces.is_empty() {
            let trace_indices = real_traces
                .iter()
                .filter(|(i, t)| t.visible && *i != usize::MAX)
                .map(|(i, _)| *i)
                .collect();
            let mut ps = PaneSpec::new(real_traces.into_iter().map(|(_, t)| t).collect());
            ps.title = pane.title.clone();
            ps.y_range = pane.y_range;
            ps.y_scale = pane.y_scale;
            ps.y_tick_step = pane.y_tick_step;
            ps.height_weight = pane.height_weight;
            pane_specs.push(ps);
            mappings.push(PaneMapping {
                ui_pane_idx,
                is_phase_pane: false,
                is_bode_overlay: false,
                has_complex: false,
                trace_indices,
            });
        }

        let base_title = pane.title.as_deref().unwrap_or("AC Bode");
        match pane.bode_mode {
            BodeDisplayMode::Overlay => {
                let mut traces = Vec::with_capacity(complex_entries.len() * 2);
                let mut trace_indices = Vec::with_capacity(complex_entries.len() * 2);
                for entry in &complex_entries {
                    let mut mag = TraceSpec::mag_db(entry.expr.clone());
                    mag.label = Some(format!("|{}| (dB)", entry.label));
                    mag.color = Some(entry.color);
                    mag.line_width = entry.line_width;
                    mag.line_style = entry.line_style;
                    mag.visible = entry.visible;
                    mag.plot_index = entry.plot_index;
                    traces.push(mag);
                    if entry.visible {
                        trace_indices.push(entry.trace_idx);
                    }

                    let mut ph = TraceSpec::phase_deg_overlay(entry.expr.clone());
                    ph.label = Some(format!("∠{} (deg)", entry.label));
                    ph.color = Some(entry.color);
                    ph.line_width = entry.line_width;
                    // Phase shares the magnitude's colour, so a solid trace keeps the overlay's
                    // dashes: they are all that tells the two curves apart.
                    if entry.line_style != LineStyle::Solid {
                        ph.line_style = entry.line_style;
                    }
                    ph.visible = entry.visible;
                    ph.plot_index = entry.plot_index;
                    traces.push(ph);
                    if entry.visible {
                        trace_indices.push(entry.trace_idx);
                    }
                }
                let mut ps = PaneSpec::new(traces);
                ps.title = Some(format!("{base_title} (Mag dB | Phase deg)"));
                ps.y_range = pane.y_range;
                ps.y_tick_step = pane.y_tick_step;
                ps.y_unit_override = Some("dB".to_owned());
                ps.right_y_range = pane.right_y_range;
                ps.right_y_tick_step = pane.right_y_tick_step;
                ps.right_y_unit_override = Some("deg".to_owned());
                ps.height_weight = pane.height_weight;
                pane_specs.push(ps);
                mappings.push(PaneMapping {
                    ui_pane_idx,
                    is_phase_pane: false,
                    is_bode_overlay: true,
                    has_complex: true,
                    trace_indices,
                });
            }
            BodeDisplayMode::Stacked => {
                let mut mag_traces = Vec::with_capacity(complex_entries.len());
                let mut phase_traces = Vec::with_capacity(complex_entries.len());
                let mut vis_indices = Vec::new();
                for entry in &complex_entries {
                    let mut mag = TraceSpec::mag_db(entry.expr.clone());
                    mag.label = Some(format!("|{}| (dB)", entry.label));
                    mag.color = Some(entry.color);
                    mag.line_width = entry.line_width;
                    mag.line_style = entry.line_style;
                    mag.visible = entry.visible;
                    mag.plot_index = entry.plot_index;
                    mag_traces.push(mag);

                    let mut ph = TraceSpec::phase_deg(entry.expr.clone());
                    ph.label = Some(format!("∠{} (deg)", entry.label));
                    ph.color = Some(entry.color);
                    ph.line_width = entry.line_width;
                    ph.line_style = entry.line_style;
                    ph.visible = entry.visible;
                    ph.plot_index = entry.plot_index;
                    phase_traces.push(ph);

                    if entry.visible {
                        vis_indices.push(entry.trace_idx);
                    }
                }
                let mut mag_pane = PaneSpec::new(mag_traces);
                mag_pane.title = Some(format!("{base_title} — Magnitude (dB)"));
                mag_pane.y_range = pane.y_range;
                mag_pane.y_tick_step = pane.y_tick_step;
                mag_pane.y_unit_override = Some("dB".to_owned());
                mag_pane.height_weight = (pane.height_weight * 0.5).max(0.2);
                pane_specs.push(mag_pane);
                mappings.push(PaneMapping {
                    ui_pane_idx,
                    is_phase_pane: false,
                    is_bode_overlay: false,
                    has_complex: true,
                    trace_indices: vis_indices.clone(),
                });

                let mut ph_pane = PaneSpec::new(phase_traces);
                ph_pane.title = Some(format!("{base_title} — Phase (deg)"));
                ph_pane.y_range = pane.right_y_range;
                ph_pane.y_tick_step = pane.right_y_tick_step;
                ph_pane.y_unit_override = Some("deg".to_owned());
                ph_pane.height_weight = (pane.height_weight * 0.5).max(0.2);
                pane_specs.push(ph_pane);
                mappings.push(PaneMapping {
                    ui_pane_idx,
                    is_phase_pane: true,
                    is_bode_overlay: false,
                    has_complex: true,
                    trace_indices: vis_indices,
                });
            }
            BodeDisplayMode::MagOnly | BodeDisplayMode::PhaseOnly => {
                let is_phase = pane.bode_mode == BodeDisplayMode::PhaseOnly;
                let mut traces = Vec::with_capacity(complex_entries.len());
                let mut vis_indices = Vec::new();
                for entry in &complex_entries {
                    let mut ts = if is_phase {
                        TraceSpec::phase_deg(entry.expr.clone())
                    } else {
                        TraceSpec::mag_db(entry.expr.clone())
                    };
                    ts.label = Some(if is_phase {
                        format!("∠{} (deg)", entry.label)
                    } else {
                        format!("|{}| (dB)", entry.label)
                    });
                    ts.color = Some(entry.color);
                    ts.line_width = entry.line_width;
                    ts.line_style = entry.line_style;
                    ts.visible = entry.visible;
                    ts.plot_index = entry.plot_index;
                    traces.push(ts);
                    if entry.visible {
                        vis_indices.push(entry.trace_idx);
                    }
                }
                let mut ps = PaneSpec::new(traces);
                ps.title = Some(if is_phase {
                    format!("{base_title} — Phase (deg)")
                } else {
                    format!("{base_title} — Magnitude (dB)")
                });
                ps.y_range = if is_phase {
                    pane.right_y_range
                } else {
                    pane.y_range
                };
                ps.y_tick_step = if is_phase {
                    pane.right_y_tick_step
                } else {
                    pane.y_tick_step
                };
                ps.y_unit_override = Some(if is_phase { "deg" } else { "dB" }.to_owned());
                ps.height_weight = pane.height_weight;
                pane_specs.push(ps);
                mappings.push(PaneMapping {
                    ui_pane_idx,
                    is_phase_pane: is_phase,
                    is_bode_overlay: false,
                    has_complex: true,
                    trace_indices: vis_indices,
                });
            }
        }
    }

    if pane_specs.is_empty() {
        return None;
    }

    let notes = note_specs(
        state,
        overlay_plots.first().and_then(|&i| dataset.plots.get(i)),
        &pane_specs,
    );
    let spec = PlotSpec {
        width: clamped_w,
        height: clamped_h,
        x_scale: state.x_scale_override,
        x_range: state.x_range,
        x_tick_step: state.x_tick_step,
        panes: pane_specs,
        notes,
        cursors: if state.cursors_enabled {
            Some((state.cursor_a, state.cursor_b))
        } else {
            None
        },
        theme,
        show_grid: state.show_grid,
        show_minor_grid: state.show_minor_grid,
        show_legend: state.show_legend,
        y_cursors: y_cursor_spec(state, &mappings),
        // A phone draws the axis labels inside the plot so it fills the page;
        // exports clear `phone.on` first and keep them outside.
        labels_inside: state.phone.on,
    };
    Some((spec, mappings))
}

/// Faint dashed copies of `traces` drawn from the previous run, which sits
/// after the dataset's own plots at `index`.
fn reference_traces(
    traces: &[(usize, TraceSpec)],
    reference: &Plot,
    index: usize,
) -> Vec<TraceSpec> {
    traces
        .iter()
        .filter(|(_, t)| t.visible && resolve_trace_signal(reference, &t.signal).is_ok())
        .map(|(_, t)| {
            let mut faint = t.clone();
            let name = t.label.clone().unwrap_or_else(|| t.signal.clone());
            faint.label = Some(format!("{name} (previous run)"));
            faint.color = t.color.map(|c| PlotColor { a: 110, ..c });
            faint.line_style = LineStyle::Dashed;
            faint.line_width = (t.line_width * 0.8).max(1.0);
            faint.plot_index = Some(index);
            faint
        })
        .collect()
}

/// Notes placed on the panes, one specification per note in the same order (a note that cannot be
/// placed gets a pane index that no pane has). A note on a trace follows the pane that shows the
/// trace and reads its Y value at the note's X, so it stays on the curve after a zoom or a rerun.
fn note_specs(state: &WaveformUiState, plot: Option<&Plot>, panes: &[PaneSpec]) -> Vec<NoteSpec> {
    let mut out = Vec::new();
    for note in &state.analysis.notes {
        match &note.anchor {
            NoteAnchor::Point { pane, x, y } => out.push(NoteSpec {
                text: note.text.clone(),
                pane: *pane,
                x: *x,
                y: *y,
                arrow: note.arrow,
            }),
            NoteAnchor::Trace { expr, x } => {
                let pane = panes.iter().position(|p| {
                    p.mode == PaneMode::Analog
                        && p.traces.iter().any(|t| t.visible && t.signal == *expr)
                });
                // In a phase pane the note sits on the phase, everywhere else on the curve itself.
                let on_phase = pane
                    .and_then(|i| panes.get(i))
                    .and_then(|p| p.traces.iter().find(|t| t.visible && t.signal == *expr))
                    .is_some_and(|t| t.projection == TraceProjection::PhaseDeg);
                let y = plot.and_then(|p| {
                    let (xs, ys, _) = real_trace(p, expr)?;
                    let phase = || match resolve_trace_signal(p, expr).ok()?.data {
                        SignalData::Complex(cs) => Some(cs.iter().map(|c| c.phase_deg()).collect()),
                        _ => None,
                    };
                    let ys = on_phase.then(phase).flatten().unwrap_or(ys);
                    value_at_x(&xs, &ys, *x)
                });
                out.push(NoteSpec {
                    text: note.text.clone(),
                    pane: pane.filter(|_| y.is_some()).unwrap_or(usize::MAX),
                    x: *x,
                    y: y.unwrap_or(0.0),
                    arrow: true,
                });
            }
        }
    }
    out
}

// The parts of the plot specification that the waveform extras add: X-Y and logic lane panes,
// sweep family colours and labels, and horizontal cursors.

pub fn special_pane_spec(pane: &WaveformPaneConfig) -> Option<(PaneSpec, Vec<usize>)> {
    if !matches!(pane.mode, PaneMode::Lanes { .. }) {
        return None;
    }
    let traces = pane
        .traces
        .iter()
        .map(|tr| {
            let mut ts = TraceSpec::real(tr.expr.clone());
            ts.label.clone_from(&tr.label);
            ts.color = tr.color;
            ts.line_width = tr.line_width;
            ts.line_style = tr.line_style;
            ts.visible = tr.visible;
            ts.bus.clone_from(&tr.bus);
            ts
        })
        .collect();
    let visible = pane
        .traces
        .iter()
        .enumerate()
        .filter(|(_, t)| t.visible)
        .map(|(i, _)| i)
        .collect();
    let mut ps = PaneSpec::new(traces);
    ps.title = pane.title.clone();
    ps.y_range = pane.y_range;
    ps.y_tick_step = pane.y_tick_step;
    ps.mode = pane.mode.clone();
    Some((ps, visible))
}

/// Colour, label tag and width change of the curve drawn from `plot_index` when the overlaid
/// runs form a sweep family. Curves other than the picked one are drawn faint.
pub fn family_style(
    family: &SweepFamily,
    palette: &ThemePalette,
    plot_index: usize,
    picked: Option<usize>,
) -> Option<(PlotColor, String, f32)> {
    let rank = family.rank_of(plot_index)?;
    let mut color = SweepFamily::color(palette, rank, family.members.len());
    let mut extra_width = 0.0;
    match picked {
        Some(p) if p == plot_index => extra_width = 1.0,
        Some(_) => color.a = 70,
        None => {}
    }
    Some((color, family.legend(rank)?, extra_width))
}

/// The horizontal cursors, on the first specification pane drawn for their pane.
pub fn y_cursor_spec(state: &WaveformUiState, mappings: &[PaneMapping]) -> Option<YCursorSpec> {
    let cursors = state.extras.y_cursors?;
    let pane = mappings
        .iter()
        .position(|m| m.ui_pane_idx == cursors.ui_pane)?;
    Some(YCursorSpec {
        pane,
        a: cursors.a,
        b: cursors.b,
    })
}
