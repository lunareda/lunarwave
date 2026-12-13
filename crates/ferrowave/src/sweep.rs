// SPDX-License-Identifier: GPL-3.0-or-later
//! Sweep families: plots of the same analysis run at different values of one parameter, drawn
//! together with a colour scale and a legend of the swept value.
//!
//! A plot belongs to a family when its run label reads `name=value` (for example `rload=10k`),
//! and every plot in the family names the same parameter.

use crate::model::WaveformDataset;
use crate::spec::{PlotColor, ThemePalette};

/// A plot's place in a sweep: the parameter's name and value.
#[derive(Debug, Clone, PartialEq)]
pub struct SweepValue {
    pub parameter: String,
    pub value: f64,
}

/// One plot of a family.
#[derive(Debug, Clone, PartialEq)]
pub struct FamilyMember {
    pub plot_index: usize,
    pub value: f64,
    /// The value as the run label wrote it.
    pub label: String,
}

/// Plots run at different values of one parameter, lowest value first.
#[derive(Debug, Clone, PartialEq)]
pub struct SweepFamily {
    pub parameter: String,
    pub members: Vec<FamilyMember>,
}

/// Read `name=value` from a run label. The value may carry an SI suffix (`f p n u m k meg g t`)
/// and a unit after it (`10kohm`, `2.5u`).
#[must_use]
pub fn parse_sweep_label(label: &str) -> Option<(SweepValue, String)> {
    let (name, raw) = label.split_once('=')?;
    let name = name.trim();
    let raw = raw.trim();
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let value = parse_si_number(raw)?;
    Some((
        SweepValue {
            parameter: name.to_owned(),
            value,
        },
        raw.to_owned(),
    ))
}

fn parse_si_number(raw: &str) -> Option<f64> {
    let lower = raw.to_ascii_lowercase();
    let split = lower
        .char_indices()
        .find(|&(i, c)| {
            !(c.is_ascii_digit()
                || c == '.'
                || ((c == '-' || c == '+') && (i == 0 || lower[..i].ends_with('e')))
                || (c == 'e'
                    && lower[i + 1..]
                        .chars()
                        .next()
                        .is_some_and(|n| n.is_ascii_digit() || n == '-' || n == '+')))
        })
        .map_or(lower.len(), |(i, _)| i);
    let digits = &lower[..split];
    digits.parse::<f64>().ok()?;
    let suffix = &lower[split..];
    let exponent = if suffix.starts_with("meg") {
        6
    } else {
        match suffix.chars().next() {
            None => 0,
            Some('f') => -15,
            Some('p') => -12,
            Some('n') => -9,
            Some('u') | Some('µ') => -6,
            Some('m') => -3,
            Some('k') => 3,
            Some('g') => 9,
            Some('t') => 12,
            // A unit with no scale, such as `v` or `ohm`.
            Some(c) if c.is_alphabetic() => 0,
            Some(_) => return None,
        }
    };
    // Scale in decimal, so `2.5u` reads as exactly the nearest double to 2.5e-6.
    let value: f64 = if digits.contains('e') {
        digits.parse::<f64>().ok()? * 10f64.powi(exponent)
    } else {
        format!("{digits}e{exponent}").parse().ok()?
    };
    value.is_finite().then_some(value)
}

/// The family that the plots at `plot_indices` form, if every one of them has a run label naming
/// the same parameter and there are at least two.
#[must_use]
pub fn sweep_family(dataset: &WaveformDataset, plot_indices: &[usize]) -> Option<SweepFamily> {
    if plot_indices.len() < 2 {
        return None;
    }
    let mut parameter: Option<String> = None;
    let mut members = Vec::with_capacity(plot_indices.len());
    for &plot_index in plot_indices {
        let label = dataset.plots.get(plot_index)?.corner.as_deref()?;
        let (sweep, raw) = parse_sweep_label(label)?;
        match &parameter {
            Some(name) if !name.eq_ignore_ascii_case(&sweep.parameter) => return None,
            Some(_) => {}
            None => parameter = Some(sweep.parameter),
        }
        members.push(FamilyMember {
            plot_index,
            value: sweep.value,
            label: raw,
        });
    }
    members.sort_by(|a, b| a.value.total_cmp(&b.value));
    Some(SweepFamily {
        parameter: parameter?,
        members,
    })
}

impl SweepFamily {
    /// The colour of member `rank` of `count`, on a scale from the palette's first trace colour
    /// through its third to its second.
    #[must_use]
    pub fn color(palette: &ThemePalette, rank: usize, count: usize) -> PlotColor {
        let t = if count <= 1 {
            0.0
        } else {
            rank as f32 / (count - 1) as f32
        };
        let [first, second, third, ..] = palette.trace_colors;
        if t <= 0.5 {
            mix(first, third, t * 2.0)
        } else {
            mix(third, second, (t - 0.5) * 2.0)
        }
    }

    /// The legend text for member `rank`.
    #[must_use]
    pub fn legend(&self, rank: usize) -> Option<String> {
        self.members
            .get(rank)
            .map(|m| format!("{}={}", self.parameter, m.label))
    }

    /// The rank of the member drawn from `plot_index`.
    #[must_use]
    pub fn rank_of(&self, plot_index: usize) -> Option<usize> {
        self.members.iter().position(|m| m.plot_index == plot_index)
    }
}

fn mix(a: PlotColor, b: PlotColor, t: f32) -> PlotColor {
    let t = t.clamp(0.0, 1.0);
    let channel = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    PlotColor::rgba(
        channel(a.r, b.r),
        channel(a.g, b.g),
        channel(a.b, b.b),
        channel(a.a, b.a),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_labels_name_a_parameter_and_its_value() {
        let read = |s: &str| parse_sweep_label(s).map(|(v, _)| (v.parameter, v.value));
        assert_eq!(read("rload=10k"), Some(("rload".to_owned(), 10e3)));
        assert_eq!(read("vdd = 1.8"), Some(("vdd".to_owned(), 1.8)));
        assert_eq!(read("w=2.5u"), Some(("w".to_owned(), 2.5e-6)));
        assert_eq!(read("r=1meg"), Some(("r".to_owned(), 1e6)));
        assert_eq!(read("c=1e-12"), Some(("c".to_owned(), 1e-12)));
        assert_eq!(read("tt"), None);
    }
}
