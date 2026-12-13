// SPDX-License-Identifier: GPL-3.0-or-later
//! Display options of the waveform viewer: its theme, the side drawer's tabs and how complex AC
//! signals are shown.

use ferrowave::PlotTheme;

/// Independent FerroWave color theme selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WaveformThemeChoice {
    #[default]
    MatchApp,
    HighContrastDark,
    Dark,
    Light,
    Paper,
    Warm,
    WarmLight,
}

impl WaveformThemeChoice {
    /// All selectable waveform theme choices.
    #[must_use]
    pub const fn all() -> [Self; 7] {
        [
            Self::MatchApp,
            Self::HighContrastDark,
            Self::Dark,
            Self::Warm,
            Self::Light,
            Self::WarmLight,
            Self::Paper,
        ]
    }

    /// Short display label for menus.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::MatchApp => "Match App",
            Self::HighContrastDark => "High-Contrast Dark",
            Self::Dark => "Ferro Dark",
            Self::Light => "Light",
            Self::Paper => "Paper",
            Self::Warm => "Warm Dark",
            Self::WarmLight => "Warm Light",
        }
    }

    /// Stable machine-readable slug for bridge snapshots.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::MatchApp => "match_app",
            Self::HighContrastDark => "high_contrast_dark",
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Paper => "paper",
            Self::Warm => "warm",
            Self::WarmLight => "warm_light",
        }
    }

    /// Resolve this choice into a concrete [`PlotTheme`]; `match_app` is the host's own
    /// plot theme for its current app theme.
    #[must_use]
    pub const fn resolve(self, match_app: PlotTheme) -> PlotTheme {
        match self {
            Self::MatchApp => match_app,
            Self::HighContrastDark => PlotTheme::HighContrastDark,
            Self::Dark => PlotTheme::Dark,
            Self::Light => PlotTheme::Light,
            Self::Paper => PlotTheme::Paper,
            Self::Warm => PlotTheme::Warm,
            Self::WarmLight => PlotTheme::WarmLight,
        }
    }
}

/// Active tab inside the collapsible FerroWave side drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WaveformSideTab {
    #[default]
    Signals,
    Measurements,
    Cursors,
    Measure,
    Spectrum,
    Notes,
}

/// How complex AC signals inside a pane are displayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BodeDisplayMode {
    #[default]
    Overlay,
    Stacked,
    MagOnly,
    PhaseOnly,
}

impl BodeDisplayMode {
    /// Human-readable label for pane headers and context menus.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Overlay => "Overlay",
            Self::Stacked => "Stacked",
            Self::MagOnly => "Mag dB",
            Self::PhaseOnly => "Phase deg",
        }
    }

    /// Cycle cleanly through Bode display modes.
    #[must_use]
    pub const fn cycle(self) -> Self {
        match self {
            Self::Overlay => Self::Stacked,
            Self::Stacked => Self::MagOnly,
            Self::MagOnly => Self::PhaseOnly,
            Self::PhaseOnly => Self::Overlay,
        }
    }
}
