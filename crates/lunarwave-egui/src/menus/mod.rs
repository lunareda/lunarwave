// SPDX-License-Identifier: GPL-3.0-or-later
//! Zone-aware right-click context menus for LunarWave panes, axes, and trace chips.

pub mod axis_form;
pub mod chrome;
pub mod controls;
pub mod shortcuts_help;
pub mod toolbar;

use egui::{Color32, CornerRadius, RichText, ScrollArea, Stroke, Vec2};
use lunarwave::{
    LineStyle, PaneMode, Plot, PlotColor, PlotTheme, Radix, ScaleMode, SignalData,
    resolve_trace_signal,
};

use crate::menus::controls::menu_button;
use crate::paint::text::section_heading_style;
use crate::state::dialog::AxisEditDialog;
use crate::state::{BodeDisplayMode, WaveformUiState};

/// Which interactive zone of the waveform canvas received a right-click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextZone {
    Pane(usize),
    LeftYAxis(usize),
    RightYAxis(usize),
    XAxis,
    TraceChip { pane_idx: usize, trace_idx: usize },
}

/// Render zone-aware right-click context menu for LunarWave panes, axes, and trace chips.
pub fn show_waveform_context_menu(
    ui: &mut egui::Ui,
    state: &mut WaveformUiState,
    plot: &Plot,
    zone: ContextZone,
) {
    crate::paint::text::ensure_text_styles(ui);
    match zone {
        ContextZone::TraceChip {
            pane_idx,
            trace_idx,
        } => {
            show_trace_context_menu(ui, state, pane_idx, trace_idx);
        }
        ContextZone::LeftYAxis(pane_idx) => {
            if let Some(pane) = state.panes.get(pane_idx).cloned() {
                ui.label(
                    RichText::new(format!("Left Y Axis (Pane {})", pane_idx + 1))
                        .text_style(section_heading_style()),
                );
                ui.separator();
                if ui.button("Edit Y-Axis Limits & Tick Step...").clicked() {
                    state.axis_dialog = Some(AxisEditDialog::for_left_y(
                        pane_idx,
                        pane.y_range,
                        pane.y_tick_step,
                        pane.y_scale,
                    ));
                    ui.close_menu();
                }
                let is_log = pane.y_scale == ScaleMode::Log10;
                if ui.selectable_label(is_log, "Logarithmic Y Scale").clicked() {
                    state.push_undo_snapshot();
                    if let Some(p) = state.panes.get_mut(pane_idx) {
                        p.y_scale = if is_log {
                            ScaleMode::Linear
                        } else {
                            ScaleMode::Log10
                        };
                        p.y_range = None;
                    }
                    ui.close_menu();
                }
                if ui.button("Autoscale Y").clicked() {
                    state.push_zoom_snapshot();
                    if let Some(p) = state.panes.get_mut(pane_idx) {
                        p.y_range = None;
                        p.y_tick_step = None;
                    }
                    ui.close_menu();
                }
            }
        }
        ContextZone::RightYAxis(pane_idx) => {
            if let Some(pane) = state.panes.get(pane_idx).cloned() {
                ui.label(
                    RichText::new(format!("Right Y Axis (Pane {})", pane_idx + 1))
                        .text_style(section_heading_style()),
                );
                ui.separator();
                if ui.button("Edit Right Y-Axis Limits & Step...").clicked() {
                    state.axis_dialog = Some(AxisEditDialog::for_right_y(
                        pane_idx,
                        pane.right_y_range,
                        pane.right_y_tick_step,
                    ));
                    ui.close_menu();
                }
                if ui.button("Autoscale Right Y").clicked() {
                    state.push_zoom_snapshot();
                    if let Some(p) = state.panes.get_mut(pane_idx) {
                        p.right_y_range = None;
                        p.right_y_tick_step = None;
                    }
                    ui.close_menu();
                }
            }
        }
        ContextZone::XAxis => {
            ui.label(RichText::new("X Axis").text_style(section_heading_style()));
            ui.separator();
            let eff_scale = state.x_scale_override.unwrap_or(plot.default_x_scale);
            if ui.button("Edit X-Axis Limits & Tick Step...").clicked() {
                state.axis_dialog = Some(AxisEditDialog::for_x_axis(
                    state.x_range,
                    state.x_tick_step,
                    eff_scale,
                ));
                ui.close_menu();
            }
            let is_log = eff_scale == ScaleMode::Log10;
            if ui.selectable_label(is_log, "Logarithmic X Scale").clicked() {
                state.push_undo_snapshot();
                state.x_scale_override = Some(if is_log {
                    ScaleMode::Linear
                } else {
                    ScaleMode::Log10
                });
                state.x_range = None;
                ui.close_menu();
            }
            if ui.button("Fit X Axis").clicked() {
                state.push_zoom_snapshot();
                state.x_range = None;
                state.x_tick_step = None;
                for pane in &mut state.panes {
                    pane.own_x_range = None;
                }
                ui.close_menu();
            }
        }
        ContextZone::Pane(pane_idx) => {
            show_pane_context_menu(ui, state, plot, pane_idx);
        }
    }
}

fn show_trace_context_menu(
    ui: &mut egui::Ui,
    state: &mut WaveformUiState,
    pane_idx: usize,
    trace_idx: usize,
) {
    let Some(trace) = state
        .panes
        .get(pane_idx)
        .and_then(|p| p.traces.get(trace_idx))
        .cloned()
    else {
        return;
    };
    ui.label(RichText::new(trace.display_name()).text_style(section_heading_style()));
    ui.separator();

    if ui.button("Attach Cursor A").clicked() {
        state.attach_cursor("A", &trace.expr);
        ui.close_menu();
    }
    if ui.button("Attach Cursor B").clicked() {
        state.attach_cursor("B", &trace.expr);
        ui.close_menu();
    }
    show_ungroup_bus(ui, state, pane_idx, trace_idx);
    ui.separator();

    ui.label("Trace Color");
    ui.horizontal(|ui| {
        let palette = PlotTheme::HighContrastDark.palette().trace_colors;
        for c in palette {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::click());
            let selected = trace.color == Some(c);
            ui.painter().rect(
                rect,
                CornerRadius::same(3),
                Color32::from_rgb(c.r, c.g, c.b), // ui-components: allow: trace colour swatch
                Stroke::new(
                    if selected { 2.0_f32 } else { 1.0_f32 },
                    if selected {
                        ui.visuals().strong_text_color()
                    } else {
                        ui.visuals().widgets.noninteractive.bg_stroke.color
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if resp.clicked() {
                state.push_undo_snapshot();
                if let Some(tr) = state
                    .panes
                    .get_mut(pane_idx)
                    .and_then(|p| p.traces.get_mut(trace_idx))
                {
                    tr.color = Some(c);
                }
                ui.close_menu();
            }
        }
        let current = trace.color.unwrap_or(PlotColor::rgb(200, 200, 200));
        let mut rgb = [current.r, current.g, current.b];
        if ui
            .color_edit_button_srgb(&mut rgb)
            .on_hover_text("Any colour")
            .changed()
        {
            state.push_gesture_snapshot(ui.input(|i| i.time));
            if let Some(tr) = state
                .panes
                .get_mut(pane_idx)
                .and_then(|p| p.traces.get_mut(trace_idx))
            {
                tr.color = Some(PlotColor::rgb(rgb[0], rgb[1], rgb[2]));
            }
        }
        if ui
            .small_button("Auto")
            .on_hover_text("Reset to the theme's colour")
            .clicked()
        {
            state.push_undo_snapshot();
            if let Some(tr) = state
                .panes
                .get_mut(pane_idx)
                .and_then(|p| p.traces.get_mut(trace_idx))
            {
                tr.color = None;
            }
            ui.close_menu();
        }
    });

    menu_button(ui, "Line Width", |ui| {
        for w in [1.0_f32, 1.6, 2.4, 3.2] {
            let sel = (trace.line_width - w).abs() < 0.15;
            if ui.selectable_label(sel, format!("{w:.1} px")).clicked() {
                state.push_undo_snapshot();
                if let Some(tr) = state
                    .panes
                    .get_mut(pane_idx)
                    .and_then(|p| p.traces.get_mut(trace_idx))
                {
                    tr.line_width = w;
                }
                ui.close_menu();
            }
        }
    });

    menu_button(ui, "Line Style", |ui| {
        for (st, name) in [
            (LineStyle::Solid, "Solid"),
            (LineStyle::Dashed, "Dashed"),
            (LineStyle::Dotted, "Dotted"),
        ] {
            if ui.selectable_label(trace.line_style == st, name).clicked() {
                state.push_undo_snapshot();
                if let Some(tr) = state
                    .panes
                    .get_mut(pane_idx)
                    .and_then(|p| p.traces.get_mut(trace_idx))
                {
                    tr.line_style = st;
                }
                ui.close_menu();
            }
        }
    });

    let vis_label = if trace.visible {
        "Hide Trace"
    } else {
        "Show Trace"
    };
    if ui.button(vis_label).clicked() {
        state.push_undo_snapshot();
        if let Some(tr) = state
            .panes
            .get_mut(pane_idx)
            .and_then(|p| p.traces.get_mut(trace_idx))
        {
            tr.visible = !tr.visible;
        }
        ui.close_menu();
    }

    if ui.button("Edit Expression / Label...").clicked() {
        state.axis_dialog = Some(AxisEditDialog::for_edit_trace(pane_idx, trace_idx, &trace));
        ui.close_menu();
    }

    let pane_count = state.panes.len();
    menu_button(ui, "Move to Pane", |ui| {
        if ui.button("New Pane").clicked() {
            state.move_trace_to_new_pane(pane_idx, trace_idx, pane_count, false);
            ui.close_menu();
        }
        for target_idx in 0..pane_count {
            if target_idx == pane_idx {
                continue;
            }
            if ui.button(format!("Pane {}", target_idx + 1)).clicked() {
                state.move_trace(pane_idx, trace_idx, target_idx, None);
                ui.close_menu();
            }
        }
    });

    ui.separator();
    if ui.button("Remove Trace").clicked() {
        state.remove_trace(pane_idx, trace_idx);
        ui.close_menu();
    }
}

fn show_pane_context_menu(
    ui: &mut egui::Ui,
    state: &mut WaveformUiState,
    plot: &Plot,
    pane_idx: usize,
) {
    ui.label(RichText::new(format!("Pane {}", pane_idx + 1)).text_style(section_heading_style()));
    ui.separator();

    if ui.button("Add Trace / Expression...").clicked() {
        state.axis_dialog = Some(AxisEditDialog::for_add_expr(Some(pane_idx)));
        ui.close_menu();
    }
    if ui.button("Add New Pane").clicked() {
        state.add_empty_pane();
        ui.close_menu();
    }
    if ui.button("Delete Pane").clicked() {
        state.delete_pane(pane_idx);
        ui.close_menu();
    }
    if ui.button("Clear Pane").clicked() {
        state.clear_pane(pane_idx);
        ui.close_menu();
    }
    show_pane_mode_menu(ui, state, plot, pane_idx);
    ui.separator();

    if ui.button("Zoom to Fit [F]").clicked() {
        state.reset_all_zoom();
        ui.close_menu();
    }
    if ui
        .add_enabled(state.can_undo(), egui::Button::new("Undo"))
        .clicked()
    {
        state.undo();
        ui.close_menu();
    }
    if ui
        .add_enabled(state.can_redo(), egui::Button::new("Redo"))
        .clicked()
    {
        state.redo();
        ui.close_menu();
    }

    let has_complex = state.panes.get(pane_idx).is_some_and(|p| {
        p.traces
            .iter()
            .any(|t| resolve_trace_signal(plot, &t.expr).is_ok_and(|s| s.data.is_complex()))
    });
    if has_complex && let Some(current_mode) = state.panes.get(pane_idx).map(|p| p.bode_mode) {
        menu_button(ui, "Bode Display", |ui| {
            for (mode, label) in [
                (BodeDisplayMode::Overlay, "Overlay (Dual-Axis)"),
                (BodeDisplayMode::Stacked, "Stacked (Mag + Phase)"),
                (BodeDisplayMode::MagOnly, "Magnitude Only (dB)"),
                (BodeDisplayMode::PhaseOnly, "Phase Only (deg)"),
            ] {
                if ui.selectable_label(current_mode == mode, label).clicked() {
                    if current_mode != mode {
                        state.push_undo_snapshot();
                    }
                    if let Some(pane) = state.panes.get_mut(pane_idx) {
                        pane.bode_mode = mode;
                        pane.y_range = None;
                        pane.right_y_range = None;
                    }
                    ui.close_menu();
                }
            }
        });
    }

    ui.separator();
    if ui
        .selectable_label(state.show_grid, "Show Major Grid")
        .clicked()
    {
        state.show_grid = !state.show_grid;
        ui.close_menu();
    }
    if ui
        .selectable_label(state.show_minor_grid, "Show Minor Grid")
        .clicked()
    {
        state.show_minor_grid = !state.show_minor_grid;
        ui.close_menu();
    }
    if ui
        .selectable_label(state.cursors_enabled, "Show Cursors")
        .clicked()
    {
        state.push_undo_snapshot();
        if state.cursors_enabled {
            state.cursors_enabled = false;
        } else {
            state.enable_cursors(plot);
        }
        ui.close_menu();
    }
    show_y_cursor_toggle(ui, state);
}

// Context menu entries for the waveform extras: how a pane is shown, bus grouping and the
// horizontal cursors.

const XY_MENU_HEIGHT: f32 = 240.0;

/// Entries for a pane: show it as traces, an X-Y plot or logic lanes, its radix and buses.
pub fn show_pane_mode_menu(
    ui: &mut egui::Ui,
    state: &mut WaveformUiState,
    plot: &Plot,
    pane_idx: usize,
) {
    crate::paint::text::ensure_text_styles(ui);
    let Some(mode) = state.panes.get(pane_idx).map(|p| p.mode.clone()) else {
        return;
    };
    menu_button(ui, "Show Pane As", |ui| {
        if ui
            .selectable_label(mode == PaneMode::Analog, "Traces Against X")
            .clicked()
        {
            state.set_pane_mode(pane_idx, PaneMode::Analog);
            ui.close_menu();
        }
        menu_button(ui, "X-Y Against", |ui| {
            ScrollArea::vertical()
                .max_height(XY_MENU_HEIGHT)
                .show(ui, |ui| {
                    let real = plot.signals.iter().enumerate().filter(|(i, s)| {
                        *i != plot.x_index && matches!(s.data, SignalData::Real(_))
                    });
                    for (_, sig) in real {
                        let on =
                            matches!(&mode, PaneMode::Xy { x_signal } if *x_signal == sig.name);
                        if ui.selectable_label(on, &sig.name).clicked() {
                            state.set_pane_mode(
                                pane_idx,
                                PaneMode::Xy {
                                    x_signal: sig.name.clone(),
                                },
                            );
                            ui.close_menu();
                        }
                    }
                });
        });
        let is_lanes = matches!(mode, PaneMode::Lanes { .. });
        if ui.selectable_label(is_lanes, "Logic Lanes").clicked() {
            state.set_pane_mode(
                pane_idx,
                PaneMode::Lanes {
                    radix: Radix::default(),
                },
            );
            ui.close_menu();
        }
    });

    if let PaneMode::Lanes { radix } = mode {
        menu_button(ui, "Bus Values In", |ui| {
            for choice in Radix::ALL {
                if ui
                    .selectable_label(radix == choice, choice.label())
                    .clicked()
                {
                    state.set_lane_radix(pane_idx, choice);
                    ui.close_menu();
                }
            }
        });
        let groupable = state.panes.get(pane_idx).is_some_and(|p| {
            p.traces
                .iter()
                .filter(|t| t.visible && t.bus.is_empty())
                .count()
                >= 2
        });
        if ui
            .add_enabled(
                groupable,
                egui::Button::new("Group Visible Lanes Into a Bus"),
            )
            .clicked()
        {
            state.group_lanes_into_bus(pane_idx);
            ui.close_menu();
        }
        // A bus lane opens this menu, not the trace menu, so its ungroup lives here too.
        let buses: Vec<(usize, String)> = state
            .panes
            .get(pane_idx)
            .map(|p| {
                p.traces
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| !t.bus.is_empty())
                    .map(|(i, t)| (i, t.label.clone().unwrap_or_else(|| t.expr.clone())))
                    .collect()
            })
            .unwrap_or_default();
        // Highest index first, so each split leaves the others' indices as they were.
        for (trace_idx, name) in buses.into_iter().rev() {
            if ui.button(format!("Ungroup {name}")).clicked() {
                state.ungroup_bus(pane_idx, trace_idx);
                ui.close_menu();
            }
            if ui.button(format!("Reverse Bit Order of {name}")).clicked() {
                state.reverse_bus_bits(pane_idx, trace_idx);
                ui.close_menu();
            }
        }
    }
}

/// The toggle for the horizontal cursors.
pub fn show_y_cursor_toggle(ui: &mut egui::Ui, state: &mut WaveformUiState) {
    if ui
        .selectable_label(state.extras.y_cursors.is_some(), "Show Horizontal Cursors")
        .clicked()
    {
        state.toggle_y_cursors();
        ui.close_menu();
    }
}

/// The entry that splits a bus lane back into its bits.
pub fn show_ungroup_bus(
    ui: &mut egui::Ui,
    state: &mut WaveformUiState,
    pane_idx: usize,
    trace_idx: usize,
) {
    crate::paint::text::ensure_text_styles(ui);
    let is_bus = state
        .panes
        .get(pane_idx)
        .and_then(|p| p.traces.get(trace_idx))
        .is_some_and(|t| !t.bus.is_empty());
    if is_bus && ui.button("Ungroup Bus").clicked() {
        state.ungroup_bus(pane_idx, trace_idx);
        ui.close_menu();
    }
    if is_bus && ui.button("Reverse Bit Order").clicked() {
        state.reverse_bus_bits(pane_idx, trace_idx);
        ui.close_menu();
    }
}
