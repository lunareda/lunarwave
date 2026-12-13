// SPDX-License-Identifier: GPL-3.0-or-later
//! Digital signals kept as lists of value changes, the way value-change dump files store them,
//! plus buses built from several one-bit signals and the text a bus value is shown as.
//!
//! A [`DigitalTrace`] can be filled from four-state samples, from an analogue trace through two
//! threshold levels, or change by change by a file reader.

use serde::{Deserialize, Serialize};

use crate::WaveformError;
use crate::model::DigitalLevel;

/// Most value changes one digital trace keeps.
pub const MAX_DIGITAL_CHANGES: usize = 1_000_000;
/// Widest bus that can be built.
pub const MAX_BUS_WIDTH: usize = 128;

/// A bus or one-bit value: its bits, most significant first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogicWord {
    pub bits: Vec<DigitalLevel>,
}

impl LogicWord {
    /// A one-bit value.
    #[must_use]
    pub fn bit(level: DigitalLevel) -> Self {
        Self { bits: vec![level] }
    }

    /// The level of a one-bit value, or `None` for a wider word.
    #[must_use]
    pub fn single(&self) -> Option<DigitalLevel> {
        match self.bits.as_slice() {
            [level] => Some(*level),
            _ => None,
        }
    }
}

/// The value a digital trace takes from `time` until its next change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DigitalChange {
    pub time: f64,
    pub value: LogicWord,
}

/// A digital signal or bus as a time-ordered list of value changes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DigitalTrace {
    pub name: String,
    /// Bits in every value.
    pub width: usize,
    pub changes: Vec<DigitalChange>,
}

/// How a bus value is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Radix {
    #[default]
    Hex,
    Binary,
    Decimal,
}

impl Radix {
    pub const ALL: [Self; 3] = [Self::Hex, Self::Binary, Self::Decimal];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hex => "Hexadecimal",
            Self::Binary => "Binary",
            Self::Decimal => "Decimal",
        }
    }
}

/// One stretch of constant value inside a time window.
#[derive(Debug, Clone, PartialEq)]
pub struct LogicSegment<'a> {
    pub start: f64,
    pub end: f64,
    pub value: &'a LogicWord,
}

impl DigitalTrace {
    /// An empty trace `width` bits wide.
    #[must_use]
    pub fn new(name: impl Into<String>, width: usize) -> Self {
        Self {
            name: name.into(),
            width,
            changes: Vec::new(),
        }
    }

    /// Record that the value becomes `value` at `time`. A change to the value the trace already
    /// has is dropped. Times must not go backwards.
    pub fn push_change(&mut self, time: f64, value: LogicWord) -> Result<(), WaveformError> {
        if !time.is_finite() {
            return Err(WaveformError::NonFiniteAxis);
        }
        if value.bits.len() != self.width {
            return Err(WaveformError::InvalidExpression(format!(
                "value of {} bits on a {}-bit trace",
                value.bits.len(),
                self.width
            )));
        }
        if let Some(last) = self.changes.last() {
            if time < last.time {
                return Err(WaveformError::InvalidRange);
            }
            if last.value == value {
                return Ok(());
            }
            if time == last.time {
                // Two changes at one time: the later one wins.
                self.changes.pop();
                return self.push_change(time, value);
            }
        }
        if self.changes.len() >= MAX_DIGITAL_CHANGES {
            return Err(WaveformError::LimitExceeded("digital trace change count"));
        }
        self.changes.push(DigitalChange { time, value });
        Ok(())
    }

    /// A one-bit trace from four-state samples taken at `xs`.
    pub fn from_levels(
        name: impl Into<String>,
        xs: &[f64],
        levels: &[DigitalLevel],
    ) -> Result<Self, WaveformError> {
        let mut trace = Self::new(name, 1);
        for (&x, &level) in xs.iter().zip(levels) {
            trace.push_change(x, LogicWord::bit(level))?;
        }
        Ok(trace)
    }

    /// A one-bit trace from analogue samples: high above `high`, low below `low`, and between
    /// the two it keeps its last level (unknown before the first clear level).
    pub fn from_analog(
        name: impl Into<String>,
        xs: &[f64],
        ys: &[f64],
        low: f64,
        high: f64,
    ) -> Result<Self, WaveformError> {
        if !(low.is_finite() && high.is_finite() && low <= high) {
            return Err(WaveformError::InvalidRange);
        }
        let mut trace = Self::new(name, 1);
        let mut level = DigitalLevel::Unknown;
        for (&x, &y) in xs.iter().zip(ys) {
            if !y.is_finite() {
                level = DigitalLevel::Unknown;
            } else if y > high {
                level = DigitalLevel::High;
            } else if y < low {
                level = DigitalLevel::Low;
            }
            trace.push_change(x, LogicWord::bit(level))?;
        }
        Ok(trace)
    }

    /// Threshold levels for [`Self::from_analog`]: 40 % and 60 % of the way from the lowest to the
    /// highest finite sample.
    #[must_use]
    pub fn default_thresholds(ys: &[f64]) -> Option<(f64, f64)> {
        let (lo, hi) = ys
            .iter()
            .filter(|y| y.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &y| {
                (lo.min(y), hi.max(y))
            });
        (lo <= hi).then(|| {
            let span = hi - lo;
            (lo + 0.4 * span, lo + 0.6 * span)
        })
    }

    /// A bus from `members`, the first member being the most significant bit.
    pub fn bus(name: impl Into<String>, members: &[&Self]) -> Result<Self, WaveformError> {
        let width: usize = members.iter().map(|m| m.width).sum();
        if members.is_empty() || width > MAX_BUS_WIDTH {
            return Err(WaveformError::LimitExceeded("bus width"));
        }
        let mut times: Vec<f64> = members
            .iter()
            .flat_map(|m| m.changes.iter().map(|c| c.time))
            .collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        let mut cursors = vec![0usize; members.len()];
        let mut bus = Self::new(name, width);
        for time in times {
            let mut bits = Vec::with_capacity(width);
            for (member, cursor) in members.iter().zip(cursors.iter_mut()) {
                while member
                    .changes
                    .get(*cursor + 1)
                    .is_some_and(|next| next.time <= time)
                {
                    *cursor += 1;
                }
                match member.changes.get(*cursor) {
                    Some(change) if change.time <= time => {
                        bits.extend_from_slice(&change.value.bits);
                    }
                    _ => bits.extend(std::iter::repeat_n(DigitalLevel::Unknown, member.width)),
                }
            }
            bus.push_change(time, LogicWord { bits })?;
        }
        Ok(bus)
    }

    /// The value at `time`, or `None` before the first change.
    #[must_use]
    pub fn value_at(&self, time: f64) -> Option<&LogicWord> {
        let after = self.changes.partition_point(|c| c.time <= time);
        after
            .checked_sub(1)
            .and_then(|i| self.changes.get(i))
            .map(|c| &c.value)
    }

    /// The stretches of constant value that overlap `[x_min, x_max]`, clipped to it.
    #[must_use]
    pub fn segments(&self, x_min: f64, x_max: f64) -> Vec<LogicSegment<'_>> {
        let mut out = Vec::new();
        if x_max <= x_min {
            return out;
        }
        let first = self
            .changes
            .partition_point(|c| c.time <= x_min)
            .saturating_sub(1);
        for (i, change) in self.changes.iter().enumerate().skip(first) {
            if change.time >= x_max {
                break;
            }
            let end = self
                .changes
                .get(i + 1)
                .map_or(x_max, |next| next.time.min(x_max));
            let start = change.time.max(x_min);
            if end > start {
                out.push(LogicSegment {
                    start,
                    end,
                    value: &change.value,
                });
            }
        }
        out
    }

    /// The time of the first change after `time` (or before it, going back).
    #[must_use]
    pub fn next_edge(&self, time: f64, forward: bool) -> Option<f64> {
        if forward {
            let i = self.changes.partition_point(|c| c.time <= time);
            self.changes.get(i).map(|c| c.time)
        } else {
            let i = self.changes.partition_point(|c| c.time < time);
            i.checked_sub(1)
                .and_then(|j| self.changes.get(j))
                .map(|c| c.time)
        }
    }
}

/// The text a value is shown as. A one-bit value is `0`, `1`, `X` or `Z`. In a wider value a
/// digit with an unknown bit is `X`, and a value that is all high impedance is `Z`.
#[must_use]
pub fn format_word(word: &LogicWord, radix: Radix) -> String {
    let bits = &word.bits;
    if bits.is_empty() {
        return String::new();
    }
    if bits.iter().all(|b| *b == DigitalLevel::HighZ) {
        return "Z".to_owned();
    }
    let unknown = |b: &DigitalLevel| matches!(b, DigitalLevel::Unknown | DigitalLevel::HighZ);
    match radix {
        Radix::Binary => bits.iter().map(|b| level_char(*b)).collect(),
        Radix::Decimal if bits.iter().any(unknown) => "X".to_owned(),
        Radix::Decimal => {
            let mut value: u128 = 0;
            for b in bits {
                value = (value << 1) | u128::from(*b == DigitalLevel::High);
            }
            value.to_string()
        }
        Radix::Hex => {
            // Pad on the left so the digits line up with whole nibbles.
            let pad = (4 - bits.len() % 4) % 4;
            let padded: Vec<DigitalLevel> = std::iter::repeat_n(DigitalLevel::Low, pad)
                .chain(bits.iter().copied())
                .collect();
            padded
                .chunks(4)
                .map(|nibble| {
                    if nibble.iter().any(unknown) {
                        'X'
                    } else {
                        let v = nibble.iter().fold(0u32, |acc, b| {
                            (acc << 1) | u32::from(*b == DigitalLevel::High)
                        });
                        char::from_digit(v, 16).map_or('X', |c| c.to_ascii_uppercase())
                    }
                })
                .collect()
        }
    }
}

const fn level_char(level: DigitalLevel) -> char {
    match level {
        DigitalLevel::Low => '0',
        DigitalLevel::High => '1',
        DigitalLevel::Unknown => 'X',
        DigitalLevel::HighZ => 'Z',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_merges_its_bits_and_reads_in_each_radix() -> Result<(), WaveformError> {
        let xs = [0.0, 1.0, 2.0, 3.0];
        let msb = DigitalTrace::from_analog("b1", &xs, &[0.0, 0.0, 1.8, 1.8], 0.7, 1.1)?;
        let lsb = DigitalTrace::from_levels(
            "b0",
            &xs,
            &[
                DigitalLevel::High,
                DigitalLevel::Low,
                DigitalLevel::High,
                DigitalLevel::Unknown,
            ],
        )?;
        let bus = DigitalTrace::bus("b", &[&msb, &lsb])?;
        let read = |t: f64, radix| bus.value_at(t).map(|w| format_word(w, radix));
        assert_eq!(read(0.5, Radix::Binary).as_deref(), Some("01"));
        assert_eq!(read(1.5, Radix::Decimal).as_deref(), Some("0"));
        assert_eq!(read(2.0, Radix::Hex).as_deref(), Some("3"));
        assert_eq!(read(3.5, Radix::Hex).as_deref(), Some("X"));
        assert_eq!(bus.next_edge(1.0, true), Some(2.0));
        assert_eq!(bus.segments(0.5, 2.5).len(), 3);
        Ok(())
    }
}
