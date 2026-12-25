// SPDX-License-Identifier: GPL-3.0-or-later
//! The app's own settings, kept between runs: recent files, the theme, the text size and
//! whether views are saved next to the files.

use std::path::{Path, PathBuf};

use egui::{Color32, Visuals};
use ferrosignal::PlotTheme;
use ferrosignal_egui::WaveChrome;
use serde::{Deserialize, Serialize};

/// How many recent files are remembered.
pub const MAX_RECENT: usize = 10;
/// Text sizes the app offers, in points.
pub const TEXT_SIZES: [f32; 7] = [10.0, 11.0, 12.0, 13.0, 14.0, 16.0, 18.0];
/// The default text size.
pub const DEFAULT_TEXT_SIZE: f32 = 13.0;

/// The app's look: the window's colours and the plot theme go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    #[default]
    Dark,
    HighContrastDark,
    HighContrastLight,
    ColorblindDark,
    ColorblindLight,
    WarmDark,
    Light,
    WarmLight,
    Paper,
}

impl AppTheme {
    /// Every theme, in menu order.
    pub const ALL: [Self; 9] = [
        Self::Dark,
        Self::HighContrastDark,
        Self::HighContrastLight,
        Self::ColorblindDark,
        Self::ColorblindLight,
        Self::WarmDark,
        Self::Light,
        Self::WarmLight,
        Self::Paper,
    ];

    /// The name in the menu.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "Ferro Dark",
            Self::HighContrastDark => "High-Contrast Dark",
            Self::HighContrastLight => "High-Contrast Light",
            Self::ColorblindDark => "Colorblind Dark",
            Self::ColorblindLight => "Colorblind Light",
            Self::WarmDark => "Warm Dark",
            Self::Light => "Light",
            Self::WarmLight => "Warm Light",
            Self::Paper => "Paper",
        }
    }

    /// The name on the command line and in settings.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::HighContrastDark => "high-contrast-dark",
            Self::HighContrastLight => "high-contrast-light",
            Self::ColorblindDark => "colorblind-dark",
            Self::ColorblindLight => "colorblind-light",
            Self::WarmDark => "warm-dark",
            Self::Light => "light",
            Self::WarmLight => "warm-light",
            Self::Paper => "paper",
        }
    }

    /// The theme named `slug`.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        let slug = slug.trim().to_ascii_lowercase().replace('_', "-");
        Self::ALL.into_iter().find(|t| t.slug() == slug)
    }

    #[must_use]
    pub const fn is_dark(self) -> bool {
        matches!(
            self,
            Self::Dark | Self::HighContrastDark | Self::ColorblindDark | Self::WarmDark
        )
    }

    /// The plot theme that goes with it.
    #[must_use]
    pub const fn plot_theme(self) -> PlotTheme {
        match self {
            Self::Dark => PlotTheme::Dark,
            Self::HighContrastDark => PlotTheme::HighContrastDark,
            Self::HighContrastLight => PlotTheme::HighContrastLight,
            Self::ColorblindDark => PlotTheme::ColorblindDark,
            Self::ColorblindLight => PlotTheme::ColorblindLight,
            Self::WarmDark => PlotTheme::Warm,
            Self::Light => PlotTheme::Light,
            Self::WarmLight => PlotTheme::WarmLight,
            Self::Paper => PlotTheme::Paper,
        }
    }

    /// The window's colours: egui's dark or light look, with the panels in the plot's
    /// background colour so plot and window match.
    #[must_use]
    pub fn visuals(self) -> Visuals {
        let mut visuals = if self.is_dark() {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        let palette = self.plot_theme().palette();
        let bg = to_color(palette.background);
        visuals.panel_fill = bg;
        visuals.window_fill = bg;
        visuals.extreme_bg_color = to_color(palette.plot_bg);
        visuals
    }

    /// The widget's chrome colours, from the window's colours.
    #[must_use]
    pub fn chrome(self) -> WaveChrome {
        let visuals = self.visuals();
        let palette = self.plot_theme().palette();
        WaveChrome {
            text_primary: visuals.text_color(),
            text_muted: visuals.weak_text_color(),
            accent: to_color(palette.cursor_a),
            danger: visuals.error_fg_color,
            border_subtle: visuals.widgets.noninteractive.bg_stroke.color,
            surface_elevated: visuals.faint_bg_color,
        }
    }
}

fn to_color(c: ferrosignal::PlotColor) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// Settings kept between runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Most recent first.
    pub recent: Vec<PathBuf>,
    pub theme: AppTheme,
    pub text_size: f32,
    /// Save each file's view next to it, and load it on open.
    pub save_views: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            theme: AppTheme::default(),
            text_size: DEFAULT_TEXT_SIZE,
            save_views: true,
        }
    }
}

impl Settings {
    /// Read settings saved as JSON; damaged or missing settings give the defaults.
    #[must_use]
    pub fn from_json(text: Option<&str>) -> Self {
        let mut settings: Self = text
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_default();
        settings.recent.truncate(MAX_RECENT);
        if !settings.text_size.is_finite() {
            settings.text_size = DEFAULT_TEXT_SIZE;
        }
        settings.text_size = settings.text_size.clamp(
            TEXT_SIZES.first().copied().unwrap_or(DEFAULT_TEXT_SIZE),
            TEXT_SIZES.last().copied().unwrap_or(DEFAULT_TEXT_SIZE),
        );
        settings
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Put `path` first in the recent files.
    pub fn push_recent(&mut self, path: &Path) {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(MAX_RECENT);
    }

    /// One step larger (`up`) or smaller text.
    pub fn step_text_size(&mut self, up: bool) {
        let next = if up {
            TEXT_SIZES.iter().find(|&&s| s > self.text_size + 0.01)
        } else {
            TEXT_SIZES
                .iter()
                .rev()
                .find(|&&s| s < self.text_size - 0.01)
        };
        if let Some(&size) = next {
            self.text_size = size;
        }
    }
}

/// Apply the theme and text size to egui.
pub fn apply_style(ctx: &egui::Context, settings: &Settings) {
    ctx.set_visuals(settings.theme.visuals());
    let scale = settings.text_size / DEFAULT_TEXT_SIZE;
    ctx.style_mut(|style| {
        let defaults = egui::Style::default();
        for (text_style, font) in &mut style.text_styles {
            if let Some(base) = defaults.text_styles.get(text_style) {
                // egui's body text is 12.5 points; the app's default is 13.
                font.size = (base.size * scale * DEFAULT_TEXT_SIZE / 12.5).round();
            }
        }
        let body = style
            .text_styles
            .get(&egui::TextStyle::Body)
            .map_or(DEFAULT_TEXT_SIZE, |f| f.size);
        style.text_styles.insert(
            ferrosignal_egui::paint::text::panel_title_style(),
            egui::FontId::proportional((body * 1.12).round()),
        );
        style.text_styles.insert(
            ferrosignal_egui::paint::text::section_heading_style(),
            egui::FontId::proportional((body * 1.07).round()),
        );
    });
}
