// SPDX-License-Identifier: GPL-3.0-or-later
//! What the host passes to the widget besides the data: chrome colours, where the viewer is
//! placed, and a place to record the rects of named controls.

use egui::{Color32, Rect};

/// Colours of the widget's own chrome (empty-state text, overview strip, drawer tables).
/// The plot itself takes its colours from a `PlotTheme`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveChrome {
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub danger: Color32,
    pub border_subtle: Color32,
    pub surface_elevated: Color32,
}

impl Default for WaveChrome {
    /// A dark chrome for hosts with no theme of their own.
    fn default() -> Self {
        Self {
            text_primary: Color32::from_rgb(0xeb, 0xdb, 0xb2),
            text_muted: Color32::from_rgb(0xa8, 0x99, 0x84),
            accent: Color32::from_rgb(0x83, 0xa5, 0x98),
            danger: Color32::from_rgb(0xfb, 0x49, 0x34),
            border_subtle: Color32::from_rgb(0x50, 0x49, 0x45),
            surface_elevated: Color32::from_rgb(0x3c, 0x38, 0x36),
        }
    }
}

/// Where the viewer is shown. The host maps its own placements onto these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    #[default]
    Closed,
    /// Docked beside or under the document.
    Docked,
    Floating,
    /// In an OS window of its own.
    Window,
    /// Filling the whole tab.
    FullPage,
}

impl Placement {
    /// Shown, but sharing the screen with something else.
    #[must_use]
    pub const fn is_beside(self) -> bool {
        matches!(self, Self::Docked | Self::Floating | Self::Window)
    }
}

/// Receives the names and rects of the widget's controls, for agents, tests and layout checks.
pub trait ControlSink {
    /// A control drawn this frame whose rect is not known.
    fn register(&mut self, id: &str);
    /// A control drawn this frame at `rect`.
    fn register_rect(&mut self, id: &str, rect: Rect);
}

/// A sink that keeps nothing, for hosts that do not track controls.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoControls;

impl ControlSink for NoControls {
    fn register(&mut self, _id: &str) {}
    fn register_rect(&mut self, _id: &str, _rect: Rect) {}
}
