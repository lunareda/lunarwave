// SPDX-License-Identifier: GPL-3.0-or-later
//! The signal browser: every signal of the active plot, grouped by its place in the circuit
//! hierarchy, with a filter. A click shows or hides a signal; `+` puts it in a pane of its own.

use std::collections::BTreeMap;

use egui::{RichText, Ui};
use ferrowave::Plot;

use crate::menus::chrome::{ControlSink, WaveChrome};
use crate::menus::controls::INPUT_MARGIN;
use crate::state::WaveformUiState;

/// The hierarchy path of a simulator signal name: `v(x1.x2.out)` sits under `x1.x2`.
#[must_use]
pub fn hierarchy_of(name: &str) -> &str {
    let inner = name
        .find('(')
        .and_then(|open| {
            name.strip_suffix(')')
                .and_then(|n| n.get(open.saturating_add(1)..))
        })
        .unwrap_or(name);
    inner
        .rfind('.')
        .and_then(|dot| inner.get(..dot))
        .unwrap_or("")
}

/// The name without its hierarchy path: `v(x1.out)` becomes `v(out)`.
#[must_use]
pub fn leaf_name(name: &str) -> String {
    let group = hierarchy_of(name);
    if group.is_empty() {
        return name.to_owned();
    }
    name.replacen(&format!("{group}."), "", 1)
}

/// Signals grouped by their hierarchy path, top-level signals first, groups in name order.
#[must_use]
pub fn group_by_hierarchy<'a>(names: &[&'a str]) -> Vec<(&'a str, Vec<&'a str>)> {
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for &name in names {
        groups.entry(hierarchy_of(name)).or_default().push(name);
    }
    groups.into_iter().collect()
}

/// The names of `plot`'s signals other than its X axis, then its digital traces, that contain
/// `filter` (any case).
#[must_use]
pub fn filtered_signal_names<'a>(plot: &'a Plot, filter: &str) -> Vec<&'a str> {
    let query = filter.trim().to_ascii_lowercase();
    plot.signals
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != plot.x_index)
        .map(|(_, s)| s.name.as_str())
        .chain(plot.digital_traces().map(|t| t.name.as_str()))
        .filter(|n| query.is_empty() || n.to_ascii_lowercase().contains(&query))
        .collect()
}

/// Draw the signal browser for `plot`, `height` points tall.
pub fn show_signal_browser(
    wf: &mut WaveformUiState,
    ui: &mut Ui,
    plot: &Plot,
    chrome: &WaveChrome,
    sink: &mut dyn ControlSink,
    height: f32,
) {
    crate::paint::text::ensure_text_styles(ui);
    let filter = ui.add(
        egui::TextEdit::singleline(&mut wf.signal_filter)
            .margin(INPUT_MARGIN)
            .hint_text("Filter signals...")
            .desired_width((ui.available_width() - 4.0).max(80.0)),
    );
    sink.register_rect("waveform.signal_filter", filter.rect);
    let names = filtered_signal_names(plot, &wf.signal_filter);
    if names.is_empty() {
        ui.label(
            RichText::new("No signals match the filter.")
                .small()
                .color(chrome.text_muted),
        );
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("waveform_signal_list")
        .max_height((height - 40.0).max(40.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (group, members) in group_by_hierarchy(&names) {
                if group.is_empty() {
                    for name in members {
                        signal_row(wf, ui, sink, plot, name);
                    }
                } else {
                    egui::CollapsingHeader::new(group)
                        .id_salt(("waveform_sig_group", group))
                        .default_open(true)
                        .show(ui, |ui| {
                            for name in members {
                                signal_row(wf, ui, sink, plot, name);
                            }
                        });
                }
            }
        });
}

fn signal_row(
    wf: &mut WaveformUiState,
    ui: &mut Ui,
    sink: &mut dyn ControlSink,
    plot: &Plot,
    name: &str,
) {
    // A digital trace read from a dump shows only in logic lanes.
    let digital = plot.digital_traces().any(|t| t.name == name);
    let active = wf.contains_trace(name);
    ui.horizontal(|ui| {
        let row = ui
            .selectable_label(active, leaf_name(name))
            .on_hover_text(format!("{name}\nShift-click: show in a new pane"));
        if row.clicked() {
            let shift = ui.input(|i| i.modifiers.shift);
            if digital {
                wf.toggle_digital_trace(name, shift);
            } else {
                wf.toggle_trace(name, shift);
            }
        }
        if ui
            .small_button("+")
            .on_hover_text("Show in a new pane")
            .clicked()
        {
            if digital {
                wf.toggle_digital_trace(name, true);
            } else {
                wf.add_pane_for(name);
            }
        }
        sink.register_rect(&format!("waveform.sig.{name}"), row.rect);
    });
}
