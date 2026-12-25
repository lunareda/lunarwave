// SPDX-License-Identifier: GPL-3.0-or-later
//! One open result file: its data, the files overlaid on it, the viewer state, and what is
//! needed to notice and take in a rewritten file without losing the view.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ferrosignal::{Plot, SignalData, WaveformDataset, append_samples};
use ferrosignal_egui::WaveformUiState;

use crate::session::Session;

/// What a file looked like on disk when it was read, to notice a rewrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
}

impl FileStamp {
    /// The stamp of `path` now, or `None` when it cannot be read.
    #[must_use]
    pub fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Self {
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

/// A file overlaid on the document, its plots labelled with the file's name.
#[derive(Debug, Clone)]
pub struct Overlay {
    pub path: PathBuf,
    pub plots: Vec<Plot>,
}

/// How a reload took in the new data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadKind {
    /// The file only grew: the new samples were appended.
    Appended,
    /// The file changed: the data was replaced and the view kept where it still fits.
    Replaced,
}

/// An open result file.
#[derive(Debug)]
pub struct Document {
    pub path: PathBuf,
    /// The file name, for the tab.
    pub title: String,
    base: WaveformDataset,
    overlays: Vec<Overlay>,
    /// The file's plots followed by the overlaid ones: what the viewer shows.
    pub dataset: WaveformDataset,
    pub revision: u64,
    pub wf: WaveformUiState,
    /// The file on disk when it was last read.
    pub stamp: Option<FileStamp>,
    /// Reload the file when it changes on disk.
    pub follow: bool,
    /// Why the last reload failed; the last good data stays shown.
    pub reload_error: Option<String>,
    /// The view as it was last loaded or saved, to tell whether there is anything to save.
    pub saved: Option<Session>,
}

impl Document {
    /// Open `dataset`, read from `path`, and put back its saved `session` if there is one.
    #[must_use]
    pub fn new(path: PathBuf, dataset: WaveformDataset, session: Option<Session>) -> Self {
        let title = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let mut wf = WaveformUiState::default();
        // The app shows one viewer filling its window, with the signal panel open.
        wf.apply_sidebar_default(ferrosignal_egui::Placement::FullPage);
        wf.reconcile_dataset(&dataset, 1);
        if let Some(plot) = first_plot_with_data(&dataset) {
            let _ = wf.select_plot(plot, &dataset);
        }
        if let Some(session) = &session {
            session.apply(&mut wf, &dataset);
        }
        // The view is now the saved one, or the default: nothing to save yet.
        wf.analysis.view_restored = true;
        let saved = Some(Session::capture(&wf, &dataset));
        Self {
            stamp: FileStamp::of(&path),
            title,
            path,
            base: dataset.clone(),
            overlays: Vec::new(),
            dataset,
            revision: 1,
            wf,
            follow: true,
            reload_error: None,
            saved,
        }
    }

    /// The files overlaid on this one.
    #[must_use]
    pub fn overlays(&self) -> &[Overlay] {
        &self.overlays
    }

    /// The view as it is now.
    #[must_use]
    pub fn session(&self) -> Session {
        Session::capture(&self.wf, &self.dataset)
    }

    /// The view changed since it was loaded or saved.
    #[must_use]
    pub fn view_changed(&self) -> bool {
        self.saved.as_ref() != Some(&self.session())
    }

    /// Overlay the plots of another file, already labelled as a corner. Fails when the plots
    /// would pass the dataset's limit.
    pub fn add_overlay(&mut self, path: PathBuf, dataset: WaveformDataset) -> Result<(), String> {
        let overlay = Overlay {
            path,
            plots: dataset.plots,
        };
        let mut next = self.dataset.clone();
        for plot in &overlay.plots {
            next.push_plot(plot.clone()).map_err(|e| e.to_string())?;
        }
        self.overlays.push(overlay);
        self.dataset = next;
        self.revision = self.revision.wrapping_add(1);
        // Show the new corners beside the active plot.
        self.wf.extras.live = true;
        self.wf.reconcile_dataset(&self.dataset, self.revision);
        self.wf.extras.live = false;
        let compatible = self
            .dataset
            .compatible_plot_indices(self.wf.active_plot_idx);
        let _ = self.wf.set_overlay_plots(&compatible, &self.dataset);
        Ok(())
    }

    /// Take in the file's data read again. The zoom, cursors, panes and notes stay where they
    /// are; a file that only grew has its new samples appended.
    pub fn reload(&mut self, fresh: WaveformDataset) -> ReloadKind {
        let kind = if grow_into(&mut self.base, &fresh) {
            ReloadKind::Appended
        } else {
            self.base = fresh;
            ReloadKind::Replaced
        };
        let mut combined = self.base.clone();
        for plot in self.overlays.iter().flat_map(|o| o.plots.iter()) {
            if combined.push_plot(plot.clone()).is_err() {
                break;
            }
        }
        self.dataset = combined;
        self.revision = self.revision.wrapping_add(1);
        self.reload_error = None;
        self.wf.extras.live = true;
        self.wf.reconcile_dataset(&self.dataset, self.revision);
        self.wf.extras.live = false;
        kind
    }

    /// The file on disk changed since it was read.
    #[must_use]
    pub fn changed_on_disk(&self) -> bool {
        let now = FileStamp::of(&self.path);
        now.is_some() && now != self.stamp
    }

    /// The name for an exported file: the data file's stem with `ext`.
    #[must_use]
    pub fn export_name(&self, ext: &str) -> String {
        let stem = self
            .path
            .file_stem()
            .map_or_else(|| "plot".to_owned(), |s| s.to_string_lossy().into_owned());
        format!("{stem}.{ext}")
    }
}

/// The first plot with more than one point (an operating point has one), or the first plot.
fn first_plot_with_data(dataset: &WaveformDataset) -> Option<usize> {
    dataset
        .plots
        .iter()
        .position(|p| p.point_count() > 1)
        .or_else(|| (!dataset.plots.is_empty()).then_some(0))
}

/// When `fresh` is `old` with more samples at the end, append them to `old` and say so.
fn grow_into(old: &mut WaveformDataset, fresh: &WaveformDataset) -> bool {
    if old.plots.len() != fresh.plots.len() {
        return false;
    }
    let mut rows_per_plot = Vec::with_capacity(old.plots.len());
    for (a, b) in old.plots.iter().zip(&fresh.plots) {
        match new_rows(a, b) {
            Some(rows) => rows_per_plot.push(rows),
            None => return false,
        }
    }
    if rows_per_plot.iter().all(Vec::is_empty) {
        return false;
    }
    let mut grown = old.clone();
    for (plot, rows) in grown.plots.iter_mut().zip(&rows_per_plot) {
        if !rows.is_empty() && append_samples(plot, rows).is_err() {
            return false;
        }
    }
    *old = grown;
    true
}

/// The rows `fresh` has after the end of `old`, when every earlier sample is the same.
fn new_rows(old: &Plot, fresh: &Plot) -> Option<Vec<Vec<f64>>> {
    let same_shape = old.plot_name == fresh.plot_name
        && old.x_index == fresh.x_index
        && old.signals.len() == fresh.signals.len()
        && old.downsampled == fresh.downsampled
        && !old.downsampled
        && old
            .signals
            .iter()
            .zip(&fresh.signals)
            .all(|(a, b)| a.name == b.name);
    if !same_shape {
        return None;
    }
    let (have, now) = (old.point_count(), fresh.point_count());
    if now < have {
        return None;
    }
    let mut columns = Vec::with_capacity(fresh.signals.len());
    for (a, b) in old.signals.iter().zip(&fresh.signals) {
        let (SignalData::Real(av), SignalData::Real(bv)) = (&a.data, &b.data) else {
            return None;
        };
        if bv.get(..have) != Some(av.as_slice()) {
            return None;
        }
        columns.push(bv.get(have..)?);
    }
    let added = now - have;
    Some(
        (0..added)
            .map(|i| {
                columns
                    .iter()
                    .map(|c| c.get(i).copied().unwrap_or(f64::NAN))
                    .collect()
            })
            .collect(),
    )
}
