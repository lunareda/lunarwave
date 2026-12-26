// SPDX-License-Identifier: GPL-3.0-or-later
//! What the waveform viewer keeps between frames on a phone. The host draws the
//! phone's button row and sheets; the plot reads this state for touch input.

use crate::menus::ContextZone;
use crate::state::options::WaveformSideTab;

/// How far from a cursor line, either side, a finger still grabs it: a 44 pt handle.
pub const CURSOR_GRAB: f32 = 22.0;

/// A sheet the viewer opens on a phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneWaveSheet {
    Signals,
    Cursors,
    Measure,
    Stats,
    Spectrum,
    Notes,
    More,
}

impl PhoneWaveSheet {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Signals => "signals",
            Self::Cursors => "cursors",
            Self::Measure => "measure",
            Self::Stats => "stats",
            Self::Spectrum => "spectrum",
            Self::Notes => "notes",
            Self::More => "more",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Signals => "Signals",
            Self::Cursors => "Cursors",
            Self::Measure => "Measure",
            Self::Stats => "Stats",
            Self::Spectrum => "Spectrum",
            Self::Notes => "Notes",
            Self::More => "More",
        }
    }

    pub const fn tab(self) -> Option<WaveformSideTab> {
        match self {
            Self::Signals => Some(WaveformSideTab::Signals),
            Self::Cursors => Some(WaveformSideTab::Cursors),
            Self::Measure => Some(WaveformSideTab::Measure),
            Self::Stats => Some(WaveformSideTab::Measurements),
            Self::Spectrum => Some(WaveformSideTab::Spectrum),
            Self::Notes => Some(WaveformSideTab::Notes),
            Self::More => None,
        }
    }
}

/// What the viewer keeps between frames on a phone.
#[derive(Debug, Clone, Default)]
pub struct WaveformPhone {
    /// Laid out for a phone this frame.
    pub on: bool,
    /// The open sheet, if any.
    pub sheet: Option<PhoneWaveSheet>,
    /// The trace or pane menu a long press opened, as an action sheet.
    pub menu: Option<ContextZone>,
    /// The next tap on the plot places cursor B.
    pub next_is_b: bool,
    /// A one-finger drag pans the X axis.
    pub panning: bool,
    /// Two fingers have touched since the last press: no tap or drag until a new one.
    pub two_fingers: bool,
}
