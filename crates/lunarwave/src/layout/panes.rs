// SPDX-License-Identifier: GPL-3.0-or-later
//! Pane layouts other than traces against the shared X axis: X-Y panes, logic lanes, and the
//! horizontal cursors any pane can carry.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::WaveformError;
use crate::expr::resolve_trace_signal;
use crate::layout::project::{
    extract_projected_y, map_x_norm, map_y_norm_for_scale, resolve_y_range_for_scale,
    samples_in_view,
};
use crate::layout::thin::{CurvePoint, GAP, clip_curve, thin_curve};
use crate::layout::{LayoutPane, LayoutPolyline, LayoutTick, compute_y_axis_ticks};
use crate::model::digital::{DigitalTrace, LogicWord, Radix, format_word};
use crate::model::units::compute_linear_ticks_with_step;
use crate::model::{DigitalLevel, Plot, ScaleMode, SignalData};
use crate::spec::{
    PaneSpec, PlotColor, PlotPoint, PlotRect, ThemePalette, TraceProjection, TraceSpec, YCursorSpec,
};

/// A horizontal cursor on a pane.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutYCursor {
    pub label: &'static str,
    pub value: f64,
    pub y_px: f32,
    pub color: PlotColor,
}

/// The horizontal axis of an X-Y pane.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutOwnX {
    pub min: f64,
    pub max: f64,
    pub unit: String,
    /// The signal plotted along it.
    pub label: String,
    pub ticks: Vec<LayoutTick>,
}

/// How one stretch of a logic lane is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneLevel {
    Low,
    High,
    Unknown,
    HighZ,
    /// A bus value, drawn as a box with its text.
    Value,
    /// More changes than pixels: drawn as a filled band.
    Busy,
}

/// One stretch of constant value in a lane, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutLaneSegment {
    pub x0: f32,
    pub x1: f32,
    pub level: LaneLevel,
    /// The value as text: `0`, `1`, `X`, `Z` or a bus value.
    pub text: String,
}

/// One logic lane of a lanes pane.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutLane {
    pub label: String,
    pub color: PlotColor,
    pub top: f32,
    pub height: f32,
    /// Bits in the lane's value.
    pub width: usize,
    pub segments: Vec<LayoutLaneSegment>,
}

/// Tallest a lane is drawn by default (before vertical zoom).
const MAX_LANE_HEIGHT: f32 = 30.0;
/// Shortest a lane can shrink to when zooming out vertically.
const MIN_LANE_HEIGHT: f32 = 8.0;

fn empty_pane(pane_spec: &PaneSpec, rect: PlotRect) -> LayoutPane {
    LayoutPane {
        title: pane_spec.title.clone(),
        rect,
        y_min: 0.0,
        y_max: 1.0,
        y_scale: ScaleMode::Linear,
        y_unit: String::new(),
        y_ticks: Vec::new(),
        y_minor_ticks: Vec::new(),
        right_y: None,
        polylines: Vec::new(),
        y_cursors: Vec::new(),
        own_x: None,
        lanes: Vec::new(),
    }
}

/// The digital form of a lane's trace: a digital trace read from a dump, a sampled signal, or
/// the bus of its members.
fn digital_trace<'a>(
    plot: &'a Plot,
    xs: &[f64],
    trace: &TraceSpec,
) -> Result<Cow<'a, DigitalTrace>, WaveformError> {
    let one_bit = |name: &str| -> Result<Cow<'a, DigitalTrace>, WaveformError> {
        if let Some(found) = plot.digital_trace(name) {
            return Ok(Cow::Borrowed(found));
        }
        let sig = resolve_trace_signal(plot, name)?;
        match &sig.data {
            SignalData::Digital(levels) => DigitalTrace::from_levels(name, xs, levels),
            _ => {
                let ys = extract_projected_y(&sig, TraceProjection::Real);
                let (low, high) = DigitalTrace::default_thresholds(&ys).unwrap_or((0.4, 0.6));
                DigitalTrace::from_analog(name, xs, &ys, low, high)
            }
        }
        .map(Cow::Owned)
    };
    if trace.bus.is_empty() {
        return one_bit(&trace.signal);
    }
    let members = trace
        .bus
        .iter()
        .map(|name| one_bit(name))
        .collect::<Result<Vec<_>, _>>()?;
    let refs: Vec<&DigitalTrace> = members.iter().map(AsRef::as_ref).collect();
    DigitalTrace::bus(trace.signal.clone(), &refs).map(Cow::Owned)
}

fn lane_level(word: &LogicWord) -> LaneLevel {
    match word.single() {
        Some(DigitalLevel::Low) => LaneLevel::Low,
        Some(DigitalLevel::High) => LaneLevel::High,
        Some(DigitalLevel::Unknown) => LaneLevel::Unknown,
        Some(DigitalLevel::HighZ) => LaneLevel::HighZ,
        None => LaneLevel::Value,
    }
}

/// A pane of logic lanes, one per visible trace.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_lanes_pane(
    plot_cache: &BTreeMap<usize, (&Plot, Vec<f64>)>,
    primary_plot_index: usize,
    x_min: f64,
    x_max: f64,
    x_scale: ScaleMode,
    pane_spec: &PaneSpec,
    radix: Radix,
    rect: PlotRect,
    palette: &ThemePalette,
) -> Result<LayoutPane, WaveformError> {
    let visible: Vec<&TraceSpec> = pane_spec.traces.iter().filter(|t| t.visible).collect();
    let mut pane = empty_pane(pane_spec, rect);
    if visible.is_empty() {
        return Ok(pane);
    }
    let count = visible.len();
    let default_h = (rect.h / count as f32).clamp(1.0, MAX_LANE_HEIGHT);
    let default_span = f64::from(rect.h / default_h);
    let default_y_max = count as f64;
    let default_y_min = default_y_max - default_span;
    let (y_min, y_max) = match pane_spec.y_range {
        Some((lo, hi)) if lo.is_finite() && hi.is_finite() && hi > lo => {
            let min_span = 1.0_f64;
            let max_span = f64::from(rect.h / MIN_LANE_HEIGHT).max(default_span);
            let span = (hi - lo).clamp(min_span, max_span);
            let mid = (lo + hi) * 0.5;
            (mid - span * 0.5, mid + span * 0.5)
        }
        _ => (default_y_min, default_y_max),
    };
    pane.y_min = y_min;
    pane.y_max = y_max;
    let lane_h = (rect.h / (y_max - y_min) as f32).max(1.0);
    let to_px = |t: f64| {
        map_x_norm(t, x_min, x_max, x_scale).map(|u| rect.x + (u.clamp(0.0, 1.0) as f32) * rect.w)
    };
    for (idx, trace) in visible.into_iter().enumerate() {
        let src = trace.plot_index.unwrap_or(primary_plot_index);
        let (plot, xs) = plot_cache.get(&src).ok_or(WaveformError::PlotNotFound)?;
        let digital = digital_trace(plot, xs, trace)?;
        let mut segments: Vec<LayoutLaneSegment> = Vec::new();
        for seg in digital.segments(x_min, x_max) {
            let (Some(x0), Some(x1)) = (to_px(seg.start), to_px(seg.end)) else {
                continue;
            };
            // Changes closer than a pixel merge into one busy stretch.
            if let Some(last) = segments.last_mut()
                && x1 - last.x0 < 1.0
            {
                last.x1 = x1;
                last.level = LaneLevel::Busy;
                last.text.clear();
                continue;
            }
            segments.push(LayoutLaneSegment {
                x0,
                x1,
                level: lane_level(seg.value),
                text: format_word(seg.value, radix),
            });
        }
        let lane_top_y = (count - idx) as f64;
        let top = rect.y + (y_max - lane_top_y) as f32 * lane_h;
        pane.lanes.push(LayoutLane {
            label: trace.label.clone().unwrap_or_else(|| trace.signal.clone()),
            color: trace
                .color
                .unwrap_or_else(|| palette.trace_colors[idx % palette.trace_colors.len()]),
            top,
            height: lane_h,
            width: digital.width,
            segments,
        });
    }
    Ok(pane)
}

/// An X-Y curve with more points than this, per pixel of pane width, is thinned.
const XY_POINTS_PER_PX: usize = 4;

/// A pane plotting each visible trace against `x_signal`, for the part of the shared X axis from
/// `x_min` to `x_max`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_xy_pane(
    plot_cache: &BTreeMap<usize, (&Plot, Vec<f64>)>,
    primary_plot_index: usize,
    x_min: f64,
    x_max: f64,
    x_scale: ScaleMode,
    pane_spec: &PaneSpec,
    x_signal: &str,
    rect: PlotRect,
    palette: &ThemePalette,
) -> Result<LayoutPane, WaveformError> {
    struct Curve {
        label: String,
        unit: String,
        color: PlotColor,
        trace: usize,
        pairs: Vec<CurvePoint>,
    }
    let mut curves = Vec::new();
    let (mut h_lo, mut h_hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut v_lo, mut v_hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut h_unit = String::new();
    for (idx, trace) in pane_spec.traces.iter().filter(|t| t.visible).enumerate() {
        let src = trace.plot_index.unwrap_or(primary_plot_index);
        let (plot, xs) = plot_cache.get(&src).ok_or(WaveformError::PlotNotFound)?;
        // A digital trace from a dump has no samples to pair; it shows in logic lanes.
        if plot.digital_trace(&trace.signal).is_some()
            && resolve_trace_signal(plot, &trace.signal).is_err()
        {
            continue;
        }
        let sig = resolve_trace_signal(plot, &trace.signal)?;
        let horizontal = resolve_trace_signal(plot, x_signal)?;
        if h_unit.is_empty() {
            h_unit.clone_from(&horizontal.unit);
        }
        let mut ys = extract_projected_y(&sig, trace.projection);
        let mut hs = extract_projected_y(&horizontal, TraceProjection::Real);
        for (h, v) in hs.iter_mut().zip(&mut ys) {
            if !h.is_finite() || !v.is_finite() {
                (*h, *v) = (f64::NAN, f64::NAN);
            }
        }
        // Both lists leave out the same samples, so their points belong together. Where the X axis
        // goes round outside the view, the curve has a gap.
        let in_view = |values: &[f64]| {
            samples_in_view(xs, values, (x_min, x_max), x_scale, ScaleMode::Linear)
        };
        let pairs: Vec<CurvePoint> = in_view(&hs)
            .into_iter()
            .zip(in_view(&ys))
            .map(|((at, horizontal), (_, vertical))| {
                if !(0.0..=1.0).contains(&at) {
                    return GAP;
                }
                let x = match x_scale {
                    ScaleMode::Linear => x_min + at * (x_max - x_min),
                    ScaleMode::Log10 => x_min * (x_max / x_min).powf(at),
                };
                CurvePoint {
                    x,
                    horizontal,
                    vertical,
                }
            })
            .collect();
        for &CurvePoint {
            horizontal: h,
            vertical: v,
            ..
        } in &pairs
        {
            h_lo = h_lo.min(h);
            h_hi = h_hi.max(h);
            v_lo = v_lo.min(v);
            v_hi = v_hi.max(v);
        }
        curves.push(Curve {
            label: format!(
                "{} vs {x_signal}",
                trace.label.clone().unwrap_or_else(|| sig.name.clone())
            ),
            unit: sig.unit.clone(),
            color: trace
                .color
                .unwrap_or_else(|| palette.trace_colors[idx % palette.trace_colors.len()]),
            trace: idx,
            pairs,
        });
    }
    let (y_min, y_max) =
        resolve_y_range_for_scale(v_lo, v_hi, pane_spec.y_range, ScaleMode::Linear)?;
    let (h_min, h_max) =
        resolve_y_range_for_scale(h_lo, h_hi, pane_spec.own_x_range, ScaleMode::Linear)?;
    let y_unit = pane_spec
        .y_unit_override
        .clone()
        .or_else(|| curves.first().map(|c| c.unit.clone()))
        .unwrap_or_default();
    let (y_ticks, y_minor_ticks) = compute_y_axis_ticks(
        rect,
        y_min,
        y_max,
        ScaleMode::Linear,
        pane_spec.y_tick_step,
        &y_unit,
    );
    let target = ((rect.w / 85.0).round() as usize).clamp(3, 14);
    let ticks = compute_linear_ticks_with_step(h_min, h_max, target, None, &h_unit)
        .major
        .into_iter()
        .filter_map(|t| {
            let u = map_x_norm(t.value, h_min, h_max, ScaleMode::Linear)?;
            (0.0..=1.0).contains(&u).then_some(LayoutTick {
                pos: rect.x + u as f32 * rect.w,
                value: t.value,
                label: t.label,
            })
        })
        .collect();
    let cap = (rect.w.max(64.0) as usize).saturating_mul(XY_POINTS_PER_PX);
    let polylines = curves
        .into_iter()
        .map(|curve| {
            let unit = |p: &CurvePoint| {
                (
                    (p.horizontal - h_min) / (h_max - h_min),
                    (p.vertical - y_min) / (y_max - y_min),
                )
            };
            let pixel = |p: &CurvePoint| {
                let (u, w) = unit(p);
                PlotPoint {
                    x: rect.x + u as f32 * rect.w,
                    y: rect.bottom() - w as f32 * rect.h,
                }
            };
            let shown = thin_curve(clip_curve(&curve.pairs, unit), pixel, rect, cap);
            let points = shown.iter().map(pixel).collect();
            let trace = pane_spec
                .traces
                .iter()
                .filter(|t| t.visible)
                .nth(curve.trace);
            LayoutPolyline {
                label: curve.label,
                unit: curve.unit,
                color: curve.color,
                line_width: trace.map_or(1.5, |t| t.line_width.clamp(0.5, 6.0)),
                line_style: trace.map(|t| t.line_style).unwrap_or_default(),
                y_axis: crate::spec::YAxisSide::Left,
                points,
                curve: shown,
            }
        })
        .collect();
    let mut pane = empty_pane(pane_spec, rect);
    pane.y_min = y_min;
    pane.y_max = y_max;
    pane.y_unit = y_unit;
    pane.y_ticks = y_ticks;
    pane.y_minor_ticks = y_minor_ticks;
    pane.polylines = polylines;
    pane.own_x = Some(LayoutOwnX {
        min: h_min,
        max: h_max,
        unit: h_unit,
        label: x_signal.to_owned(),
        ticks,
    });
    Ok(pane)
}

/// Put the horizontal cursors on their pane, where they fall inside its left axis.
pub(crate) fn place_y_cursors(
    panes: &mut [LayoutPane],
    cursors: Option<YCursorSpec>,
    palette: &ThemePalette,
) {
    let Some(spec) = cursors else {
        return;
    };
    let Some(pane) = panes.get_mut(spec.pane) else {
        return;
    };
    if !pane.lanes.is_empty() {
        return;
    }
    for (label, value, color) in [
        ("A", spec.a, palette.cursor_a),
        ("B", spec.b, palette.cursor_b),
    ] {
        if let Some(v) = map_y_norm_for_scale(value, pane.y_min, pane.y_max, pane.y_scale)
            && (0.0..=1.0).contains(&v)
        {
            pane.y_cursors.push(LayoutYCursor {
                label,
                value,
                y_px: pane.rect.bottom() - v as f32 * pane.rect.h,
                color,
            });
        }
    }
}

/// The value at `y_px` on `pane`'s left axis.
#[must_use]
pub fn pane_value_at(pane: &LayoutPane, y_px: f32) -> Option<f64> {
    if pane.rect.h <= 0.0 {
        return None;
    }
    let v = f64::from((pane.rect.bottom() - y_px) / pane.rect.h);
    match pane.y_scale {
        ScaleMode::Linear => Some(pane.y_min + v * (pane.y_max - pane.y_min)),
        ScaleMode::Log10 => {
            if pane.y_min <= 0.0 || pane.y_max <= 0.0 {
                return None;
            }
            let (lo, hi) = (pane.y_min.log10(), pane.y_max.log10());
            Some(10f64.powf(lo + v * (hi - lo)))
        }
    }
}

/// The index of the polyline in `pane` that passes closest to `(x, y)`, within `max_dist` pixels.
#[must_use]
pub fn nearest_polyline(pane: &LayoutPane, x: f32, y: f32, max_dist: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (idx, poly) in pane.polylines.iter().enumerate() {
        for pair in poly.points.windows(2) {
            let [a, b] = pair else { continue };
            let d = segment_distance(*a, *b, x, y);
            if d <= max_dist && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((idx, d));
            }
        }
    }
    best.map(|(idx, _)| idx)
}

fn segment_distance(a: PlotPoint, b: PlotPoint, x: f32, y: f32) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        (((x - a.x) * dx + (y - a.y) * dy) / len2).clamp(0.0, 1.0)
    };
    (x - (a.x + t * dx)).hypot(y - (a.y + t * dy))
}
