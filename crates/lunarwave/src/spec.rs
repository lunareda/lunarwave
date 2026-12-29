// SPDX-License-Identifier: GPL-3.0-or-later
//! Declarative waveform plot specification, screen geometry primitives, and themes.

use serde::{Deserialize, Serialize};

use crate::WaveformError;
use crate::model::digital::Radix;
use crate::model::{Plot, ScaleMode, Signal};

/// Minimum allowed plot canvas dimension in pixels.
pub const MIN_PLOT_DIM: u32 = 64;
/// Maximum allowed plot canvas dimension in pixels.
pub const MAX_PLOT_DIM: u32 = 4_096;

/// RGBA color used by [`crate::PlotLayout`] and [`ThemePalette`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlotColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl PlotColor {
    /// Construct an opaque RGB color.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Construct an RGBA color.
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Format as `#RRGGBB` for SVG output.
    #[must_use]
    pub fn to_hex_rgb(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// WCAG 2.1 relative luminance in `[0.0, 1.0]` assuming sRGB components.
    #[must_use]
    pub fn relative_luminance(self) -> f32 {
        fn channel(v: u8) -> f32 {
            let c = f32::from(v) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(self.r) + 0.7152 * channel(self.g) + 0.0722 * channel(self.b)
    }

    /// WCAG 2.1 contrast ratio against `other`, in `[1.0, 21.0]`.
    #[must_use]
    pub fn contrast_ratio(self, other: Self) -> f32 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Choose high-contrast dark or light ink for text rendered on top of `self`.
    #[must_use]
    pub fn contrasting_text(self) -> Self {
        let dark = Self::rgb(12, 14, 20);
        let light = Self::rgb(250, 252, 255);
        if self.contrast_ratio(dark) >= self.contrast_ratio(light) {
            dark
        } else {
            light
        }
    }
}

/// Axis-aligned rectangle in screen pixels (`+y` down).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlotRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PlotRect {
    /// Right edge `x + w`.
    #[must_use]
    pub const fn right(self) -> f32 {
        self.x + self.w
    }

    /// Bottom edge `y + h`.
    #[must_use]
    pub const fn bottom(self) -> f32 {
        self.y + self.h
    }
}

/// 2D screen-pixel coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlotPoint {
    pub x: f32,
    pub y: f32,
}

impl PlotPoint {
    /// Whether this is a place on the plot, not the end of a line.
    #[must_use]
    pub fn is_drawn(&self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// Built-in color themes for LunarWave plot rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlotTheme {
    #[default]
    Dark,
    HighContrastDark,
    HighContrastLight,
    ColorblindDark,
    ColorblindLight,
    Light,
    Paper,
    /// Warm dark, to sit inside the warm dark app theme.
    Warm,
    /// Warm light, to sit inside the warm light app theme.
    WarmLight,
}

/// Color palette resolved from [`PlotTheme`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub background: PlotColor,
    pub plot_bg: PlotColor,
    pub border: PlotColor,
    pub grid: PlotColor,
    pub grid_minor: PlotColor,
    pub axis: PlotColor,
    pub text: PlotColor,
    pub text_muted: PlotColor,
    pub cursor_a: PlotColor,
    pub cursor_b: PlotColor,
    pub trace_colors: [PlotColor; 8],
}

impl PlotTheme {
    /// Resolve palette colors for this theme preset.
    #[must_use]
    pub const fn palette(self) -> ThemePalette {
        match self {
            Self::Dark => ThemePalette {
                background: PlotColor::rgb(20, 23, 30),
                plot_bg: PlotColor::rgb(26, 30, 39),
                border: PlotColor::rgb(62, 70, 88),
                grid: PlotColor::rgba(92, 104, 128, 70),
                grid_minor: PlotColor::rgba(74, 84, 106, 34),
                axis: PlotColor::rgb(138, 150, 174),
                text: PlotColor::rgb(232, 237, 245),
                text_muted: PlotColor::rgb(160, 170, 190),
                cursor_a: PlotColor::rgb(255, 209, 102),
                cursor_b: PlotColor::rgb(112, 214, 255),
                trace_colors: [
                    PlotColor::rgb(86, 204, 242),  // cyan
                    PlotColor::rgb(242, 153, 74),  // amber
                    PlotColor::rgb(111, 207, 151), // green
                    PlotColor::rgb(235, 87, 87),   // coral red
                    PlotColor::rgb(187, 107, 217), // violet
                    PlotColor::rgb(242, 201, 76),  // gold
                    PlotColor::rgb(79, 172, 254),  // sky blue
                    PlotColor::rgb(255, 138, 180), // rose
                ],
            },
            Self::HighContrastDark => ThemePalette {
                background: PlotColor::rgb(11, 13, 18),
                plot_bg: PlotColor::rgb(15, 18, 25),
                border: PlotColor::rgb(58, 66, 84),
                grid: PlotColor::rgba(110, 126, 156, 85),
                grid_minor: PlotColor::rgba(82, 94, 118, 38),
                axis: PlotColor::rgb(162, 176, 202),
                text: PlotColor::rgb(244, 247, 252),
                text_muted: PlotColor::rgb(174, 186, 206),
                cursor_a: PlotColor::rgb(255, 216, 89),
                cursor_b: PlotColor::rgb(96, 224, 255),
                trace_colors: [
                    PlotColor::rgb(56, 217, 245),  // electric cyan
                    PlotColor::rgb(255, 169, 77),  // vivid amber
                    PlotColor::rgb(105, 219, 124), // bright mint
                    PlotColor::rgb(255, 107, 107), // bright coral
                    PlotColor::rgb(218, 119, 242), // bright orchid
                    PlotColor::rgb(255, 224, 102), // bright gold
                    PlotColor::rgb(116, 192, 252), // bright sky
                    PlotColor::rgb(247, 131, 172), // bright rose
                ],
            },
            Self::HighContrastLight => ThemePalette {
                background: PlotColor::rgb(255, 255, 255),
                plot_bg: PlotColor::rgb(255, 255, 255),
                border: PlotColor::rgb(20, 24, 32),
                grid: PlotColor::rgba(90, 98, 112, 130),
                grid_minor: PlotColor::rgba(120, 128, 142, 65),
                axis: PlotColor::rgb(16, 20, 28),
                text: PlotColor::rgb(8, 10, 14),
                text_muted: PlotColor::rgb(62, 68, 80),
                cursor_a: PlotColor::rgb(180, 72, 0),
                cursor_b: PlotColor::rgb(0, 92, 178),
                trace_colors: [
                    PlotColor::rgb(0, 82, 176),   // deep blue
                    PlotColor::rgb(186, 56, 0),   // burnt vermilion
                    PlotColor::rgb(0, 116, 72),   // forest teal
                    PlotColor::rgb(184, 18, 42),  // crimson
                    PlotColor::rgb(122, 34, 152), // plum
                    PlotColor::rgb(138, 92, 0),   // dark ochre
                    PlotColor::rgb(0, 112, 138),  // deep cyan
                    PlotColor::rgb(154, 28, 96),  // magenta
                ],
            },
            Self::ColorblindDark => ThemePalette {
                background: PlotColor::rgb(18, 22, 30),
                plot_bg: PlotColor::rgb(24, 29, 39),
                border: PlotColor::rgb(74, 84, 104),
                grid: PlotColor::rgba(108, 120, 146, 76),
                grid_minor: PlotColor::rgba(86, 98, 122, 38),
                axis: PlotColor::rgb(156, 168, 192),
                text: PlotColor::rgb(240, 244, 250),
                text_muted: PlotColor::rgb(172, 184, 204),
                cursor_a: PlotColor::rgb(240, 228, 66),
                cursor_b: PlotColor::rgb(86, 180, 233),
                // Okabe-Ito colorblind-safe palette tuned for dark backgrounds.
                trace_colors: [
                    PlotColor::rgb(86, 180, 233),  // sky blue
                    PlotColor::rgb(230, 159, 0),   // orange
                    PlotColor::rgb(0, 158, 115),   // bluish green
                    PlotColor::rgb(240, 228, 66),  // yellow
                    PlotColor::rgb(235, 114, 40),  // vermilion
                    PlotColor::rgb(204, 121, 167), // reddish purple
                    PlotColor::rgb(102, 163, 255), // light blue
                    PlotColor::rgb(230, 234, 242), // near-white
                ],
            },
            Self::ColorblindLight => ThemePalette {
                background: PlotColor::rgb(246, 248, 252),
                plot_bg: PlotColor::rgb(255, 255, 255),
                border: PlotColor::rgb(164, 174, 190),
                grid: PlotColor::rgba(140, 154, 174, 85),
                grid_minor: PlotColor::rgba(160, 174, 192, 42),
                axis: PlotColor::rgb(72, 84, 102),
                text: PlotColor::rgb(18, 24, 34),
                text_muted: PlotColor::rgb(78, 88, 106),
                cursor_a: PlotColor::rgb(213, 94, 0),
                cursor_b: PlotColor::rgb(0, 114, 178),
                // Okabe-Ito colorblind-safe palette tuned for light backgrounds.
                trace_colors: [
                    PlotColor::rgb(0, 114, 178),  // blue
                    PlotColor::rgb(213, 94, 0),   // vermilion
                    PlotColor::rgb(0, 138, 99),   // bluish green
                    PlotColor::rgb(168, 72, 128), // reddish purple
                    PlotColor::rgb(176, 118, 0),  // amber
                    PlotColor::rgb(0, 128, 184),  // sky blue
                    PlotColor::rgb(122, 112, 0),  // olive gold
                    PlotColor::rgb(42, 46, 54),   // charcoal
                ],
            },
            Self::Light => ThemePalette {
                background: PlotColor::rgb(245, 247, 250),
                plot_bg: PlotColor::rgb(255, 255, 255),
                border: PlotColor::rgb(198, 206, 218),
                grid: PlotColor::rgba(148, 163, 184, 75),
                grid_minor: PlotColor::rgba(148, 163, 184, 34),
                axis: PlotColor::rgb(100, 116, 139),
                text: PlotColor::rgb(24, 32, 46),
                text_muted: PlotColor::rgb(90, 102, 122),
                cursor_a: PlotColor::rgb(217, 119, 6),
                cursor_b: PlotColor::rgb(14, 116, 144),
                trace_colors: [
                    PlotColor::rgb(2, 132, 199),
                    PlotColor::rgb(217, 119, 6),
                    PlotColor::rgb(22, 163, 74),
                    PlotColor::rgb(220, 38, 38),
                    PlotColor::rgb(147, 51, 234),
                    PlotColor::rgb(13, 148, 136),
                    PlotColor::rgb(37, 99, 235),
                    PlotColor::rgb(219, 39, 119),
                ],
            },
            Self::Paper => ThemePalette {
                background: PlotColor::rgb(255, 255, 255),
                plot_bg: PlotColor::rgb(255, 255, 255),
                border: PlotColor::rgb(40, 40, 40),
                grid: PlotColor::rgba(180, 180, 180, 110),
                grid_minor: PlotColor::rgba(195, 195, 195, 55),
                axis: PlotColor::rgb(30, 30, 30),
                text: PlotColor::rgb(15, 15, 15),
                text_muted: PlotColor::rgb(90, 90, 90),
                cursor_a: PlotColor::rgb(180, 83, 9),
                cursor_b: PlotColor::rgb(15, 118, 110),
                trace_colors: [
                    PlotColor::rgb(0, 90, 181),
                    PlotColor::rgb(220, 50, 32),
                    PlotColor::rgb(26, 133, 255),
                    PlotColor::rgb(0, 140, 69),
                    PlotColor::rgb(153, 51, 153),
                    PlotColor::rgb(180, 100, 0),
                    PlotColor::rgb(64, 64, 64),
                    PlotColor::rgb(204, 102, 119),
                ],
            },
            Self::Warm => ThemePalette {
                background: PlotColor::rgb(29, 32, 33),
                plot_bg: PlotColor::rgb(36, 36, 36),
                border: PlotColor::rgb(80, 73, 69),
                grid: PlotColor::rgba(124, 111, 100, 72),
                grid_minor: PlotColor::rgba(102, 92, 84, 36),
                axis: PlotColor::rgb(168, 153, 132),
                text: PlotColor::rgb(235, 219, 178),
                text_muted: PlotColor::rgb(189, 174, 147),
                cursor_a: PlotColor::rgb(250, 189, 47),
                cursor_b: PlotColor::rgb(131, 165, 152),
                // Bright warm hues, each well clear of the dark background
                // and of the two cursor colours. The first ones are the furthest apart.
                trace_colors: [
                    PlotColor::rgb(106, 196, 222), // sky
                    PlotColor::rgb(254, 128, 25),  // orange
                    PlotColor::rgb(142, 192, 124), // aqua green
                    PlotColor::rgb(251, 73, 52),   // red
                    PlotColor::rgb(211, 134, 155), // mauve
                    PlotColor::rgb(184, 187, 38),  // olive green
                    PlotColor::rgb(125, 174, 163), // soft blue
                    PlotColor::rgb(254, 172, 140), // peach
                ],
            },
            Self::WarmLight => ThemePalette {
                background: PlotColor::rgb(251, 241, 199),
                plot_bg: PlotColor::rgb(249, 245, 215),
                border: PlotColor::rgb(213, 196, 161),
                grid: PlotColor::rgba(168, 153, 132, 85),
                grid_minor: PlotColor::rgba(189, 174, 147, 42),
                axis: PlotColor::rgb(124, 111, 100),
                text: PlotColor::rgb(60, 56, 54),
                text_muted: PlotColor::rgb(102, 92, 84),
                cursor_a: PlotColor::rgb(181, 118, 20),
                cursor_b: PlotColor::rgb(7, 102, 120),
                // Deep hues that keep their contrast on the cream background; the first ones
                // are the furthest apart, since most plots show two or three traces.
                trace_colors: [
                    PlotColor::rgb(37, 99, 235),   // blue
                    PlotColor::rgb(175, 58, 3),    // burnt orange
                    PlotColor::rgb(66, 123, 88),   // green
                    PlotColor::rgb(157, 0, 6),     // red
                    PlotColor::rgb(143, 63, 113),  // plum
                    PlotColor::rgb(121, 116, 14),  // olive
                    PlotColor::rgb(7, 102, 120),   // teal
                    PlotColor::rgb(124, 111, 100), // warm grey
                ],
            },
        }
    }
}

const fn default_line_width() -> f32 {
    1.6
}

const fn default_true() -> bool {
    true
}

const fn default_height_weight() -> f32 {
    1.0
}

/// Stroke dash pattern for a plotted trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// Which vertical axis a trace inside a pane scales against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YAxisSide {
    #[default]
    Left,
    Right,
}

/// Projection applied when plotting a [`Signal`] onto a Y axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceProjection {
    #[default]
    Real,
    MagnitudeDb,
    PhaseDeg,
}

/// Configuration for one plotted trace inside a [`PaneSpec`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceSpec {
    pub signal: String,
    pub label: Option<String>,
    pub projection: TraceProjection,
    pub color: Option<PlotColor>,
    #[serde(default = "default_line_width")]
    pub line_width: f32,
    #[serde(default)]
    pub line_style: LineStyle,
    #[serde(default)]
    pub y_axis: YAxisSide,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub plot_index: Option<usize>,
    /// In a pane of logic lanes: the one-bit signals of a bus, most significant first. The
    /// trace's `signal` is then the bus's name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bus: Vec<String>,
}

impl TraceSpec {
    /// Create a real-valued trace specification.
    #[must_use]
    pub fn real(signal: impl Into<String>) -> Self {
        Self {
            signal: signal.into(),
            label: None,
            projection: TraceProjection::Real,
            color: None,
            line_width: default_line_width(),
            line_style: LineStyle::Solid,
            y_axis: YAxisSide::Left,
            visible: true,
            plot_index: None,
            bus: Vec::new(),
        }
    }

    /// Create a complex Bode magnitude (dB) trace specification.
    #[must_use]
    pub fn mag_db(signal: impl Into<String>) -> Self {
        Self {
            signal: signal.into(),
            label: None,
            projection: TraceProjection::MagnitudeDb,
            color: None,
            line_width: default_line_width(),
            line_style: LineStyle::Solid,
            y_axis: YAxisSide::Left,
            visible: true,
            plot_index: None,
            bus: Vec::new(),
        }
    }

    /// Create a complex Bode phase (deg) trace specification on the left axis.
    #[must_use]
    pub fn phase_deg(signal: impl Into<String>) -> Self {
        Self {
            signal: signal.into(),
            label: None,
            projection: TraceProjection::PhaseDeg,
            color: None,
            line_width: default_line_width(),
            line_style: LineStyle::Solid,
            y_axis: YAxisSide::Left,
            visible: true,
            plot_index: None,
            bus: Vec::new(),
        }
    }

    /// Create a complex Bode phase (deg) trace overlaid on the right Y axis with a dashed line.
    #[must_use]
    pub fn phase_deg_overlay(signal: impl Into<String>) -> Self {
        Self {
            signal: signal.into(),
            label: None,
            projection: TraceProjection::PhaseDeg,
            color: None,
            line_width: default_line_width(),
            line_style: LineStyle::Dashed,
            y_axis: YAxisSide::Right,
            visible: true,
            plot_index: None,
            bus: Vec::new(),
        }
    }

    /// Bind this trace specification to a specific source plot index in a multi-corner [`crate::WaveformDataset`].
    #[must_use]
    pub const fn with_plot_index(mut self, plot_index: usize) -> Self {
        self.plot_index = Some(plot_index);
        self
    }
}

/// What a pane draws.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PaneMode {
    /// Traces against the shared X axis.
    #[default]
    Analog,
    /// Each trace against another signal over the shared X window (an X-Y plot). The pane has
    /// its own horizontal axis.
    Xy { x_signal: String },
    /// Each trace as a logic lane, and each bus as a lane of values.
    Lanes {
        #[serde(default)]
        radix: Radix,
    },
}

/// Configuration for one stacked vertical plot pane sharing the X axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaneSpec {
    pub title: Option<String>,
    pub traces: Vec<TraceSpec>,
    pub y_range: Option<(f64, f64)>,
    pub y_unit_override: Option<String>,
    #[serde(default)]
    pub y_scale: ScaleMode,
    #[serde(default)]
    pub y_tick_step: Option<f64>,
    #[serde(default)]
    pub right_y_range: Option<(f64, f64)>,
    #[serde(default)]
    pub right_y_scale: ScaleMode,
    #[serde(default)]
    pub right_y_tick_step: Option<f64>,
    #[serde(default)]
    pub right_y_unit_override: Option<String>,
    #[serde(default)]
    pub mode: PaneMode,
    /// What an X-Y pane shows of its own horizontal axis; all of it when `None`.
    #[serde(default)]
    pub own_x_range: Option<(f64, f64)>,
    #[serde(default = "default_height_weight")]
    pub height_weight: f32,
}

impl PaneSpec {
    /// Construct a standard linear-Y pane with default axis settings.
    #[must_use]
    pub fn new(traces: Vec<TraceSpec>) -> Self {
        Self {
            title: None,
            traces,
            y_range: None,
            y_unit_override: None,
            y_scale: ScaleMode::Linear,
            y_tick_step: None,
            right_y_range: None,
            right_y_scale: ScaleMode::Linear,
            right_y_tick_step: None,
            right_y_unit_override: None,
            mode: PaneMode::Analog,
            own_x_range: None,
            height_weight: default_height_weight(),
        }
    }

    /// Construct a single dual-axis Bode overlay pane (`Magnitude dB` on left, `Phase deg` on right).
    #[must_use]
    pub fn bode_overlay(title: Option<String>, signals: &[(&str, Option<PlotColor>)]) -> Self {
        let mut traces = Vec::with_capacity(signals.len().saturating_mul(2));
        for &(sig, color) in signals {
            let mut mag = TraceSpec::mag_db(sig);
            mag.label = Some(format!("|{}| (dB)", sig));
            mag.color = color;
            traces.push(mag);

            let mut phase = TraceSpec::phase_deg_overlay(sig);
            phase.label = Some(format!("∠{} (deg)", sig));
            phase.color = color;
            traces.push(phase);
        }
        Self {
            title,
            traces,
            y_range: None,
            y_unit_override: Some("dB".to_owned()),
            y_scale: ScaleMode::Linear,
            y_tick_step: None,
            right_y_range: None,
            right_y_scale: ScaleMode::Linear,
            right_y_tick_step: None,
            right_y_unit_override: Some("deg".to_owned()),
            mode: PaneMode::Analog,
            own_x_range: None,
            height_weight: default_height_weight(),
        }
    }
}

/// Declarative plot specification shared by SVG, PNG, and interactive `egui` plotting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotSpec {
    pub width: u32,
    pub height: u32,
    pub x_scale: Option<ScaleMode>,
    pub x_range: Option<(f64, f64)>,
    #[serde(default)]
    pub x_tick_step: Option<f64>,
    pub panes: Vec<PaneSpec>,
    pub cursors: Option<(f64, f64)>,
    pub theme: PlotTheme,
    pub show_grid: bool,
    #[serde(default = "default_true")]
    pub show_minor_grid: bool,
    pub show_legend: bool,
    /// Text notes and markers drawn on the plot.
    #[serde(default)]
    pub notes: Vec<NoteSpec>,
    /// Two horizontal cursors on one pane, at left-axis values.
    #[serde(default)]
    pub y_cursors: Option<YCursorSpec>,
    /// Draw the axis labels inside the plot area, so the panes fill the whole
    /// width and height: for a phone, where every point counts. Exports keep
    /// the labels outside.
    #[serde(default)]
    pub labels_inside: bool,
}

/// A pair of horizontal cursors on a pane.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct YCursorSpec {
    /// Index into [`PlotSpec::panes`].
    pub pane: usize,
    pub a: f64,
    pub b: f64,
}

/// A note at a point in a pane's data coordinates (left Y axis).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteSpec {
    pub text: String,
    /// Index into [`PlotSpec::panes`].
    pub pane: usize,
    pub x: f64,
    pub y: f64,
    /// Draw a short arrow from the text down to the point.
    #[serde(default)]
    pub arrow: bool,
}

impl PlotSpec {
    /// Build a sensible default [`PlotSpec`] for `signals` inside `plot`.
    ///
    /// - If `signals` is empty, selects up to the first 6 non-X signals in `plot`.
    /// - If any selected signal stores complex samples (such as an AC sweep), automatically
    ///   creates a dual-pane **Bode plot** (Magnitude in `dB` on top, Phase in `deg` below).
    pub fn from_signals(
        plot: &Plot,
        signals: &[&str],
        width: u32,
        height: u32,
    ) -> Result<Self, WaveformError> {
        let mut resolved: Vec<&Signal> = Vec::new();
        if signals.is_empty() {
            for (idx, sig) in plot.signals.iter().enumerate() {
                if idx == plot.x_index {
                    continue;
                }
                resolved.push(sig);
                if resolved.len() >= 6 {
                    break;
                }
            }
        } else {
            for &name in signals {
                let (_, sig) = plot
                    .signal_by_name(name)
                    .ok_or_else(|| WaveformError::SignalNotFound(name.to_owned()))?;
                resolved.push(sig);
            }
        }

        if resolved.is_empty() {
            return Err(WaveformError::SignalNotFound(
                "plot has no dependent signals".to_owned(),
            ));
        }

        let any_complex = resolved.iter().any(|s| s.data.is_complex());
        let panes = if any_complex {
            let mut mag_traces = Vec::with_capacity(resolved.len());
            let mut phase_traces = Vec::with_capacity(resolved.len());
            for sig in &resolved {
                let mut mag = TraceSpec::mag_db(sig.name.clone());
                mag.label = Some(format!("|{}| (dB)", sig.name));
                mag_traces.push(mag);
                let mut phase = TraceSpec::phase_deg(sig.name.clone());
                phase.label = Some(format!("∠{} (deg)", sig.name));
                phase_traces.push(phase);
            }
            let mut mag_pane = PaneSpec::new(mag_traces);
            mag_pane.title = Some("Magnitude".to_owned());
            mag_pane.y_unit_override = Some("dB".to_owned());

            let mut phase_pane = PaneSpec::new(phase_traces);
            phase_pane.title = Some("Phase".to_owned());
            phase_pane.y_unit_override = Some("deg".to_owned());

            vec![mag_pane, phase_pane]
        } else {
            let traces = resolved
                .iter()
                .map(|sig| TraceSpec::real(sig.name.clone()))
                .collect();
            vec![PaneSpec::new(traces)]
        };

        Ok(Self {
            width,
            height,
            x_scale: None,
            x_range: None,
            x_tick_step: None,
            panes,
            cursors: None,
            theme: PlotTheme::Dark,
            show_grid: true,
            show_minor_grid: true,
            show_legend: true,
            notes: Vec::new(),
            y_cursors: None,
            labels_inside: false,
        })
    }
}
