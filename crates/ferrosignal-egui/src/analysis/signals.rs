// SPDX-License-Identifier: GPL-3.0-or-later
//! The signal browser: every signal of the active plot, grouped by its place in the circuit
//! hierarchy, with a filter and keyboard navigation. A click shows or hides a signal; `+` puts
//! it in a pane of its own.

use std::collections::BTreeMap;

use egui::{Key, RichText, Ui};
use ferrosignal::Plot;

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
            .hint_text("Filter signals... (/)")
            .desired_width((ui.available_width() - 4.0).max(80.0)),
    );
    if wf.extras.focus_signal_filter {
        filter.request_focus();
        wf.extras.focus_signal_filter = false;
    }
    sink.register_rect("waveform.signal_filter", filter.rect);
    let names = filtered_signal_names(plot, &wf.signal_filter);
    if names.is_empty() {
        wf.extras.signal_highlight = 0;
        ui.label(
            RichText::new("No signals match the filter.")
                .small()
                .color(chrome.text_muted),
        );
        return;
    }
    if wf.extras.signal_highlight >= names.len() {
        wf.extras.signal_highlight = names.len().saturating_sub(1);
    }

    let filter_focused = filter.has_focus();
    let grouped = group_by_hierarchy(&names);
    let ordered: Vec<&str> = grouped
        .iter()
        .flat_map(|(_, m)| m.iter().copied())
        .collect();
    // egui's single-line TextEdit surrenders focus on Enter, so `filter.lost_focus()` is true on
    // that frame rather than `filter.has_focus()`.
    let enter_on_filter =
        (filter_focused || filter.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
    let mut highlight_moved = false;
    if (filter_focused || enter_on_filter) && !ordered.is_empty() {
        let (down, up, shift) = ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.modifiers.shift,
            )
        });
        if down {
            wf.extras.signal_highlight = (wf.extras.signal_highlight + 1) % ordered.len();
            highlight_moved = true;
        } else if up {
            wf.extras.signal_highlight = wf
                .extras
                .signal_highlight
                .checked_sub(1)
                .unwrap_or(ordered.len() - 1);
            highlight_moved = true;
        }
        if enter_on_filter && let Some(&picked) = ordered.get(wf.extras.signal_highlight) {
            let digital = plot.digital_traces().any(|t| t.name == picked);
            if digital {
                wf.toggle_digital_trace(picked, shift);
            } else {
                wf.toggle_trace(picked, shift);
            }
            filter.request_focus();
        }
    }
    let highlighted_name = (filter_focused || enter_on_filter)
        .then(|| ordered.get(wf.extras.signal_highlight).copied())
        .flatten();

    egui::ScrollArea::vertical()
        .id_salt("waveform_signal_list")
        .max_height((height - 40.0).max(40.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (group, members) in grouped {
                if group.is_empty() {
                    for name in members {
                        let hl = highlighted_name == Some(name);
                        signal_row(wf, ui, sink, plot, name, hl, hl && highlight_moved);
                    }
                } else {
                    egui::CollapsingHeader::new(group)
                        .id_salt(("waveform_sig_group", group))
                        .default_open(true)
                        .show(ui, |ui| {
                            for name in members {
                                let hl = highlighted_name == Some(name);
                                signal_row(wf, ui, sink, plot, name, hl, hl && highlight_moved);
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
    highlighted: bool,
    scroll_into_view: bool,
) {
    // A digital trace read from a dump shows only in logic lanes.
    let digital = plot.digital_traces().any(|t| t.name == name);
    let active = wf.contains_trace(name);
    ui.horizontal(|ui| {
        let mut resp = ui
            .selectable_label(active, leaf_name(name))
            .interact(egui::Sense::click_and_drag())
            .on_hover_text(format!(
                "{name}\nDrag onto a pane, or Shift-click for a new pane"
            ));
        if highlighted {
            resp = resp.highlight();
            if scroll_into_view {
                resp.scroll_to_me(None);
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(pos) = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| resp.interact_pointer_pos())
        {
            wf.extras.dragging_trace = Some(crate::state::overlays::TraceDrag::from_browser(
                name, digital, pos,
            ));
        }
        if resp.clicked() {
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
        sink.register_rect(&format!("waveform.sig.{name}"), resp.rect);
    });
}
