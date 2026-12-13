// SPDX-License-Identifier: GPL-3.0-or-later
//! Building a [`Plot`] from a value-change dump, the way VCD and FST files store results: a tree
//! of scopes holding variables, then value changes over time. Both file readers fill this
//! builder, so the limits that keep a hostile file from using up memory live in one place.
//!
//! Logic variables become [`DigitalTrace`]s grouped by scope ([`DigitalGroup`]). Real variables
//! become analogue signals, held from one change to the next, on an X axis made of their change
//! times and the first and last time of the dump. Two names that share one signal (an alias)
//! each get the signal's trace.

use crate::WaveformError;
use crate::model::digital::{DigitalGroup, DigitalTrace, LogicWord, MAX_DIGITAL_CHANGES};
use crate::model::{DigitalLevel, MAX_POINTS_PER_SIGNAL, Plot, ScaleMode, Signal, SignalKind};

/// Most variable names a dump may declare, aliases included.
pub const MAX_DUMP_VARIABLES: usize = 100_000;
/// Widest logic variable, in bits.
pub const MAX_DUMP_WIDTH: usize = 4096;
/// Deepest nesting of scopes.
pub const MAX_SCOPE_DEPTH: usize = 64;
/// Most value changes kept across all variables, aliases counted once per name.
pub const MAX_DUMP_CHANGES: usize = 10_000_000;
/// Most bits kept across all changes, aliases counted once per name.
pub const MAX_DUMP_BITS: usize = 100_000_000;

/// What a variable holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DumpVarKind {
    /// Four-state logic, `width` bits.
    Logic { width: usize },
    /// A real number.
    Real,
}

/// A signal declared in a [`DumpBuilder`]; value changes refer to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DumpSignal(usize);

enum Store {
    Logic(DigitalTrace),
    Real(Vec<(f64, f64)>),
}

struct Name {
    scope: String,
    path: String,
    signal: usize,
}

/// Collects the scopes, variables and value changes of one dump and builds a [`Plot`].
pub struct DumpBuilder {
    seconds_per_tick: f64,
    scopes: Vec<String>,
    names: Vec<Name>,
    stores: Vec<Store>,
    /// How many names each signal has.
    name_counts: Vec<usize>,
    time: Option<u64>,
    first_time: Option<u64>,
    changes: usize,
    bits: usize,
}

fn limit(what: &'static str) -> WaveformError {
    WaveformError::LimitExceeded(what)
}

fn bad_value(msg: impl Into<String>) -> WaveformError {
    WaveformError::InvalidExpression(msg.into())
}

/// The four-state level of one value character: `0 1 x z`, plus the weak and unknown letters
/// some simulators write (`l h u w -`).
fn level_of(ch: u8) -> Option<DigitalLevel> {
    match ch {
        b'0' | b'l' | b'L' => Some(DigitalLevel::Low),
        b'1' | b'h' | b'H' => Some(DigitalLevel::High),
        b'z' | b'Z' => Some(DigitalLevel::HighZ),
        b'x' | b'X' | b'u' | b'U' | b'w' | b'W' | b'-' => Some(DigitalLevel::Unknown),
        _ => None,
    }
}

/// A logic word `width` bits wide from value text, most significant bit first. Shorter text is
/// extended on the left with `0`, or with `x` or `z` when that is its first character, as the
/// VCD standard says; longer text keeps its rightmost `width` bits.
pub fn parse_logic_text(text: &[u8], width: usize) -> Result<LogicWord, WaveformError> {
    if text.is_empty() {
        return Err(bad_value("empty logic value"));
    }
    let mut levels = Vec::with_capacity(width);
    for &ch in text.iter().skip(text.len().saturating_sub(width)) {
        let level = level_of(ch).ok_or_else(|| {
            bad_value(format!(
                "`{}` is not a logic value",
                char::from(ch).escape_default()
            ))
        })?;
        levels.push(level);
    }
    let pad = match levels.first() {
        Some(DigitalLevel::Unknown) => DigitalLevel::Unknown,
        Some(DigitalLevel::HighZ) => DigitalLevel::HighZ,
        _ => DigitalLevel::Low,
    };
    let mut bits = vec![pad; width.saturating_sub(levels.len())];
    bits.extend(levels);
    Ok(LogicWord { bits })
}

/// A variable's name as a dump file gives it, tidied: spaces inside it are dropped, and a bit
/// range that covers the whole variable (`count [3:0]` on a 4-bit variable) is left out, since
/// the width already says it. A single bit (`data [3]`) keeps its index.
#[must_use]
pub fn tidy_var_name(raw: &str, width: usize) -> String {
    let joined: String = raw.split_whitespace().collect();
    let whole_range = joined
        .strip_suffix(']')
        .and_then(|rest| rest.rfind('[').map(|open| (rest, open)))
        .and_then(|(rest, open)| {
            let (msb, lsb) = rest.get(open + 1..)?.split_once(':')?;
            let span = msb.parse::<i64>().ok()?.abs_diff(lsb.parse::<i64>().ok()?);
            (open > 0 && span.checked_add(1) == u64::try_from(width).ok())
                .then(|| rest.get(..open))
                .flatten()
        });
    whole_range.map_or(joined.clone(), str::to_owned)
}

impl DumpBuilder {
    /// A builder for a dump whose time unit is `seconds_per_tick` seconds.
    pub fn new(seconds_per_tick: f64) -> Result<Self, WaveformError> {
        if !(seconds_per_tick.is_finite() && seconds_per_tick > 0.0) {
            return Err(WaveformError::InvalidRange);
        }
        Ok(Self {
            seconds_per_tick,
            scopes: Vec::new(),
            names: Vec::new(),
            stores: Vec::new(),
            name_counts: Vec::new(),
            time: None,
            first_time: None,
            changes: 0,
            bits: 0,
        })
    }

    /// Enter a scope inside the current one.
    pub fn push_scope(&mut self, name: &str) -> Result<(), WaveformError> {
        if self.scopes.len() >= MAX_SCOPE_DEPTH {
            return Err(limit("scope nesting depth"));
        }
        let name = name.trim();
        self.scopes.push(if name.is_empty() {
            "_".to_owned()
        } else {
            name.to_owned()
        });
        Ok(())
    }

    /// Leave the current scope. Leaving the top level is ignored.
    pub fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn add_name(&mut self, name: &str, signal: usize) -> Result<(), WaveformError> {
        if self.names.len() >= MAX_DUMP_VARIABLES {
            return Err(limit("variable count"));
        }
        let scope = self.scopes.join(".");
        let leaf = name.trim();
        let path = if scope.is_empty() {
            leaf.to_owned()
        } else {
            format!("{scope}.{leaf}")
        };
        self.names.push(Name {
            scope,
            path,
            signal,
        });
        if let Some(count) = self.name_counts.get_mut(signal) {
            *count += 1;
        }
        Ok(())
    }

    /// Declare a new signal called `name` in the current scope.
    pub fn add_signal(
        &mut self,
        name: &str,
        kind: DumpVarKind,
    ) -> Result<DumpSignal, WaveformError> {
        let store = match kind {
            DumpVarKind::Logic { width } => {
                if width == 0 || width > MAX_DUMP_WIDTH {
                    return Err(limit("logic variable width"));
                }
                Store::Logic(DigitalTrace::new(String::new(), width))
            }
            DumpVarKind::Real => Store::Real(Vec::new()),
        };
        let signal = self.stores.len();
        self.stores.push(store);
        self.name_counts.push(0);
        self.add_name(name, signal)?;
        Ok(DumpSignal(signal))
    }

    /// Give `signal` another name in the current scope.
    pub fn add_alias(&mut self, signal: DumpSignal, name: &str) -> Result<(), WaveformError> {
        if signal.0 >= self.stores.len() {
            return Err(WaveformError::SignalNotFound(name.trim().to_owned()));
        }
        self.add_name(name, signal.0)
    }

    /// What `signal` holds.
    #[must_use]
    pub fn kind(&self, signal: DumpSignal) -> Option<DumpVarKind> {
        self.stores.get(signal.0).map(|s| match s {
            Store::Logic(trace) => DumpVarKind::Logic { width: trace.width },
            Store::Real(_) => DumpVarKind::Real,
        })
    }

    /// Move to `tick`. Time never goes backwards.
    pub fn set_time(&mut self, tick: u64) -> Result<(), WaveformError> {
        if self.time.is_some_and(|now| tick < now) {
            return Err(WaveformError::InvalidRange);
        }
        self.time = Some(tick);
        self.first_time.get_or_insert(tick);
        Ok(())
    }

    fn now_seconds(&self) -> f64 {
        self.time.unwrap_or(0) as f64 * self.seconds_per_tick
    }

    fn count_change(&mut self, signal: usize, width: usize) -> Result<(), WaveformError> {
        let names = self.name_counts.get(signal).copied().unwrap_or(1).max(1);
        self.changes = self.changes.saturating_add(names);
        self.bits = self.bits.saturating_add(names.saturating_mul(width));
        if self.changes > MAX_DUMP_CHANGES {
            return Err(limit("value change count"));
        }
        if self.bits > MAX_DUMP_BITS {
            return Err(limit("stored value size"));
        }
        Ok(())
    }

    /// Record a logic value written as text (`0110`, `x`, `z`) for `signal` at the current time.
    pub fn change_text(&mut self, signal: DumpSignal, text: &[u8]) -> Result<(), WaveformError> {
        let now = self.now_seconds();
        let width = match self.stores.get(signal.0) {
            Some(Store::Logic(trace)) => trace.width,
            Some(Store::Real(_)) => {
                // Some writers give a real variable as text; read it as a number.
                let value = std::str::from_utf8(text)
                    .ok()
                    .and_then(|t| t.trim().parse::<f64>().ok())
                    .ok_or_else(|| bad_value("a real variable holds a logic value"))?;
                return self.change_real(signal, value);
            }
            None => return Err(WaveformError::SignalNotFound(format!("#{}", signal.0))),
        };
        let word = parse_logic_text(text, width)?;
        self.count_change(signal.0, width)?;
        if let Some(Store::Logic(trace)) = self.stores.get_mut(signal.0) {
            trace.push_change(now, word)?;
        }
        Ok(())
    }

    /// Record a real value for `signal` at the current time.
    pub fn change_real(&mut self, signal: DumpSignal, value: f64) -> Result<(), WaveformError> {
        let now = self.now_seconds();
        match self.stores.get(signal.0) {
            Some(Store::Real(_)) => {}
            Some(Store::Logic(_)) => return Err(bad_value("a logic variable holds a real value")),
            None => return Err(WaveformError::SignalNotFound(format!("#{}", signal.0))),
        }
        self.count_change(signal.0, 1)?;
        if let Some(Store::Real(points)) = self.stores.get_mut(signal.0) {
            match points.last_mut() {
                Some(last) if last.0 == now => last.1 = value,
                _ => points.push((now, value)),
            }
        }
        Ok(())
    }

    /// Set every logic signal to unknown at the current time, as a VCD `$dumpoff` does.
    pub fn all_unknown(&mut self) -> Result<(), WaveformError> {
        let now = self.now_seconds();
        for idx in 0..self.stores.len() {
            let width = match self.stores.get(idx) {
                Some(Store::Logic(trace)) => trace.width,
                _ => continue,
            };
            self.count_change(idx, width)?;
            if let Some(Store::Logic(trace)) = self.stores.get_mut(idx) {
                trace.push_change(
                    now,
                    LogicWord {
                        bits: vec![DigitalLevel::Unknown; width],
                    },
                )?;
            }
        }
        Ok(())
    }

    /// True when no variable was declared.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Build the plot: `plot_name` names the kind of file, `title` and `date` come from it.
    pub fn finish(self, plot_name: &str, title: &str, date: &str) -> Result<Plot, WaveformError> {
        if self.names.is_empty() {
            return Err(WaveformError::SignalNotFound("any variable".to_owned()));
        }
        let start = self.first_time.unwrap_or(0) as f64 * self.seconds_per_tick;
        let end = (self.time.unwrap_or(0) as f64 * self.seconds_per_tick)
            .max(start + self.seconds_per_tick);
        if !(start.is_finite() && end.is_finite()) {
            return Err(WaveformError::NonFiniteAxis);
        }

        let mut xs: Vec<f64> = vec![start, end];
        for store in &self.stores {
            if let Store::Real(points) = store {
                xs.extend(points.iter().map(|p| p.0));
                if xs.len() > MAX_POINTS_PER_SIGNAL.saturating_mul(2) {
                    return Err(limit("real variable sample count"));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        xs.dedup();
        if xs.len() > MAX_POINTS_PER_SIGNAL {
            return Err(limit("real variable sample count"));
        }
        let mut signals = vec![Signal::new_real("time", SignalKind::Time, xs.clone())];

        let mut remaining = self.name_counts.clone();
        let mut stores: Vec<Option<Store>> = self.stores.into_iter().map(Some).collect();
        let mut groups: Vec<DigitalGroup> = Vec::new();
        for name in self.names {
            let last_use = remaining.get_mut(name.signal).is_some_and(|n| {
                *n = n.saturating_sub(1);
                *n == 0
            });
            let Some(slot) = stores.get_mut(name.signal) else {
                continue;
            };
            match slot {
                Some(Store::Real(points)) => {
                    signals.push(Signal::new_real(
                        name.path,
                        SignalKind::Generic,
                        hold_at(points, &xs),
                    ));
                }
                Some(Store::Logic(trace)) => {
                    let mut named = if last_use {
                        match slot.take() {
                            Some(Store::Logic(owned)) => owned,
                            _ => continue,
                        }
                    } else {
                        trace.clone()
                    };
                    named.name = name.path;
                    match groups.iter_mut().find(|g| g.scope == name.scope) {
                        Some(group) => group.traces.push(named),
                        None => groups.push(DigitalGroup {
                            name: name.scope.rsplit('.').next().unwrap_or("").to_owned(),
                            scope: name.scope,
                            traces: vec![named],
                        }),
                    }
                }
                None => {}
            }
        }

        let plot = Plot {
            title: title.trim().to_owned(),
            plot_name: plot_name.to_owned(),
            date: date.trim().to_owned(),
            x_index: 0,
            default_x_scale: ScaleMode::Linear,
            signals,
            corner: None,
            source_points: None,
            downsampled: false,
            digital: groups,
        };
        plot.validate()?;
        Ok(plot)
    }
}

/// The value of a real variable at each of `xs`, held from one change to the next; not a number
/// before its first change.
fn hold_at(points: &[(f64, f64)], xs: &[f64]) -> Vec<f64> {
    let mut out = Vec::with_capacity(xs.len());
    let mut next = 0usize;
    let mut value = f64::NAN;
    for &x in xs {
        while let Some(&(t, v)) = points.get(next) {
            if t > x {
                break;
            }
            value = v;
            next += 1;
        }
        out.push(value);
    }
    out
}

/// Check digital groups against the same limits a reader keeps, so saved data cannot get past
/// them either.
pub fn validate_groups(groups: &[DigitalGroup]) -> Result<(), WaveformError> {
    let mut traces = 0usize;
    let mut changes = 0usize;
    for group in groups {
        for trace in &group.traces {
            traces += 1;
            changes = changes.saturating_add(trace.changes.len());
            if traces > MAX_DUMP_VARIABLES {
                return Err(limit("variable count"));
            }
            if changes > MAX_DUMP_CHANGES || trace.changes.len() > MAX_DIGITAL_CHANGES {
                return Err(limit("value change count"));
            }
            if trace.width == 0 || trace.width > MAX_DUMP_WIDTH {
                return Err(limit("logic variable width"));
            }
            let mut last = f64::NEG_INFINITY;
            for change in &trace.changes {
                if !change.time.is_finite() {
                    return Err(WaveformError::NonFiniteAxis);
                }
                if change.time < last {
                    return Err(WaveformError::InvalidRange);
                }
                last = change.time;
                if change.value.bits.len() != trace.width {
                    return Err(bad_value(format!(
                        "value of {} bits on the {}-bit trace {}",
                        change.value.bits.len(),
                        trace.width,
                        trace.name
                    )));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
