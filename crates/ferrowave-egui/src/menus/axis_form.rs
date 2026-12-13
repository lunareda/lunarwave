// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields and buttons of the axis limits and trace expression dialog. The host draws the
//! frame around them (a window, or a sheet on a phone) and calls [`finish_axis_form`] with what
//! the buttons said.

use egui::{Key, RichText, Ui};
use ferrowave::{Plot, ScaleMode};

use crate::menus::chrome::{ControlSink, WaveChrome};
use crate::menus::controls::INPUT_MARGIN;
use crate::state::WaveformUiState;
use crate::state::dialog::{AxisDialogKind, AxisEditDialog, apply_axis_dialog};

/// Which button of the form was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisFormOutcome {
    /// Apply the values (also Enter).
    Apply,
    /// Close without changes.
    Cancel,
    /// Clear the limits so the axis scales itself again.
    Auto,
}

/// The dialog's title.
#[must_use]
pub const fn axis_form_title(kind: AxisDialogKind) -> &'static str {
    match kind {
        AxisDialogKind::XAxis => "X Axis Settings",
        AxisDialogKind::LeftYAxis { pane_idx: 0 } => "Left Y Axis Settings",
        AxisDialogKind::LeftYAxis { .. } => "Pane Y Axis Settings",
        AxisDialogKind::RightYAxis { .. } => "Right Y Axis Settings",
        AxisDialogKind::AddExpression { .. } => "Add Trace Expression",
        AxisDialogKind::EditTrace { .. } => "Edit Trace Expression",
    }
}

fn field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .margin(INPUT_MARGIN)
            .hint_text(hint)
            .desired_width(width),
    )
}

/// Draw the form, `width` wide. `enter` applies, for a host that knows the dialog is in front.
pub fn show_axis_form(
    ui: &mut Ui,
    dlg: &mut AxisEditDialog,
    chrome: &WaveChrome,
    sink: &mut dyn ControlSink,
    enter: bool,
    width: f32,
) -> Option<AxisFormOutcome> {
    ui.set_width(width);
    let field_w = (width - 20.0).max(160.0);
    let ranged = !matches!(
        dlg.kind,
        AxisDialogKind::AddExpression { .. } | AxisDialogKind::EditTrace { .. }
    );
    if ranged {
        ui.label(
            RichText::new(
                "Leave blank to scale automatically. SI suffixes work (100u, 2.5k, 1meg).",
            )
            .small()
            .color(chrome.text_muted),
        );
        let short = (field_w - 140.0).max(140.0);
        egui::Grid::new("axis_edit_grid")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                for (label, text) in [
                    ("Min / Bottom:", &mut dlg.min_draft),
                    ("Max / Top:", &mut dlg.max_draft),
                    ("Tick Step:", &mut dlg.step_draft),
                ] {
                    ui.label(label);
                    field(ui, text, "auto", short);
                    ui.end_row();
                }
            });
        if !matches!(dlg.kind, AxisDialogKind::RightYAxis { .. }) {
            ui.horizontal(|ui| {
                ui.label("Scale:");
                ui.selectable_value(&mut dlg.scale_draft, ScaleMode::Linear, "Linear");
                ui.selectable_value(&mut dlg.scale_draft, ScaleMode::Log10, "Log10");
            });
        }
    } else {
        ui.label(
            RichText::new(
                "Expression, such as v(in)-v(out), v(out)/v(in), db(v(out)) or v(out)*i(r1)",
            )
            .small()
            .color(chrome.text_muted),
        );
        let expr = field(ui, &mut dlg.expr_draft, "v(in) - v(out)", field_w);
        sink.register_rect("waveform.dialog.expr", expr.rect);
        ui.add_space(4.0);
        ui.label("Label (optional)");
        field(ui, &mut dlg.label_draft, "From the expression", field_w);
    }

    if let Some(error) = &dlg.error {
        ui.label(RichText::new(error).small().color(chrome.danger));
    }
    ui.add_space(6.0);
    let mut outcome = enter.then_some(AxisFormOutcome::Apply);
    ui.horizontal(|ui| {
        let apply = ui.button("Apply");
        if apply.clicked() {
            outcome = Some(AxisFormOutcome::Apply);
        }
        sink.register_rect("waveform.dialog.apply", apply.rect);
        let cancel = ui.button("Cancel");
        if cancel.clicked() {
            outcome = Some(AxisFormOutcome::Cancel);
        }
        sink.register_rect("waveform.dialog.cancel", cancel.rect);
        if ranged {
            let auto = ui.button("Auto");
            if auto.clicked() {
                outcome = Some(AxisFormOutcome::Auto);
            }
            sink.register_rect("waveform.dialog.auto", auto.rect);
        }
    });
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        outcome = Some(AxisFormOutcome::Cancel);
    }
    outcome
}

/// Act on a button: apply to `wf`, cancel, or clear the limits. Returns whether the dialog
/// stays open, as it does with an error to show.
pub fn finish_axis_form(
    wf: &mut WaveformUiState,
    plot: &Plot,
    dlg: &mut AxisEditDialog,
    outcome: AxisFormOutcome,
) -> bool {
    match outcome {
        AxisFormOutcome::Apply => match apply_axis_dialog(wf, plot, dlg) {
            Ok(()) => false,
            Err(msg) => {
                dlg.error = Some(msg);
                true
            }
        },
        AxisFormOutcome::Cancel => false,
        AxisFormOutcome::Auto => {
            dlg.min_draft.clear();
            dlg.max_draft.clear();
            dlg.step_draft.clear();
            true
        }
    }
}
