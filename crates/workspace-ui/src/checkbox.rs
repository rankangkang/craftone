//! The labelled SDK checkbox shared by the geometry and retouch panels.
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _};
use egui::Ui;

use crate::form::measuring;

/// Draw a labelled checkbox and report whether a real pass changed its value.
///
/// The framework adds the label under the same owner after measuring the square, so that
/// final response is the one automation and accessibility see. Speculative passes publish
/// nothing and leave `value` unchanged.
pub fn labelled(ui: &mut Ui, id: &str, label: &str, value: &mut bool) -> bool {
    let before = *value;
    let shown = Checkbox::new(Bind::bound(value)).id_salt(id).label(label.to_owned()).show(ui);
    if measuring(ui) {
        *value = before;
        return false;
    }
    let response = ui.ctx().read_response(shown.response.id).unwrap_or_else(|| shown.response.clone());
    crate::registry::register_response(id, response.rect, &response);
    shown.value().is_some() && *value != before
}
