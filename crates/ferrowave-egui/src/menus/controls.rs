// SPDX-License-Identifier: GPL-3.0-or-later
//! The few plain controls the widget draws: a menu button that reports an open menu, and a
//! dropdown bound to a value. They look like the host's own because both use egui's widgets.

use egui::{ComboBox, Context, CursorIcon, Id, InnerResponse, Key, Response, Ui, WidgetText};

/// Inner padding of text fields.
pub const INPUT_MARGIN: egui::Margin = egui::Margin::symmetric(8, 4);

/// The egui id of the "a menu is open" flag. A host that closes menus on Esc before anything
/// else reads the same flag, so Esc closes a waveform menu first.
#[must_use]
pub fn menu_open_flag() -> Id {
    Id::new("ferroschem_menu_open")
}

/// Call from inside the body of any menu, including context menus.
pub fn mark_menu_open(ctx: &Context) {
    // The pass that sees Esc still draws the menu it is closing.
    if !ctx.input(|i| i.key_pressed(Key::Escape)) {
        ctx.data_mut(|d| d.insert_temp(menu_open_flag(), true));
    }
}

/// Whether a menu was drawn since the last call.
pub fn take_menu_open(ctx: &Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(menu_open_flag()))
        .unwrap_or_default()
}

/// [`Ui::menu_button`] that records an open menu.
pub fn menu_button<R>(
    ui: &mut Ui,
    title: impl Into<WidgetText>,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<Option<R>> {
    ui.menu_button(title, |ui| {
        mark_menu_open(ui.ctx());
        add_contents(ui)
    })
}

/// A dropdown bound to `value`.
#[must_use]
pub struct Select<'a, T> {
    id: Id,
    value: &'a mut T,
    options: Vec<(T, String)>,
    width: Option<f32>,
    selected_text: Option<String>,
}

/// What a [`Select`] reports after drawing.
#[derive(Debug)]
pub struct SelectResponse {
    /// The closed dropdown button.
    pub response: Response,
    /// The value was changed from the list this frame.
    pub changed: bool,
}

impl<'a, T: Clone + PartialEq> Select<'a, T> {
    pub fn new(id_salt: impl std::hash::Hash, value: &'a mut T) -> Self {
        Self {
            id: Id::new(id_salt),
            value,
            options: Vec::new(),
            width: None,
            selected_text: None,
        }
    }

    pub fn option(mut self, value: T, label: impl Into<String>) -> Self {
        self.options.push((value, label.into()));
        self
    }

    pub fn options<L: Into<String>>(mut self, options: impl IntoIterator<Item = (T, L)>) -> Self {
        self.options
            .extend(options.into_iter().map(|(v, l)| (v, l.into())));
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Text on the closed button when the value matches no option.
    pub fn fallback_text(mut self, text: impl Into<String>) -> Self {
        self.selected_text = Some(text.into());
        self
    }

    pub fn show(self, ui: &mut Ui) -> SelectResponse {
        let Self {
            id,
            value,
            options,
            width,
            selected_text,
        } = self;
        let current = options
            .iter()
            .find(|(v, _)| v == value)
            .map(|(_, label)| label.clone())
            .or(selected_text)
            .unwrap_or_default();
        let mut combo = ComboBox::from_id_salt(id).selected_text(WidgetText::from(current));
        if let Some(width) = width {
            combo = combo.width(width);
        }
        let mut changed = false;
        let inner = combo.show_ui(ui, |ui| {
            mark_menu_open(ui.ctx());
            for (option, label) in &options {
                let picked = ui
                    .selectable_label(option == value, label.as_str())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if picked.clicked() && option != value {
                    *value = option.clone();
                    changed = true;
                }
            }
        });
        SelectResponse {
            response: inner.response.on_hover_cursor(CursorIcon::PointingHand),
            changed,
        }
    }
}
