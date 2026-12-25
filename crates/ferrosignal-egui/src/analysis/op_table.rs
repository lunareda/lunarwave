// SPDX-License-Identifier: GPL-3.0-or-later
//! The DC operating point as a table: a plot with one point is shown as node voltages,
//! currents and other quantities, with a filter, instead of a plot of flat lines.

use egui::{Align, Layout, RichText, Ui};
use ferrosignal::{Plot, Signal, SignalData, format_si};

use crate::menus::chrome::{ControlSink, WaveChrome};
use crate::menus::controls::INPUT_MARGIN;
use crate::paint::text::{panel_title_style, section_heading_style};
use crate::state::WaveformUiState;

/// The rows of an operating point, split into voltages, currents and the rest.
#[derive(Debug, Default)]
pub struct OpGroups<'a> {
    pub voltages: Vec<&'a Signal>,
    pub currents: Vec<&'a Signal>,
    pub others: Vec<&'a Signal>,
}

impl OpGroups<'_> {
    /// How many rows there are in all.
    #[must_use]
    pub fn len(&self) -> usize {
        self.voltages.len() + self.currents.len() + self.others.len()
    }

    /// No rows at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Sort `plot`'s signals whose names contain `filter` (any case) into [`OpGroups`].
#[must_use]
pub fn op_groups<'a>(plot: &'a Plot, filter: &str) -> OpGroups<'a> {
    let query = filter.trim().to_ascii_lowercase();
    let mut groups = OpGroups::default();
    for sig in &plot.signals {
        let lower = sig.name.to_ascii_lowercase();
        if !query.is_empty() && !lower.contains(&query) {
            continue;
        }
        if lower.starts_with("v(") {
            groups.voltages.push(sig);
        } else if lower.starts_with("i(") || (lower.starts_with('@') && lower.contains("[i")) {
            groups.currents.push(sig);
        } else if sig.name != "op" && !lower.eq("sweep") {
            groups.others.push(sig);
        }
    }
    groups
}

/// The value of a one-point signal as text.
#[must_use]
pub fn op_value_text(sig: &Signal) -> String {
    match &sig.data {
        SignalData::Real(vs) => vs
            .first()
            .map_or_else(|| "—".to_owned(), |&v| format_si(v, &sig.unit, 4)),
        SignalData::Complex(cs) => cs.first().map_or_else(
            || "—".to_owned(),
            |c| format!("{:.2} dB / {:.1}°", c.magnitude_db(), c.phase_deg()),
        ),
        SignalData::Digital(_) => sig
            .data
            .real_at(0)
            .map_or_else(|| "—".to_owned(), |v| format!("{v:.0}")),
    }
}

/// Draw the operating point table of `plot`. "Plot lines" switches the viewer to the plot.
pub fn show_op_table(
    wf: &mut WaveformUiState,
    ui: &mut Ui,
    plot: &Plot,
    chrome: &WaveChrome,
    sink: &mut dyn ControlSink,
) {
    crate::paint::text::ensure_text_styles(ui);
    let groups = op_groups(plot, &wf.op_filter);
    let narrow = ui.available_width() < 520.0;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("DC Operating Point")
                .text_style(panel_title_style())
                .color(chrome.text_primary),
        );
        ui.label(
            RichText::new(format!("({} signals)", groups.len()))
                .small()
                .color(chrome.text_muted),
        );
        if !narrow {
            ui.separator();
            filter_box(ui, sink, 160.0, &mut wf.op_filter);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button = ui
                .button("Plot lines")
                .on_hover_text("Show the DC levels as horizontal lines");
            if button.clicked() {
                wf.op_show_as_plot = true;
            }
            sink.register_rect("waveform.op.plot_lines", button.rect);
        });
    });
    if narrow {
        let width = ui.available_width();
        filter_box(ui, sink, width, &mut wf.op_filter);
    }
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("waveform_op_table_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            op_group(ui, chrome, "Node voltages", &groups.voltages);
            op_group(ui, chrome, "Branch and device currents", &groups.currents);
            op_group(ui, chrome, "Power and other quantities", &groups.others);
            if groups.is_empty() {
                ui.label(
                    RichText::new("No matching operating point quantities.")
                        .small()
                        .color(chrome.text_muted),
                );
            }
        });
}

fn filter_box(ui: &mut Ui, sink: &mut dyn ControlSink, width: f32, filter: &mut String) {
    let resp = ui.add(
        egui::TextEdit::singleline(filter)
            .margin(INPUT_MARGIN)
            .hint_text("Filter nodes and devices...")
            .desired_width(width),
    );
    sink.register_rect("waveform.op.filter", resp.rect);
}

fn op_group(ui: &mut Ui, chrome: &WaveChrome, heading: &str, signals: &[&Signal]) {
    if signals.is_empty() {
        return;
    }
    ui.add_space(4.0);
    ui.label(
        RichText::new(heading)
            .text_style(section_heading_style())
            .color(chrome.accent),
    );
    egui::Grid::new(heading)
        .num_columns(2)
        .striped(true)
        .min_col_width(120.0)
        .spacing([18.0, 4.0])
        .show(ui, |ui| {
            for sig in signals {
                ui.label(
                    RichText::new(&sig.name)
                        .monospace()
                        .color(chrome.text_primary),
                );
                ui.label(
                    RichText::new(op_value_text(sig))
                        .monospace()
                        .color(chrome.text_primary),
                );
                ui.end_row();
            }
        });
}
