// SPDX-License-Identifier: GPL-3.0-or-later
//! Which signals a new result shows before the user picks any.

use ferrosignal::{Plot, Signal, SignalData};

/// Most traces a new result starts with.
const MAX_TRACES: usize = 3;

/// How much a signal says about the circuit, the most first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Interest {
    /// A net the user named as an output.
    Output,
    /// Another net of the top sheet that changes.
    Changing,
    /// A net of the top sheet that stays at one value, such as a supply.
    Steady,
    /// A node inside a subcircuit or one without a name, or a supply in an AC result, which has
    /// no amplitude. Shown only when there is nothing else.
    Hidden,
}

/// The names of the signals to show first, in the order of the file: up to three voltages,
/// outputs before other nets and nets that change before supplies. A file without voltages gives
/// its first signals.
pub(super) fn default_trace_names(plot: &Plot) -> Vec<String> {
    let signals = || {
        let x = plot.x_index;
        plot.signals
            .iter()
            .enumerate()
            .filter(move |(idx, _)| *idx != x)
    };
    let mut ranked: Vec<(Interest, usize, &Signal)> = signals()
        .filter(|(_, s)| node_name(s).is_some())
        .map(|(idx, s)| (interest(s), idx, s))
        .collect();
    if ranked.is_empty() {
        return signals()
            .take(MAX_TRACES)
            .map(|(_, s)| s.name.clone())
            .collect();
    }
    ranked.sort_by_key(|(interest, idx, _)| (*interest, *idx));
    if ranked.iter().any(|(i, ..)| *i != Interest::Hidden) {
        ranked.retain(|(i, ..)| *i != Interest::Hidden);
    }
    ranked.truncate(MAX_TRACES);
    ranked.sort_by_key(|(_, idx, _)| *idx);
    ranked.into_iter().map(|(.., s)| s.name.clone()).collect()
}

/// `vout` of `v(vout)`, in lower case.
fn node_name(signal: &Signal) -> Option<String> {
    let name = signal.name.to_ascii_lowercase();
    let node = name.strip_prefix("v(")?;
    Some(node.strip_suffix(')').unwrap_or(node).to_owned())
}

fn interest(signal: &Signal) -> Interest {
    let node = node_name(signal).unwrap_or_default();
    let silent = match &signal.data {
        SignalData::Complex(v) => v.iter().all(|c| c.magnitude() == 0.0),
        SignalData::Real(_) | SignalData::Digital(_) => false,
    };
    if silent || node.contains(['.', '#']) {
        Interest::Hidden
    } else if node.contains("out") {
        Interest::Output
    } else if is_steady(&signal.data) {
        Interest::Steady
    } else {
        Interest::Changing
    }
}

/// Whether a real signal stays at one value, within what a simulator rounds to.
fn is_steady(data: &SignalData) -> bool {
    let SignalData::Real(values) = data else {
        return false;
    };
    let Some(first) = values.first().filter(|_| values.len() > 1) else {
        return false;
    };
    let tolerance = first.abs() * 1e-6 + 1e-9;
    values.iter().all(|v| (v - first).abs() <= tolerance)
}
