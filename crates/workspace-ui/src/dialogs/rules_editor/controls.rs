//! SDK controls mounted inside the rule editor's native, content-sized rows.

use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::text::{NumberField, TextField};
use egui::Ui;

use crate::registry;

use super::Text;

/// Whether this is an invisible sizing or measure pass.
pub fn measuring(ui: &Ui) -> bool {
    crate::form::measuring(ui)
}

pub(super) fn register(ui: &Ui, id: impl Into<String>, response: &egui::Response) {
    if !measuring(ui) {
        registry::register_response(id, response.rect, response);
    }
}

pub(super) fn rect(ui: &mut Ui, width: f32) -> egui::Rect {
    // Do not shrink against available_width: the dialog must grow around a long date pair.
    ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover()).0
}

/// A button at least `width` wide, wider when its painted text needs it: a fixed width cut "+ Group" and the − and +
/// glyphs of the rule rows down to an ellipsis.
pub(super) fn button(ui: &mut Ui, id: &str, glyph: &str, label: &str, width: f32, text: &dyn Text) -> bool {
    let button = || Button::new(text.label(label).to_owned()).painted(text.label(glyph).to_owned()).id_salt(id);
    let rect = rect(ui, button_width(ui, glyph, label, width, text));
    let shown = button().show_at(ui, rect);
    let clicked = !measuring(ui) && shown.clicked();
    let response = shown.response.on_hover_text(text.label(label));
    register(ui, id, &response);
    clicked
}

/// The width [`button`] takes: at least `width`, else what its painted text needs.
pub(super) fn button_width(ui: &Ui, glyph: &str, label: &str, width: f32, text: &dyn Text) -> f32 {
    let ideal = Button::new(text.label(label).to_owned()).painted(text.label(glyph).to_owned()).measure_in(ui, craft::behavior::Proposal::Ideal).x;
    width.max(ideal.ceil())
}

pub(super) fn text(ui: &mut Ui, id: &str, value: &mut String, width: f32, hint: &str, text: &dyn Text) {
    let rect = rect(ui, width);
    let shown = TextField::new(text.label("Value").to_owned(), Bind::bound(value))
        .id_salt(id)
        .placeholder(text.label(hint).to_owned())
        .limit(None)
        .show_at(ui, rect);
    register(ui, id, &shown.response);
}

/// A number field's span (`lo..=hi`), the step one arrow press takes, and whether it holds whole numbers.
#[derive(Clone, Copy, Debug)]
pub(super) struct Span {
    pub lo: f64,
    pub hi: f64,
    pub step: f64,
    pub whole: bool,
}

/// A number field (`field:{id}`): its value once a real edit commits it.
pub(super) fn number(ui: &mut Ui, id: &str, label: &str, value: f64, span: Span, text: &dyn Text) -> Option<f64> {
    let Span { lo, hi, step, whole } = span;
    let mut next = Some(value);
    let rect = rect(ui, 72.0);
    let field = NumberField::new(text.label(label).to_owned(), Bind::bound(&mut next))
        .id_salt(id)
        .range(lo..=hi)
        .step(if whole { step.max(1.0) } else { step })
        .commit_decimals(if whole { 0 } else { 2 });
    let field = if whole { field.fixed_decimals(0) } else { field };
    let shown = field.show_at(ui, rect);
    register(ui, id, &shown.response);
    // A malformed or out-of-range stored rule remains visible and invalid until a real edit.
    next.filter(|next| !measuring(ui) && ui.is_enabled() && next.is_finite() && *next != value)
}

/// The closed box of one of the rule's dropdowns: the value at the start, the chevron at the end, as the
/// framework's selects look.
pub(super) fn face(ui: &mut Ui, id: &str, label: &str, shown: &str, width: f32, text: &dyn Text) -> egui::Response {
    let rect = rect(ui, width);
    let face = crate::menu_field::menu_field(ui, rect, id, text.label(label), shown);
    register(ui, id, &face);
    face
}

pub(super) fn item(ui: &mut Ui, id: &str, label: &str, checked: bool) -> bool {
    let row = MenuItem::new(label.to_owned()).id_salt(id).entry_checked(checked).show(ui);
    register(ui, id, &row.response);
    !measuring(ui) && row.ran
}

pub(super) fn select(ui: &mut Ui, id: &str, label: &str, value: &str, options: &[(String, String)], width: f32, text: &dyn Text) -> Option<String> {
    let shown = options.iter().find(|o| o.0 == value).map_or(value, |o| o.1.as_str());
    let face = face(ui, id, label, shown, width, text);
    // Sizing and measuring runs publish no menu and take no pick.
    if measuring(ui) {
        return None;
    }
    let mut picked = None;
    Menu::new(text.label(label).to_owned()).id_salt((id, "menu")).values().opened_by(&face, Trigger::Click).show(ui, |ui, _| {
        for (key, label) in options {
            if item(ui, &format!("{id}:item:{key}"), label, value == key) {
                picked = Some(key.clone());
            }
        }
    });
    picked
}
