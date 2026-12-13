// SPDX-License-Identifier: GPL-3.0-or-later
//! Context menu entries for the waveform extras: how a pane is shown, bus grouping and the
//! horizontal cursors.

use egui::ScrollArea;
use ferrowave::{PaneMode, Plot, Radix, SignalData};

use crate::controls::menu_button;
use crate::state::WaveformUiState;

/// Most signals listed in the X-Y menu before it scrolls.
const XY_MENU_HEIGHT: f32 = 240.0;

/// Entries for a pane: show it as traces, an X-Y plot or logic lanes, its radix and buses.
pub fn show_pane_mode_menu(
    ui: &mut egui::Ui,
    state: &mut WaveformUiState,
    plot: &Plot,
    pane_idx: usize,
) {
    crate::text::ensure_text_styles(ui);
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
    crate::text::ensure_text_styles(ui);
    let is_bus = state
        .panes
        .get(pane_idx)
        .and_then(|p| p.traces.get(trace_idx))
        .is_some_and(|t| !t.bus.is_empty());
    if is_bus && ui.button("Ungroup Bus").clicked() {
        state.ungroup_bus(pane_idx, trace_idx);
        ui.close_menu();
    }
}
