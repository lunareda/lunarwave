// SPDX-License-Identifier: GPL-3.0-or-later
//! Renderer-agnostic waveform plot layout and min-max pixel-column decimation.

pub(crate) mod labels;
pub(crate) mod notes;
pub(crate) mod panes;
mod project;
mod thin;
pub use thin::CurvePoint;

use std::collections::BTreeMap;

use crate::WaveformError;
use crate::expr::resolve_trace_signal;
pub use crate::layout::labels::elide_middle;
use crate::layout::labels::{room_for_names, room_for_ticks};
pub use crate::layout::notes::LayoutNote;
use crate::layout::notes::layout_notes;
pub use crate::layout::panes::{
    LaneLevel, LayoutLane, LayoutLaneSegment, LayoutOwnX, LayoutYCursor,
};
use crate::layout::panes::{build_lanes_pane, build_xy_pane, place_y_cursors};
use crate::layout::project::{
    extract_projected_y, finalize_x_range, map_x_norm, map_y_norm_for_scale, project_and_decimate,
    resolve_x_range, resolve_y_range_for_scale, samples_in_view,
};
use crate::model::units::{compute_linear_ticks_with_step, compute_log10_ticks_with_minor};
use crate::model::{Plot, ScaleMode, WaveformDataset};
use crate::spec::{
    LineStyle, MAX_PLOT_DIM, MIN_PLOT_DIM, PaneMode, PaneSpec, PlotColor, PlotPoint, PlotRect,
    PlotSpec, ThemePalette, TraceProjection, YAxisSide,
};

/// Positioned axis tick in screen-pixel space.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutTick {
    pub pos: f32,
    pub value: f64,
    pub label: String,
}

/// Projected screen polyline ready for SVG, `tiny-skia`, or `egui::Painter`.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutPolyline {
    pub label: String,
    pub unit: String,
    pub color: PlotColor,
    pub line_width: f32,
    pub line_style: LineStyle,
    pub y_axis: YAxisSide,
    /// The corners of the line. A point that is not finite ends one line; see [`Self::lines`].
    pub points: Vec<PlotPoint>,
    /// In an X-Y pane, what each of `points` stands for.
    pub curve: Vec<CurvePoint>,
}

impl LayoutPolyline {
    /// The unbroken lines to draw, one after the other.
    pub fn lines(&self) -> impl Iterator<Item = &[PlotPoint]> {
        self.points
            .split(|point| !point.is_drawn())
            .filter(|line| !line.is_empty())
    }
}

/// The place on an X-Y curve next to the pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveHit {
    /// Index of the curve in [`LayoutPane::polylines`].
    pub polyline: usize,
    pub point: CurvePoint,
    pub pixel: PlotPoint,
}

impl LayoutPane {
    /// The visible place on an X-Y curve closest to a pixel, at most `max_dist` pixels away.
    #[must_use]
    pub fn nearest_on_curve(&self, x: f32, y: f32, max_dist: f32) -> Option<CurveHit> {
        let mut best: Option<(f32, CurveHit)> = None;
        for (polyline, line) in self.polylines.iter().enumerate() {
            for (ends, values) in line.points.windows(2).zip(line.curve.windows(2)) {
                let ([a, b], [from, to]) = (ends, values) else {
                    continue;
                };
                if !a.is_drawn() || !b.is_drawn() {
                    continue;
                }
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let len2 = dx * dx + dy * dy;
                let t = if len2 <= f32::EPSILON {
                    0.0
                } else {
                    (((x - a.x) * dx + (y - a.y) * dy) / len2).clamp(0.0, 1.0)
                };
                let pixel = PlotPoint {
                    x: a.x + t * dx,
                    y: a.y + t * dy,
                };
                let dist = (x - pixel.x).hypot(y - pixel.y);
                let r = self.rect;
                let shown =
                    (r.x..=r.right()).contains(&pixel.x) && (r.y..=r.bottom()).contains(&pixel.y);
                if shown && dist <= max_dist && best.as_ref().is_none_or(|(d, _)| dist < *d) {
                    let point = from.toward(to, f64::from(t));
                    let hit = CurveHit {
                        polyline,
                        point,
                        pixel,
                    };
                    best = Some((dist, hit));
                }
            }
        }
        best.map(|(_, hit)| hit)
    }
}

/// Right-side secondary Y axis geometry when a pane contains right-axis traces.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutRightAxis {
    pub y_min: f64,
    pub y_max: f64,
    pub y_scale: ScaleMode,
    pub y_unit: String,
    pub y_ticks: Vec<LayoutTick>,
}

/// Computed screen geometry for one pane inside [`PlotLayout`].
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutPane {
    pub title: Option<String>,
    pub rect: PlotRect,
    pub y_min: f64,
    pub y_max: f64,
    pub y_scale: ScaleMode,
    pub y_unit: String,
    pub y_ticks: Vec<LayoutTick>,
    pub y_minor_ticks: Vec<f32>,
    pub right_y: Option<LayoutRightAxis>,
    pub polylines: Vec<LayoutPolyline>,
    pub y_cursors: Vec<LayoutYCursor>,
    /// The pane's own horizontal axis, for an X-Y pane.
    pub own_x: Option<LayoutOwnX>,
    /// Logic lanes, for a lanes pane (which then has no polylines).
    pub lanes: Vec<LayoutLane>,
}

/// Computed vertical cursor marker inside [`PlotLayout`].
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutCursor {
    pub label: &'static str,
    pub x_value: f64,
    pub x_px: f32,
    pub color: PlotColor,
}

/// Complete renderer-agnostic plot geometry produced by [`build_plot_layout`].
#[derive(Debug, Clone, PartialEq)]
pub struct PlotLayout {
    pub width: u32,
    pub height: u32,
    pub palette: ThemePalette,
    pub title: String,
    pub x_unit: String,
    pub x_scale: ScaleMode,
    pub x_min: f64,
    pub x_max: f64,
    pub x_ticks: Vec<LayoutTick>,
    pub x_minor_ticks: Vec<f32>,
    pub panes: Vec<LayoutPane>,
    pub cursors: Vec<LayoutCursor>,
    pub notes: Vec<LayoutNote>,
    pub show_grid: bool,
    pub show_minor_grid: bool,
    pub show_legend: bool,
    /// Axis labels are drawn inside the panes ([`PlotSpec::labels_inside`]).
    pub labels_inside: bool,
}

impl PlotLayout {
    /// Top and bottom of each group of neighbouring panes with the shared X axis. A place on that
    /// axis, such as a cursor, means nothing in an X-Y pane.
    #[must_use]
    pub fn shared_x_spans(&self) -> Vec<(f32, f32)> {
        let mut spans: Vec<(f32, f32)> = Vec::new();
        let mut open = false;
        for pane in &self.panes {
            if pane.own_x.is_some() {
                open = false;
                continue;
            }
            match spans.last_mut() {
                Some(span) if open => span.1 = pane.rect.bottom(),
                _ => spans.push((pane.rect.y, pane.rect.bottom())),
            }
            open = true;
        }
        spans
    }
}

/// Strip SPICE comment markers (`*`) and `sch_path:` prefixes from raw plot titles.
#[must_use]
pub fn clean_plot_title(raw: &str) -> String {
    let mut s = raw.trim().trim_start_matches('*').trim();
    if s.get(..9)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("sch_path:"))
    {
        s = s[9..].trim();
        if let Some(base) = s.rsplit(['/', '\\']).next()
            && !base.is_empty()
        {
            s = base;
        }
    }
    s.trim().to_owned()
}

/// Compute a complete [`PlotLayout`] from a single `plot` and `spec`.
pub fn build_plot_layout(plot: &Plot, spec: &PlotSpec) -> Result<PlotLayout, WaveformError> {
    build_layout_inner(|idx| (idx == 0).then_some(plot), 0, spec)
}

/// Compute a complete [`PlotLayout`] overlaying traces from one or more compatible plots
/// inside `dataset` (each trace projects against its own `TraceSpec::plot_index`, defaulting to
/// `primary_plot_index`, onto a shared union X range).
pub fn build_multi_plot_layout(
    dataset: &WaveformDataset,
    primary_plot_index: usize,
    spec: &PlotSpec,
) -> Result<PlotLayout, WaveformError> {
    build_layout_inner(|idx| dataset.plots.get(idx), primary_plot_index, spec)
}

/// [`build_multi_plot_layout`] with one more plot after the dataset's own:
/// traces whose `plot_index` is `dataset.plots.len()` read from `extra`, such
/// as the previous run kept as a reference.
pub fn build_layout_with_extra(
    dataset: &WaveformDataset,
    extra: Option<&Plot>,
    primary_plot_index: usize,
    spec: &PlotSpec,
) -> Result<PlotLayout, WaveformError> {
    let len = dataset.plots.len();
    build_layout_inner(
        |idx| {
            dataset
                .plots
                .get(idx)
                .or_else(|| extra.filter(|_| idx == len))
        },
        primary_plot_index,
        spec,
    )
}

fn build_layout_inner<'a>(
    get_plot: impl Fn(usize) -> Option<&'a Plot>,
    primary_plot_index: usize,
    spec: &PlotSpec,
) -> Result<PlotLayout, WaveformError> {
    let room = room_for_names(spec);
    let layout = build_layout_with_room(&get_plot, primary_plot_index, spec, room)?;
    let needed = room_for_ticks(&layout);
    if layout.labels_inside || needed <= room {
        return Ok(layout);
    }
    build_layout_with_room(&get_plot, primary_plot_index, spec, needed)
}

/// The layout with `label_room` left of its panes.
fn build_layout_with_room<'a>(
    get_plot: &impl Fn(usize) -> Option<&'a Plot>,
    primary_plot_index: usize,
    spec: &PlotSpec,
    label_room: f32,
) -> Result<PlotLayout, WaveformError> {
    if spec.width < MIN_PLOT_DIM
        || spec.height < MIN_PLOT_DIM
        || spec.width > MAX_PLOT_DIM
        || spec.height > MAX_PLOT_DIM
    {
        return Err(WaveformError::InvalidDimensions {
            width: spec.width,
            height: spec.height,
            max: MAX_PLOT_DIM,
        });
    }
    if spec.panes.is_empty() {
        return Err(WaveformError::InvalidRange);
    }

    let primary_plot = get_plot(primary_plot_index).ok_or(WaveformError::PlotNotFound)?;
    primary_plot.validate()?;

    let mut plot_cache: BTreeMap<usize, (&'a Plot, Vec<f64>)> = BTreeMap::new();
    let primary_xs = primary_plot
        .x_values()
        .ok_or(WaveformError::NonFiniteAxis)?;
    if primary_xs.is_empty() {
        return Err(WaveformError::InvalidRange);
    }
    plot_cache.insert(primary_plot_index, (primary_plot, primary_xs));

    for pane in &spec.panes {
        for tr in &pane.traces {
            if !tr.visible {
                continue;
            }
            let src_idx = tr.plot_index.unwrap_or(primary_plot_index);
            if let std::collections::btree_map::Entry::Vacant(entry) = plot_cache.entry(src_idx) {
                let p = get_plot(src_idx).ok_or(WaveformError::PlotNotFound)?;
                p.validate()?;
                let p_xs = p.x_values().ok_or(WaveformError::NonFiniteAxis)?;
                if p_xs.is_empty() {
                    return Err(WaveformError::InvalidRange);
                }
                entry.insert((p, p_xs));
            }
        }
    }

    let x_sig = primary_plot
        .x_signal()
        .ok_or_else(|| WaveformError::SignalNotFound("x_axis".to_owned()))?;
    let x_scale = spec.x_scale.unwrap_or(primary_plot.default_x_scale);
    let (x_min, x_max) = if let Some(explicit) = spec.x_range {
        resolve_x_range(&[], Some(explicit), x_scale)?
    } else if plot_cache.len() == 1
        && let Some((_, xs)) = plot_cache.get(&primary_plot_index)
    {
        resolve_x_range(xs, None, x_scale)?
    } else {
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        for (_, xs) in plot_cache.values() {
            for &x in xs {
                if !x.is_finite() {
                    continue;
                }
                if x_scale == ScaleMode::Log10 && x <= 0.0 {
                    continue;
                }
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
        finalize_x_range(min_x, max_x, x_scale)?
    };
    let x_unit = if x_sig.unit.is_empty() {
        x_sig.kind.default_unit().to_owned()
    } else {
        x_sig.unit.clone()
    };

    let has_right_axis = spec.panes.iter().any(|pane| {
        pane.traces
            .iter()
            .any(|t| t.visible && t.y_axis == YAxisSide::Right)
    });
    let palette = spec.theme.palette();
    // With the labels inside, only a thin edge and a strip for the title and
    // the cursor tags are kept.
    let (pad_left, pad_right, pad_top, pad_bottom) = if spec.labels_inside {
        (2.0_f32, 2.0_f32, 42.0_f32, 2.0_f32)
    } else {
        (
            label_room,
            if has_right_axis { 68.0_f32 } else { 24.0_f32 },
            40.0_f32,
            36.0_f32,
        )
    };
    let pane_gap = 22.0_f32;

    let total_w = (spec.width as f32 - pad_left - pad_right).max(24.0);
    let total_h = (spec.height as f32 - pad_top - pad_bottom).max(24.0);
    let n_panes = spec.panes.len() as f32;
    let avail_h = (total_h - pane_gap * (n_panes - 1.0)).max(24.0);
    let pane_weights: Vec<f32> = spec
        .panes
        .iter()
        .map(|p| {
            if p.height_weight.is_finite() {
                p.height_weight.clamp(0.2, 8.0)
            } else {
                1.0
            }
        })
        .collect();
    let total_weight: f32 = pane_weights.iter().sum::<f32>().max(0.2);

    let x_target = ((total_w / 85.0).round() as usize).clamp(3, 14);
    let x_tick_set = match x_scale {
        ScaleMode::Linear => {
            compute_linear_ticks_with_step(x_min, x_max, x_target, spec.x_tick_step, &x_unit)
        }
        ScaleMode::Log10 => compute_log10_ticks_with_minor(x_min, x_max, &x_unit),
    };
    let x_ticks = x_tick_set
        .major
        .into_iter()
        .filter_map(|t| {
            let u = map_x_norm(t.value, x_min, x_max, x_scale)?;
            Some(LayoutTick {
                pos: pad_left + (u as f32) * total_w,
                value: t.value,
                label: t.label,
            })
        })
        .collect();
    let x_minor_ticks = x_tick_set
        .minor
        .into_iter()
        .filter_map(|v| {
            let u = map_x_norm(v, x_min, x_max, x_scale)?;
            (0.0..=1.0)
                .contains(&u)
                .then_some(pad_left + (u as f32) * total_w)
        })
        .collect();

    let mut panes = Vec::with_capacity(spec.panes.len());
    let mut pane_y = pad_top;
    for (pane_idx, pane_spec) in spec.panes.iter().enumerate() {
        let weight = pane_weights.get(pane_idx).copied().unwrap_or(1.0);
        let pane_h = avail_h * (weight / total_weight);
        let rect = PlotRect {
            x: pad_left,
            y: pane_y,
            w: total_w,
            h: pane_h,
        };
        pane_y += pane_h + pane_gap;
        let pane = build_pane(
            &plot_cache,
            primary_plot_index,
            x_min,
            x_max,
            x_scale,
            pane_spec,
            rect,
            &palette,
        )?;
        panes.push(pane);
    }

    place_y_cursors(&mut panes, spec.y_cursors, &palette);

    let mut cursors = Vec::new();
    if let Some((ca, cb)) = spec.cursors {
        for (label, val, color) in [("A", ca, palette.cursor_a), ("B", cb, palette.cursor_b)] {
            if let Some(u) = map_x_norm(val, x_min, x_max, x_scale)
                && (0.0..=1.0).contains(&u)
            {
                cursors.push(LayoutCursor {
                    label,
                    x_value: val,
                    x_px: pad_left + (u as f32) * total_w,
                    color,
                });
            }
        }
    }

    let notes = layout_notes(
        &spec.notes,
        &panes,
        x_min,
        x_max,
        x_scale,
        pad_left,
        total_w,
    );

    let clean_title = clean_plot_title(&primary_plot.title);
    let mut title = if primary_plot.plot_name.is_empty() {
        clean_title
    } else if clean_title.is_empty() {
        primary_plot.plot_name.clone()
    } else {
        format!("{clean_title} — {}", primary_plot.plot_name)
    };
    if plot_cache.len() > 1 {
        let tags: Vec<String> = plot_cache
            .iter()
            .map(|(&idx, (p, _))| p.display_label(idx))
            .collect();
        if !tags.is_empty() {
            title = if title.is_empty() {
                format!("[{}]", tags.join(", "))
            } else {
                format!("{title} [{}]", tags.join(", "))
            };
        }
    }

    Ok(PlotLayout {
        width: spec.width,
        height: spec.height,
        palette,
        title,
        x_unit,
        x_scale,
        x_min,
        x_max,
        x_ticks,
        x_minor_ticks,
        panes,
        cursors,
        notes,
        show_grid: spec.show_grid,
        show_minor_grid: spec.show_minor_grid,
        show_legend: spec.show_legend,
        labels_inside: spec.labels_inside,
    })
}

struct ResolvedSeries {
    label: String,
    unit: String,
    color: PlotColor,
    line_width: f32,
    line_style: LineStyle,
    y_axis: YAxisSide,
    /// From [`samples_in_view`].
    samples: Vec<(f64, f64)>,
}

#[allow(clippy::too_many_arguments)]
fn build_pane(
    plot_cache: &BTreeMap<usize, (&Plot, Vec<f64>)>,
    primary_plot_index: usize,
    x_min: f64,
    x_max: f64,
    x_scale: ScaleMode,
    pane_spec: &PaneSpec,
    rect: PlotRect,
    palette: &ThemePalette,
) -> Result<LayoutPane, WaveformError> {
    match &pane_spec.mode {
        PaneMode::Analog => {}
        PaneMode::Lanes { radix } => {
            return build_lanes_pane(
                plot_cache,
                primary_plot_index,
                x_min,
                x_max,
                x_scale,
                pane_spec,
                *radix,
                rect,
                palette,
            );
        }
        PaneMode::Xy { x_signal } => {
            return build_xy_pane(
                plot_cache,
                primary_plot_index,
                x_min,
                x_max,
                x_scale,
                pane_spec,
                x_signal,
                rect,
                palette,
            );
        }
    }
    let visible_traces: Vec<_> = pane_spec.traces.iter().filter(|t| t.visible).collect();
    if visible_traces.is_empty() {
        let (y_min, y_max) = resolve_y_range_for_scale(
            f64::INFINITY,
            f64::NEG_INFINITY,
            pane_spec.y_range,
            pane_spec.y_scale,
        )?;
        let y_unit = pane_spec.y_unit_override.clone().unwrap_or_default();
        let (y_ticks, y_minor_ticks) = compute_y_axis_ticks(
            rect,
            y_min,
            y_max,
            pane_spec.y_scale,
            pane_spec.y_tick_step,
            &y_unit,
        );
        return Ok(LayoutPane {
            title: pane_spec.title.clone(),
            rect,
            y_min,
            y_max,
            y_scale: pane_spec.y_scale,
            y_unit,
            y_ticks,
            y_minor_ticks,
            right_y: None,
            polylines: Vec::new(),
            y_cursors: Vec::new(),
            own_x: None,
            lanes: Vec::new(),
        });
    }

    let mut series_list: Vec<ResolvedSeries> = Vec::with_capacity(visible_traces.len());
    let mut left_min = f64::INFINITY;
    let mut left_max = f64::NEG_INFINITY;
    let mut right_min = f64::INFINITY;
    let mut right_max = f64::NEG_INFINITY;
    let mut left_unit = String::new();
    let mut right_unit = String::new();
    let mut has_left = false;
    let mut has_right = false;

    for (idx, trace_spec) in visible_traces.into_iter().enumerate() {
        let src_idx = trace_spec.plot_index.unwrap_or(primary_plot_index);
        let (src_plot, src_xs) = plot_cache
            .get(&src_idx)
            .ok_or(WaveformError::PlotNotFound)?;
        // A digital trace from a dump has no samples on the X axis; it shows in logic lanes.
        if src_plot.digital_trace(&trace_spec.signal).is_some()
            && resolve_trace_signal(src_plot, &trace_spec.signal).is_err()
        {
            continue;
        }
        let sig = resolve_trace_signal(src_plot, &trace_spec.signal)?;
        let ys = extract_projected_y(&sig, trace_spec.projection);
        let scale_for_side = match trace_spec.y_axis {
            YAxisSide::Left => pane_spec.y_scale,
            YAxisSide::Right => pane_spec.right_y_scale,
        };
        let samples = samples_in_view(src_xs, &ys, (x_min, x_max), x_scale, scale_for_side);
        for &(_, y) in &samples {
            match trace_spec.y_axis {
                YAxisSide::Left => {
                    left_min = left_min.min(y);
                    left_max = left_max.max(y);
                }
                YAxisSide::Right => {
                    right_min = right_min.min(y);
                    right_max = right_max.max(y);
                }
            }
        }
        let unit = match trace_spec.projection {
            TraceProjection::MagnitudeDb => "dB".to_owned(),
            TraceProjection::PhaseDeg => "deg".to_owned(),
            TraceProjection::Real => sig.unit.clone(),
        };
        match trace_spec.y_axis {
            YAxisSide::Left => {
                has_left = true;
                if left_unit.is_empty() {
                    left_unit.clone_from(&unit);
                }
            }
            YAxisSide::Right => {
                has_right = true;
                if right_unit.is_empty() {
                    right_unit.clone_from(&unit);
                }
            }
        }
        let label = trace_spec.label.clone().unwrap_or_else(|| sig.name.clone());
        let color = trace_spec
            .color
            .unwrap_or_else(|| palette.trace_colors[idx % palette.trace_colors.len()]);
        series_list.push(ResolvedSeries {
            label,
            unit,
            color,
            line_width: trace_spec.line_width.clamp(0.5, 6.0),
            line_style: trace_spec.line_style,
            y_axis: trace_spec.y_axis,
            samples,
        });
    }

    let y_unit = pane_spec.y_unit_override.clone().unwrap_or(left_unit);
    let (y_min, y_max) = if has_left {
        resolve_y_range_for_scale(left_min, left_max, pane_spec.y_range, pane_spec.y_scale)?
    } else {
        resolve_y_range_for_scale(right_min, right_max, pane_spec.y_range, pane_spec.y_scale)?
    };
    let (y_ticks, y_minor_ticks) = compute_y_axis_ticks(
        rect,
        y_min,
        y_max,
        pane_spec.y_scale,
        pane_spec.y_tick_step,
        &y_unit,
    );

    let right_y = if has_right {
        let ry_unit = pane_spec
            .right_y_unit_override
            .clone()
            .unwrap_or(right_unit);
        let (ry_min, ry_max) = resolve_y_range_for_scale(
            right_min,
            right_max,
            pane_spec.right_y_range,
            pane_spec.right_y_scale,
        )?;
        let (ry_ticks, _) = compute_y_axis_ticks(
            rect,
            ry_min,
            ry_max,
            pane_spec.right_y_scale,
            pane_spec.right_y_tick_step,
            &ry_unit,
        );
        Some(LayoutRightAxis {
            y_min: ry_min,
            y_max: ry_max,
            y_scale: pane_spec.right_y_scale,
            y_unit: ry_unit,
            y_ticks: ry_ticks,
        })
    } else {
        None
    };

    let max_cols = (rect.w.ceil() as usize).max(64);
    let mut polylines = Vec::with_capacity(series_list.len());
    for series in series_list {
        let (trace_ymin, trace_ymax, trace_yscale) = match (series.y_axis, &right_y) {
            (YAxisSide::Right, Some(ra)) => (ra.y_min, ra.y_max, ra.y_scale),
            _ => (y_min, y_max, pane_spec.y_scale),
        };
        let points = project_and_decimate(
            &series.samples,
            trace_ymin,
            trace_ymax,
            trace_yscale,
            rect,
            max_cols,
        );
        polylines.push(LayoutPolyline {
            label: series.label,
            unit: series.unit,
            color: series.color,
            line_width: series.line_width,
            line_style: series.line_style,
            y_axis: series.y_axis,
            points,
            curve: Vec::new(),
        });
    }

    Ok(LayoutPane {
        title: pane_spec.title.clone(),
        rect,
        y_min,
        y_max,
        y_scale: pane_spec.y_scale,
        y_unit,
        y_ticks,
        y_minor_ticks,
        right_y,
        polylines,
        y_cursors: Vec::new(),
        own_x: None,
        lanes: Vec::new(),
    })
}

pub(crate) fn compute_y_axis_ticks(
    rect: PlotRect,
    y_min: f64,
    y_max: f64,
    y_scale: ScaleMode,
    tick_step: Option<f64>,
    y_unit: &str,
) -> (Vec<LayoutTick>, Vec<f32>) {
    let y_target = ((rect.h / 36.0).round() as usize).clamp(3, 12);
    let set = match y_scale {
        ScaleMode::Linear => {
            compute_linear_ticks_with_step(y_min, y_max, y_target, tick_step, y_unit)
        }
        ScaleMode::Log10 => compute_log10_ticks_with_minor(y_min, y_max, y_unit),
    };
    let major = set
        .major
        .into_iter()
        .filter_map(|t| {
            let v = map_y_norm_for_scale(t.value, y_min, y_max, y_scale)?;
            Some(LayoutTick {
                pos: rect.bottom() - (v as f32) * rect.h,
                value: t.value,
                label: t.label,
            })
        })
        .collect();
    let minor = set
        .minor
        .into_iter()
        .filter_map(|val| {
            let v = map_y_norm_for_scale(val, y_min, y_max, y_scale)?;
            (0.0..=1.0)
                .contains(&v)
                .then_some(rect.bottom() - (v as f32) * rect.h)
        })
        .collect();
    (major, minor)
}
