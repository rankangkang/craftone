//! Shared value menu, preserving the dense face and keyboard navigation.
use crate::form::measuring;
use crate::theme::Tokens;
use egui::{Color32, Rect, Ui, pos2, vec2};
pub fn dropdown(ui: &mut Ui, id: &str, text: &str, font: egui::FontId, color: Color32) -> crate::hit_area::HitAreaOutput {
    dropdown_within(ui, id, text, font, color, f32::INFINITY)
}

/// [`dropdown`] at most `max` wide, chevron included: a longer `text` is cut short with …, and
/// shown in full on hover.
pub fn dropdown_within(ui: &mut Ui, id: &str, text: &str, font: egui::FontId, color: Color32, max: f32) -> crate::hit_area::HitAreaOutput {
    let t = Tokens::get(ui.ctx());
    let galley = crate::one_line(ui.painter(), text, font, color, max - 20.0);
    let elided = galley.elided;
    let size = vec2(galley.size().x + 20.0, galley.size().y.max(20.0));
    let (_, r) = ui.allocate_space(size);
    let resp = crate::hit_area::HitArea::new(text.to_owned(), ui.scope_id().with(("dropdown", id)))
        .widget(format!("dropdown:{id}"))
        .role(craft::ui::contract::Role::COMBO_BOX)
        .show_at(ui, r);
    let c = if !measuring(ui) && resp.hovered() { t.text } else { color };
    ui.painter().galley(pos2(r.left(), r.center().y - galley.size().y / 2.0), galley, c);
    crate::icons::paint(
        ui.painter(),
        Rect::from_center_size(pos2(r.right() - 10.0, r.center().y), vec2(16.0, 16.0)),
        crate::icons::Icon::ChevronDown,
        c,
    );
    // the label and chevron fill the leaf's focus ring: they go under it, not over it
    if measuring(ui) {
        return resp;
    }
    resp.face_under_ring();
    if elided { resp.on_hover_text(text) } else { resp }
}

pub fn value_menu<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    label: &str,
    hint: &str,
    items: &[(T, &str, &str)],
    current: T,
    box_width: Option<f32>,
) -> Option<T> {
    use craft::ui::contract::overlay::{Trigger, opened_from};
    use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
    use craft::ui::menu::{Menu, MenuItem};

    let name = label;
    let active = items.iter().position(|(v, _, _)| *v == current).unwrap_or(0);
    let shown = items.get(active).map_or("", |(_, l, _)| *l);
    let r = if let Some(width) = box_width {
        let (_, rect) = ui.allocate_space(vec2(width.min(ui.available_width().max(1.0)), 24.0));
        if measuring(ui) {
            return None;
        }
        let r = crate::menu_field::menu_field(ui, rect, id, name, shown);
        crate::registry::register_response(format!("combo:{id}"), r.rect, &r);
        r
    } else {
        let t = Tokens::get(ui.ctx());
        dropdown(ui, id, shown, t.font(12.5), t.text_label).response
    };
    // A sizing or measuring run publishes no menu or pick. In particular, speculative rows must not consume
    // the real menu's state for this pass.
    if measuring(ui) {
        return None;
    }
    let r = if hint.is_empty() { r } else { r.on_hover_text(hint) };
    let mut rows = Vec::new();
    let mut chosen = None;
    // The SDK owns navigation, the checked row's appearance, dismissal and focus restoration.
    Menu::new(name.to_owned()).id_salt(("labeled-dropdown", id)).values().opened_by(&r, Trigger::Click).show(ui, |ui, _| {
        for (i, (v, l, key)) in items.iter().enumerate() {
            let mut row = MenuItem::new(l.to_string().replace('&', "&&")).id_salt(("labeled-dropdown-item", id, *key)).entry_checked(i == active);
            if i == active {
                row = row.default_stop();
            }
            let out = row.show(ui);
            if !measuring(ui) {
                rows.push((format!("{id}:{key}"), out.response.clone()));
                if out.ran {
                    chosen = Some(*v);
                }
            }
        }
    });
    let open = opened_from(ui.ctx(), r.id);
    // A closing menu may still paint its rows; only the open menu has live automation hits.
    if open {
        for (name, response) in &rows {
            crate::registry::register_response(name.clone(), response.rect, response);
        }
    }
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(egui::accesskit::Role::ComboBox);
        node.set_label(name.to_owned());
        node.set_value(shown.to_owned());
        node.set_expanded(open);
    });
    if ui.is_enabled() { chosen } else { None }
}
