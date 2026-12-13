// SPDX-License-Identifier: GPL-3.0-or-later
//! The file formats FerroWave opens and how a file is read into a dataset. A new reader adds a
//! [`FileFormat`] here and nothing else in the app changes.

use std::io::Read;
use std::path::Path;

use ferrowave::WaveformDataset;
use ferrowave_raw::{RawError, RawLoadOptions, parse_raw_file};
use ferrowave_vcd::{VcdError, looks_like_vcd, parse_vcd_file};

/// A result file format the app can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    /// SPICE `.raw`, Binary or ASCII.
    SpiceRaw,
    /// VCD, the value change dump digital simulators write.
    Vcd,
}

/// Why a file could not be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("cannot read {path}: {reason}")]
    Io { path: String, reason: String },
    #[error("{0} is not a result file FerroWave can open")]
    UnknownFormat(String),
    #[error("{path}: {source}")]
    Raw {
        path: String,
        #[source]
        source: RawError,
    },
    #[error("{path}: {source}")]
    Vcd {
        path: String,
        #[source]
        source: VcdError,
    },
}

impl FileFormat {
    /// Every format, in the order the open dialog lists them.
    pub const ALL: [Self; 2] = [Self::SpiceRaw, Self::Vcd];

    /// The name shown in the open dialog.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SpiceRaw => "SPICE results",
            Self::Vcd => "Value change dumps",
        }
    }

    /// File name extensions, without the dot.
    #[must_use]
    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::SpiceRaw => &["raw"],
            Self::Vcd => &["vcd"],
        }
    }

    /// The format of `path`: by its extension, or by its first bytes when the extension is
    /// unknown (simulators also write `.out` or no extension at all).
    #[must_use]
    pub fn detect(path: &Path) -> Option<Self> {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase());
        if let Some(ext) = ext
            && let Some(format) = Self::ALL
                .into_iter()
                .find(|f| f.extensions().contains(&ext.as_str()))
        {
            return Some(format);
        }
        let mut head = [0_u8; 64];
        let read = std::fs::File::open(path)
            .and_then(|mut f| f.read(&mut head))
            .ok()?;
        let text = String::from_utf8_lossy(head.get(..read)?);
        let first = text.trim_start();
        if first.starts_with("Title:") || first.starts_with("Plotname:") {
            return Some(Self::SpiceRaw);
        }
        looks_like_vcd(head.get(..read)?).then_some(Self::Vcd)
    }
}

/// Every extension the app opens, for file dialogs.
#[must_use]
pub fn all_extensions() -> Vec<&'static str> {
    FileFormat::ALL
        .iter()
        .flat_map(|f| f.extensions().iter().copied())
        .collect()
}

/// Read `path` into a dataset. Large files are streamed from disk and thinned to a few tens of
/// thousands of points per signal, keeping narrow spikes; `corner` labels every plot, as an
/// overlay does.
pub fn open_dataset(path: &Path, corner: Option<String>) -> Result<WaveformDataset, OpenError> {
    let shown = path.display().to_string();
    let meta = std::fs::metadata(path).map_err(|e| OpenError::Io {
        path: shown.clone(),
        reason: e.to_string(),
    })?;
    if !meta.is_file() {
        return Err(OpenError::Io {
            path: shown,
            reason: "not a file".to_owned(),
        });
    }
    match FileFormat::detect(path) {
        Some(FileFormat::SpiceRaw) => {
            let mut opts = RawLoadOptions::streaming_default();
            opts.corner_label = corner;
            parse_raw_file(path, &opts).map_err(|source| OpenError::Raw {
                path: shown,
                source,
            })
        }
        Some(FileFormat::Vcd) => {
            let mut dataset = parse_vcd_file(path).map_err(|source| OpenError::Vcd {
                path: shown,
                source,
            })?;
            label_plots(&mut dataset, corner);
            Ok(dataset)
        }
        None => Err(OpenError::UnknownFormat(shown)),
    }
}

/// Give every plot of a file opened as an overlay the overlay's label.
fn label_plots(dataset: &mut WaveformDataset, corner: Option<String>) {
    if let Some(label) = corner
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
    {
        for plot in &mut dataset.plots {
            plot.corner = Some(label.clone());
        }
    }
}

/// The label an overlaid file's plots carry: its file name without the extension.
#[must_use]
pub fn corner_label_for(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "overlay".to_owned())
}
