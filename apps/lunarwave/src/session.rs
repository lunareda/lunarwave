// SPDX-License-Identifier: GPL-3.0-or-later
//! The view of a result file, kept in a small JSON file next to it (`out.raw.lunarwave.json`):
//! the plot shown, the X range, and the saved view LunarSchem also uses (panes and traces,
//! cursors, measurements, notes and spectrum settings). It comes back when the file opens.

use std::path::{Path, PathBuf};

use lunarwave::WaveformDataset;
use lunarwave_egui::{WaveformUiState, WaveformView};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What the `format` field of a view file says.
pub const SESSION_FORMAT: &str = "lunarwave-view";
/// The view file format version written now.
pub const SESSION_VERSION: u32 = 1;
/// A view file larger than this is not read.
pub const MAX_SESSION_BYTES: u64 = 4 * 1024 * 1024;
const SUFFIX: &str = ".lunarwave.json";
/// The names LunarWave had before, newest first: the `format` field and the file ending. Views
/// saved under them still open; they are saved under the new name.
const OLD_NAMES: [(&str, &str); 2] = [
    ("ferrosignal-view", ".ferrosignal.json"),
    ("ferrowave-view", ".ferrowave.json"),
];

/// A result file's saved view.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Session {
    pub format: String,
    pub version: u32,
    /// The name of the plot shown, such as "Transient Analysis".
    pub plot: Option<String>,
    /// Its place in the file, for files with several plots of the same name.
    pub plot_index: usize,
    pub x_range: Option<(f64, f64)>,
    pub view: WaveformView,
}

/// The view file of `data`.
#[must_use]
pub fn session_path(data: &Path) -> PathBuf {
    beside(data, SUFFIX)
}

fn beside(data: &Path, suffix: &str) -> PathBuf {
    let mut name = data.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

impl Session {
    /// The view of `wf` on `dataset`.
    #[must_use]
    pub fn capture(wf: &WaveformUiState, dataset: &WaveformDataset) -> Self {
        Self {
            format: SESSION_FORMAT.to_owned(),
            version: SESSION_VERSION,
            plot: dataset
                .plots
                .get(wf.active_plot_idx)
                .map(|p| p.plot_name.clone()),
            plot_index: wf.active_plot_idx,
            x_range: wf
                .x_range
                .filter(|(a, b)| a.is_finite() && b.is_finite() && a < b),
            view: WaveformView::capture(wf),
        }
    }

    /// Read a view, keeping every part that still reads. `None` when it is not a view file.
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let format = obj.get("format").and_then(Value::as_str)?;
        if format != SESSION_FORMAT && !OLD_NAMES.iter().any(|(old, _)| *old == format) {
            return None;
        }
        Some(Self {
            format: SESSION_FORMAT.to_owned(),
            version: obj
                .get("version")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(SESSION_VERSION),
            plot: obj.get("plot").and_then(Value::as_str).map(str::to_owned),
            plot_index: obj
                .get("plot_index")
                .and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(0),
            x_range: obj
                .get("x_range")
                .and_then(|v| serde_json::from_value::<(f64, f64)>(v.clone()).ok())
                .filter(|(a, b)| a.is_finite() && b.is_finite() && a < b),
            view: obj
                .get("view")
                .and_then(WaveformView::from_value)
                .unwrap_or_default(),
        })
    }

    /// Put this view back on `wf`, showing the saved plot when the file still has it.
    pub fn apply(&self, wf: &mut WaveformUiState, dataset: &WaveformDataset) {
        let by_index = dataset
            .plots
            .get(self.plot_index)
            .filter(|p| self.plot.as_deref().is_none_or(|name| p.plot_name == name))
            .map(|_| self.plot_index);
        let by_name = self
            .plot
            .as_deref()
            .and_then(|name| dataset.find_plot(name))
            .map(|(idx, _)| idx);
        if let Some(idx) = by_index.or(by_name) {
            // The index is in range, so this cannot fail.
            let _ = wf.select_plot(idx, dataset);
        }
        let Some(plot) = dataset.plots.get(wf.active_plot_idx) else {
            return;
        };
        self.view.apply(wf, plot);
        wf.analysis.view_restored = true;
        if self.x_range.is_some() {
            wf.x_range = self.x_range;
        }
    }
}

impl<'de> Deserialize<'de> for Session {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::from_value(&value).ok_or_else(|| serde::de::Error::custom("not a LunarWave view"))
    }
}

/// Read the view file of `data`. `Ok(None)` when there is none.
pub fn load_session(data: &Path) -> Result<Option<Session>, String> {
    let mut path = session_path(data);
    if !path.exists() {
        let old = OLD_NAMES.iter().map(|(_, suffix)| beside(data, suffix));
        if let Some(found) = old.into_iter().find(|p| p.exists()) {
            path = found;
        }
    }
    let Ok(meta) = std::fs::metadata(&path) else {
        return Ok(None);
    };
    if meta.len() > MAX_SESSION_BYTES {
        return Err(format!(
            "{} is too large to be a saved view",
            path.display()
        ));
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("{} is damaged: {e}", path.display()))?;
    Session::from_value(&value)
        .map(Some)
        .ok_or_else(|| format!("{} is not a LunarWave view", path.display()))
}

/// Write `session` as the view file of `data`, through a temporary file so a failed write
/// never leaves half a file behind.
pub fn save_session(data: &Path, session: &Session) -> Result<PathBuf, String> {
    let path = session_path(data);
    let text =
        serde_json::to_string_pretty(session).map_err(|e| format!("cannot write the view: {e}"))?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot write {}: {e}", path.display())
    })?;
    Ok(path)
}
