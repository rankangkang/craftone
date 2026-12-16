//! Shared SDK menus. The supplied rows contain only UI controls.
use crate::{form::measuring, registry::register_response};
use egui::{Response, Ui, vec2};
pub fn dropdown_menu(ui: &mut Ui, name: &str, label: &str, face: &str, width: Option<f32>, rows: impl FnMut(&mut Ui)) -> Response {
    dropdown_menu_sized(ui, name, label, face, width, craft::theme::ControlSize::Md, rows)
}

/// [`dropdown_menu`] at a control size: the small one for a dropdown that shares a line with its caption.
pub fn dropdown_menu_sized(
    ui: &mut Ui,
    name: &str,
    label: &str,
    face: &str,
    width: Option<f32>,
    size: craft::theme::ControlSize,
    mut rows: impl FnMut(&mut Ui),
) -> Response {
    use craft::ui::buttons::Button;
    use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
    use craft::ui::menu::Menu;
    let button = Button::new(label.to_owned())
        .painted(face.to_owned())
        .trailing_icon(craft::ui::controls::disclosure::DisclosureGlyph::dropdown())
        .size(size)
        .id_salt(("lc-dropdown", name));
    let shown = match width {
        Some(width) => {
            let (_, rect) = ui.allocate_space(vec2(width.min(ui.available_width()).max(1.0), 24.0));
            button.show_at(ui, rect)
        }
        None => {
            // (measured, then shown at the room it takes: see the bottom bar's dropdown face)
            let mut button = button;
            let ctx = ui.ctx().clone();
            let size = craft::ui::runtime::measure::run(&ctx, || button.measure_in(ui, craft::behavior::Proposal::Ideal));
            let (_, room) = ui.allocate_space(size);
            button.show_at(ui, room)
        }
    };
    if !measuring(ui) {
        register_response(name, shown.response.rect, &shown.response);
    }
    Menu::new(label.to_owned()).id_salt(("lc-dropdown-menu", name)).values().opened_by(&shown.response, Trigger::Click).show(ui, |ui, _| rows(ui));
    shown.response
}

/// One row of a [`dropdown_menu`], checked when it is the current choice, with `tooltip` on hover, registered as
/// `name` when it has one. True when it ran in a real run.
pub fn menu_row(
    ui: &mut Ui,
    salt: impl egui::AsIdSalt,
    name: Option<&str>,
    label: &str,
    tooltip: Option<&str>,
    checked: bool,
    enabled: bool,
) -> bool {
    use craft::ui::contract::{Props as _, Show as _};
    use craft::ui::menu::MenuItem;
    let mut item = MenuItem::new(label.to_owned()).id_salt(salt).entry_checked(checked).enabled(enabled);
    if let Some(tooltip) = tooltip {
        item = item.tooltip(tooltip.to_owned());
    }
    let row = item.show(ui);
    let real = !measuring(ui);
    if real && let Some(name) = name {
        register_response(name, row.response.rect, &row.response);
    }
    real && enabled && row.ran
}
