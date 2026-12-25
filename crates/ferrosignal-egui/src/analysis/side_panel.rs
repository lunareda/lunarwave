// SPDX-License-Identifier: GPL-3.0-or-later
//! The side panel beside the plot: a row of tabs (signals, statistics, cursors, measurements,
//! spectrum and notes) over the chosen tab.

use egui::Ui;
use ferrosignal::WaveformDataset;

use crate::analysis::drawer::{
    TabCtx, show_cursors_tab, show_measure_tab, show_notes_tab, show_spectrum_tab,
};
use crate::analysis::readouts::show_stats_tab;
use crate::analysis::signals::show_signal_browser;
use crate::menus::chrome::{ControlSink, WaveChrome};
use crate::state::{WaveformSideTab, WaveformUiState};

/// The tabs of the side panel with their labels, in the order shown.
pub const SIDE_TABS: [(WaveformSideTab, &str); 6] = [
    (WaveformSideTab::Signals, "Signals"),
    (WaveformSideTab::Measurements, "Stats"),
    (WaveformSideTab::Cursors, "Cursors"),
    (WaveformSideTab::Measure, "Measure"),
    (WaveformSideTab::Spectrum, "Spectrum"),
    (WaveformSideTab::Notes, "Notes"),
];

/// Draw the side panel, `width` by `height` points: the tab row and the open tab.
pub fn show_side_panel(
    wf: &mut WaveformUiState,
    ui: &mut Ui,
    dataset: &WaveformDataset,
    chrome: &WaveChrome,
    sink: &mut dyn ControlSink,
    width: f32,
    height: f32,
) {
    let shown = ui.vertical(|ui| {
        ui.set_width(width);
        ui.set_height(height);
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in SIDE_TABS {
                let resp = ui.selectable_label(wf.sidebar_tab == tab, label);
                if resp.clicked() {
                    wf.sidebar_tab = tab;
                }
                sink.register_rect(
                    &format!("waveform.side_tab.{}", label.to_lowercase()),
                    resp.rect,
                );
            }
        });
        ui.separator();
        let tab = wf.sidebar_tab;
        // What is left below the tab row; the panel's own height is already set.
        let used = ui.cursor().top() - ui.max_rect().top();
        let remaining = (height - used).max(60.0);
        show_side_tab(wf, ui, dataset, chrome, sink, tab, width, remaining);
    });
    sink.register_rect("waveform.side_drawer", shown.response.rect);
}

/// One tab of the side panel, `width` by `height`: in the panel, or in a sheet on a phone.
#[allow(clippy::too_many_arguments)]
pub fn show_side_tab(
    wf: &mut WaveformUiState,
    ui: &mut Ui,
    dataset: &WaveformDataset,
    chrome: &WaveChrome,
    sink: &mut dyn ControlSink,
    tab: WaveformSideTab,
    width: f32,
    height: f32,
) {
    let active = wf
        .active_plot_idx
        .min(dataset.plots.len().saturating_sub(1));
    let Some(plot) = dataset.plots.get(active) else {
        return;
    };
    let ctx = TabCtx {
        theme: chrome,
        dataset,
        width,
        height,
    };
    match tab {
        WaveformSideTab::Signals => show_signal_browser(wf, ui, plot, chrome, sink, height),
        WaveformSideTab::Measurements => show_stats_tab(wf, ui, chrome, dataset, height),
        WaveformSideTab::Cursors => show_cursors_tab(wf, ui, &ctx, sink),
        WaveformSideTab::Measure => show_measure_tab(wf, ui, &ctx, sink),
        WaveformSideTab::Spectrum => show_spectrum_tab(wf, ui, &ctx, sink),
        WaveformSideTab::Notes => show_notes_tab(wf, ui, &ctx, sink),
    }
}
