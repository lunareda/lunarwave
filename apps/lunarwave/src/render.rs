// SPDX-License-Identifier: GPL-3.0-or-later
//! Pictures and tables of a view without a window: the app's Export menu and the
//! `lunarwave render` command both come here.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use lunarwave::{
    PlotSpec, PlotTheme, WaveformDataset, render_multi_plot_png, render_multi_plot_svg,
    resolve_trace_signal,
};
use lunarwave_egui::analysis::export_csv::visible_traces_csv;
use lunarwave_egui::spec::build_active_plot_spec;
use lunarwave_egui::{WaveformPaneConfig, WaveformTraceConfig, WaveformUiState};

use crate::formats::open_dataset;
use crate::settings::AppTheme;

/// Size of an exported picture when none is given.
pub const DEFAULT_SIZE: (u32, u32) = (1280, 720);

/// What an exported file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    Svg,
    Png,
    Csv,
}

impl ExportKind {
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Png => "png",
            Self::Csv => "csv",
        }
    }

    /// The kind an output file name asks for.
    #[must_use]
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
        [Self::Svg, Self::Png, Self::Csv]
            .into_iter()
            .find(|k| k.extension() == ext)
    }
}

/// The bytes of `wf`'s view of `dataset` as `kind`, every pane included.
pub fn export_view(
    dataset: &WaveformDataset,
    wf: &WaveformUiState,
    kind: ExportKind,
    theme: PlotTheme,
    size: (u32, u32),
) -> Result<Vec<u8>, String> {
    if kind == ExportKind::Csv {
        return visible_traces_csv(dataset, wf)
            .map(String::into_bytes)
            .ok_or_else(|| "No real-valued traces to export as CSV.".to_owned());
    }
    let active = wf
        .active_plot_idx
        .min(dataset.plots.len().saturating_sub(1));
    let mut all = wf.clone();
    // A phone shows one pane; a file gets them all.
    all.phone.on = false;
    let mut spec = build_active_plot_spec(dataset, &all, size.0, size.1, theme)
        .ok_or_else(|| "No traces to export.".to_owned())?;
    drop_reference_traces(&mut spec, dataset.plots.len());
    match kind {
        ExportKind::Svg => render_multi_plot_svg(dataset, active, &spec).map(String::into_bytes),
        _ => render_multi_plot_png(dataset, active, &spec),
    }
    .map_err(|e| format!("Cannot draw the plot: {e}"))
}

/// The previous-run reference lives outside the dataset, so exports leave it out.
fn drop_reference_traces(spec: &mut PlotSpec, plot_count: usize) {
    for pane in &mut spec.panes {
        pane.traces
            .retain(|t| t.plot_index.is_none_or(|idx| idx < plot_count));
    }
}

/// A `lunarwave render` command.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderRequest {
    pub input: PathBuf,
    /// Defaults to the input's name with `.svg`.
    pub output: Option<PathBuf>,
    /// Signals or expressions to draw; empty draws the first voltages, as the viewer does.
    pub signals: Vec<String>,
    /// One pane per signal instead of all in one.
    pub stack: bool,
    /// Plot index or (part of) its name.
    pub plot: Option<String>,
    pub size: (u32, u32),
    pub theme: AppTheme,
}

/// The viewer state a render request asks for.
pub fn view_for(dataset: &WaveformDataset, req: &RenderRequest) -> Result<WaveformUiState, String> {
    let mut wf = WaveformUiState::default();
    wf.reconcile_dataset(dataset, 1);
    let idx = match &req.plot {
        Some(query) => find_plot(dataset, query)?,
        None => dataset
            .plots
            .iter()
            .position(|p| p.point_count() > 1)
            .unwrap_or(0),
    };
    wf.select_plot(idx, dataset)?;
    let plot = dataset
        .plots
        .get(idx)
        .ok_or_else(|| "The file has no plots.".to_owned())?;
    if !req.signals.is_empty() {
        // A digital trace read from a dump shows in logic lanes, below the analogue panes.
        let (digital, analog): (Vec<&String>, Vec<&String>) =
            req.signals.iter().partition(|name| {
                plot.digital_trace(name).is_some() && resolve_trace_signal(plot, name).is_err()
            });
        for name in &analog {
            if let Err(e) = resolve_trace_signal(plot, name) {
                let known: Vec<&str> = plot
                    .signals
                    .iter()
                    .skip(1)
                    .map(|s| s.name.as_str())
                    .chain(plot.digital_traces().map(|t| t.name.as_str()))
                    .take(12)
                    .collect();
                return Err(format!(
                    "`{name}` is not in plot \"{}\" ({e}). Signals include: {}",
                    plot.plot_name,
                    known.join(", ")
                ));
            }
        }
        let traces = analog
            .iter()
            .map(|name| WaveformTraceConfig::new(name.as_str()));
        wf.panes = if req.stack {
            traces
                .map(|t| WaveformPaneConfig::with_traces(vec![t]))
                .collect()
        } else if analog.is_empty() {
            Vec::new()
        } else {
            vec![WaveformPaneConfig::with_traces(traces.collect())]
        };
        wf.active_pane_idx = None;
        for name in digital {
            wf.toggle_digital_trace(name, false);
        }
        wf.active_pane_idx = Some(0);
    }
    Ok(wf)
}

fn find_plot(dataset: &WaveformDataset, query: &str) -> Result<usize, String> {
    if let Ok(idx) = query.trim().parse::<usize>() {
        return dataset.plots.get(idx).map(|_| idx).ok_or_else(|| {
            format!(
                "Plot {idx} is out of range: the file has {} plots.",
                dataset.plots.len()
            )
        });
    }
    let q = query.trim().to_ascii_lowercase();
    dataset
        .plots
        .iter()
        .position(|p| p.plot_name.to_ascii_lowercase().contains(&q))
        .ok_or_else(|| format!("No plot named \"{query}\". {}", plot_list(dataset)))
}

fn plot_list(dataset: &WaveformDataset) -> String {
    let names: Vec<String> = dataset
        .plots
        .iter()
        .enumerate()
        .map(|(i, p)| format!("{i}: {}", p.display_label(i)))
        .collect();
    format!("Plots: {}", names.join(", "))
}

/// Run a render request: read the file, draw it, write the picture. Returns the output path.
pub fn run_render(req: &RenderRequest) -> Result<PathBuf, String> {
    let output = req
        .output
        .clone()
        .unwrap_or_else(|| req.input.with_extension("svg"));
    let kind = ExportKind::from_path(&output)
        .ok_or_else(|| format!("{} should end in .svg, .png or .csv", output.display()))?;
    if output == req.input {
        return Err(format!(
            "{} is the input; name another file with -o",
            output.display()
        ));
    }
    let dataset = open_dataset(&req.input, None).map_err(|e| e.to_string())?;
    let wf = view_for(&dataset, req)?;
    let bytes = export_view(&dataset, &wf, kind, req.theme.plot_theme(), req.size)?;
    std::fs::write(&output, bytes)
        .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
    Ok(output)
}

/// A text summary of a file: its plots, their X axes, point counts and signals.
pub fn describe(path: &Path) -> Result<String, String> {
    let dataset = open_dataset(path, None).map_err(|e| e.to_string())?;
    let mut out = String::new();
    for (i, plot) in dataset.plots.iter().enumerate() {
        let x = plot.x_signal().map_or("?", |s| s.name.as_str());
        let _ = writeln!(
            out,
            "plot {i}: {} ({} points over {x}{})",
            plot.display_label(i),
            plot.point_count(),
            if plot.downsampled {
                ", thinned for display"
            } else {
                ""
            }
        );
        for (j, sig) in plot.signals.iter().enumerate() {
            if j != plot.x_index {
                let _ = writeln!(out, "  {} [{}]", sig.name, sig.unit);
            }
        }
        for trace in plot.digital_traces() {
            let _ = writeln!(
                out,
                "  {} [{} bit{}, {} changes]",
                trace.name,
                trace.width,
                if trace.width == 1 { "" } else { "s" },
                trace.changes.len()
            );
        }
    }
    Ok(out)
}
