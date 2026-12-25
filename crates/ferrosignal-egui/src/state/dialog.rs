// SPDX-License-Identifier: GPL-3.0-or-later
//! State of the axis limits and trace expression dialog, and applying it to the viewer.
//!
//! The host draws the dialog frame; the form fields and the apply step live here.

use ferrosignal::{Plot, ScaleMode, resolve_trace_signal};

use crate::state::{WaveformPaneConfig, WaveformTraceConfig, WaveformUiState, parse_si_number};

/// Which axis or trace expression the modal dialog is editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisDialogKind {
    XAxis,
    LeftYAxis { pane_idx: usize },
    RightYAxis { pane_idx: usize },
    AddExpression { pane_idx: Option<usize> },
    EditTrace { pane_idx: usize, trace_idx: usize },
}

/// Transient modal dialog state for editing axis bounds/ticks or trace expressions.
#[derive(Debug, Clone)]
pub struct AxisEditDialog {
    pub kind: AxisDialogKind,
    pub min_draft: String,
    pub max_draft: String,
    pub step_draft: String,
    pub expr_draft: String,
    pub label_draft: String,
    pub scale_draft: ScaleMode,
    pub error: Option<String>,
    /// Set once the window has been put beside its viewer.
    pub placed: bool,
}

impl AxisEditDialog {
    /// Construct an X-axis range/scale/tick editor.
    #[must_use]
    pub fn for_x_axis(range: Option<(f64, f64)>, step: Option<f64>, scale: ScaleMode) -> Self {
        Self {
            kind: AxisDialogKind::XAxis,
            min_draft: range.map_or_else(String::new, |(a, _)| format_plain_num(a)),
            max_draft: range.map_or_else(String::new, |(_, b)| format_plain_num(b)),
            step_draft: step.map_or_else(String::new, format_plain_num),
            expr_draft: String::new(),
            label_draft: String::new(),
            scale_draft: scale,
            error: None,
            placed: false,
        }
    }

    /// Construct a Left Y-axis range/scale/tick editor.
    #[must_use]
    pub fn for_left_y(
        pane_idx: usize,
        range: Option<(f64, f64)>,
        step: Option<f64>,
        scale: ScaleMode,
    ) -> Self {
        Self {
            kind: AxisDialogKind::LeftYAxis { pane_idx },
            min_draft: range.map_or_else(String::new, |(a, _)| format_plain_num(a)),
            max_draft: range.map_or_else(String::new, |(_, b)| format_plain_num(b)),
            step_draft: step.map_or_else(String::new, format_plain_num),
            expr_draft: String::new(),
            label_draft: String::new(),
            scale_draft: scale,
            error: None,
            placed: false,
        }
    }

    /// Construct a Right Y-axis range/scale/tick editor.
    #[must_use]
    pub fn for_right_y(pane_idx: usize, range: Option<(f64, f64)>, step: Option<f64>) -> Self {
        Self {
            kind: AxisDialogKind::RightYAxis { pane_idx },
            min_draft: range.map_or_else(String::new, |(a, _)| format_plain_num(a)),
            max_draft: range.map_or_else(String::new, |(_, b)| format_plain_num(b)),
            step_draft: step.map_or_else(String::new, format_plain_num),
            expr_draft: String::new(),
            label_draft: String::new(),
            scale_draft: ScaleMode::Linear,
            error: None,
            placed: false,
        }
    }

    /// Construct a trace-expression add dialog.
    #[must_use]
    pub fn for_add_expr(pane_idx: Option<usize>) -> Self {
        Self {
            kind: AxisDialogKind::AddExpression { pane_idx },
            min_draft: String::new(),
            max_draft: String::new(),
            step_draft: String::new(),
            expr_draft: String::new(),
            label_draft: String::new(),
            scale_draft: ScaleMode::Linear,
            error: None,
            placed: false,
        }
    }

    /// Construct an existing-trace expression/label editor.
    #[must_use]
    pub fn for_edit_trace(pane_idx: usize, trace_idx: usize, trace: &WaveformTraceConfig) -> Self {
        Self {
            kind: AxisDialogKind::EditTrace {
                pane_idx,
                trace_idx,
            },
            min_draft: String::new(),
            max_draft: String::new(),
            step_draft: String::new(),
            expr_draft: trace.expr.clone(),
            label_draft: trace.label.clone().unwrap_or_default(),
            scale_draft: ScaleMode::Linear,
            error: None,
            placed: false,
        }
    }
}

fn format_plain_num(v: f64) -> String {
    if !v.is_finite() {
        return String::new();
    }
    if v == 0.0 {
        return "0".to_owned();
    }
    let abs = v.abs();
    if !(1e-3..1e5).contains(&abs) {
        format!("{v:.4e}")
    } else {
        let mut s = format!("{v:.6}");
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        s
    }
}

pub fn apply_axis_dialog(
    state: &mut WaveformUiState,
    plot: &Plot,
    dlg: &AxisEditDialog,
) -> Result<(), String> {
    match dlg.kind {
        AxisDialogKind::AddExpression { pane_idx } => {
            let expr = dlg.expr_draft.trim();
            resolve_trace_signal(plot, expr).map_err(|e| e.to_string())?;
            state.push_undo_snapshot();
            let mut tr = WaveformTraceConfig::new(expr);
            let lbl = dlg.label_draft.trim();
            if !lbl.is_empty() {
                tr.label = Some(lbl.to_owned());
            }
            if let Some(idx) = pane_idx
                && let Some(pane) = state.panes.get_mut(idx)
            {
                pane.traces.push(tr);
                state.select_pane(idx);
            } else {
                state.panes.push(WaveformPaneConfig::with_traces(vec![tr]));
                if let Some(last) = state.panes.len().checked_sub(1) {
                    state.select_pane(last);
                }
            }
            Ok(())
        }
        AxisDialogKind::EditTrace {
            pane_idx,
            trace_idx,
        } => {
            let expr = dlg.expr_draft.trim();
            resolve_trace_signal(plot, expr).map_err(|e| e.to_string())?;
            if state
                .panes
                .get(pane_idx)
                .and_then(|p| p.traces.get(trace_idx))
                .is_none()
            {
                return Err("Trace no longer exists.".to_owned());
            }
            state.push_undo_snapshot();
            let Some(tr) = state
                .panes
                .get_mut(pane_idx)
                .and_then(|p| p.traces.get_mut(trace_idx))
            else {
                return Err("Trace no longer exists.".to_owned());
            };
            tr.expr = expr.to_owned();
            let lbl = dlg.label_draft.trim();
            tr.label = (!lbl.is_empty()).then(|| lbl.to_owned());
            Ok(())
        }
        AxisDialogKind::XAxis
        | AxisDialogKind::LeftYAxis { .. }
        | AxisDialogKind::RightYAxis { .. } => {
            let range = parse_optional_range(&dlg.min_draft, &dlg.max_draft, dlg.scale_draft)?;
            let step = parse_optional_step(&dlg.step_draft)?;
            state.push_zoom_snapshot();
            match dlg.kind {
                AxisDialogKind::XAxis => {
                    state.x_range = range;
                    state.x_tick_step = step;
                    state.x_scale_override = Some(dlg.scale_draft);
                }
                AxisDialogKind::LeftYAxis { pane_idx } => {
                    if let Some(pane) = state.panes.get_mut(pane_idx) {
                        pane.y_range = range;
                        pane.y_tick_step = step;
                        pane.y_scale = dlg.scale_draft;
                    }
                }
                AxisDialogKind::RightYAxis { pane_idx } => {
                    if let Some(pane) = state.panes.get_mut(pane_idx) {
                        pane.right_y_range = range;
                        pane.right_y_tick_step = step;
                    }
                }
                AxisDialogKind::AddExpression { .. } | AxisDialogKind::EditTrace { .. } => {}
            }
            Ok(())
        }
    }
}

fn parse_optional_range(
    min_s: &str,
    max_s: &str,
    scale: ScaleMode,
) -> Result<Option<(f64, f64)>, String> {
    let a_trim = min_s.trim();
    let b_trim = max_s.trim();
    if a_trim.is_empty() && b_trim.is_empty() {
        return Ok(None);
    }
    let a = parse_si_number(a_trim).ok_or_else(|| "Invalid Min value.".to_owned())?;
    let b = parse_si_number(b_trim).ok_or_else(|| "Invalid Max value.".to_owned())?;
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    if (hi - lo).abs() <= 1e-18 {
        return Err("Min and Max must be distinct.".to_owned());
    }
    if scale == ScaleMode::Log10 && lo <= 0.0 {
        return Err("Log10 scale requires positive bounds (> 0).".to_owned());
    }
    Ok(Some((lo, hi)))
}

fn parse_optional_step(step_s: &str) -> Result<Option<f64>, String> {
    let t = step_s.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let s = parse_si_number(t).ok_or_else(|| "Invalid Tick Step.".to_owned())?;
    if s <= 0.0 {
        return Err("Tick Step must be positive.".to_owned());
    }
    Ok(Some(s))
}
