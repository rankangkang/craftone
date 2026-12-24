//! Shared panel presentation. No panel can dispatch a host command.
use crate::{hit_area::HitArea, theme::Tokens};
use egui::{Align2, CornerRadius, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

pub(crate) fn announce_region(ui: &Ui, role: egui::accesskit::Role, name: impl Into<String>) {
    if crate::form::measuring(ui) {
        return;
    }
    let name = name.into();
    let r = ui.max_rect();
    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
        node.set_role(role);
        node.set_label(name);
        node.set_bounds(egui::accesskit::Rect { x0: f64::from(r.min.x), y0: f64::from(r.min.y), x1: f64::from(r.max.x), y1: f64::from(r.max.y) });
    });
}
pub fn divider(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let (_, r) = ui.allocate_space(vec2(ui.available_width(), 1.));
    ui.painter().rect_filled(r, 0., t.divider);
}
pub fn header(ui: &mut Ui, title: &str) {
    let t = Tokens::get(ui.ctx());
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
    ui.painter().text(pos2(r.left() + 24., r.center().y + 2.), Align2::LEFT_CENTER, title, t.semibold(15.), t.text);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_level(2);
        node.clear_value();
        node.set_label(title);
    });
}
pub fn padded(ui: &mut Ui, instrument: bool, add: impl FnOnce(&mut Ui)) {
    let margin = if instrument { egui::Margin::symmetric(13, 8) } else { egui::Margin { left: 24, right: 22, top: 6, bottom: 6 } };
    egui::Frame::NONE.inner_margin(margin).show(ui, add);
}
pub fn segmented(ui: &mut Ui, id: &str, items: &[(&str, &str)], active: Option<usize>, per_row: usize, instrument: bool) -> Option<usize> {
    segmented_keyed(ui, id, items, active, per_row, instrument, None)
}
/// Scoped pointer ownership keeps the original rows and accessibility hierarchy.
pub fn segmented_owned(
    ui: &mut Ui,
    id: &str,
    items: &[(&str, &str)],
    active: Option<usize>,
    per_row: usize,
    instrument: bool,
    owner: egui::Id,
) -> Option<usize> {
    segmented_keyed(ui, id, items, active, per_row, instrument, Some(owner))
}
fn segmented_keyed(
    ui: &mut Ui,
    id: &str,
    items: &[(&str, &str)],
    active: Option<usize>,
    per_row: usize,
    instrument: bool,
    owner: Option<egui::Id>,
) -> Option<usize> {
    let t = Tokens::get(ui.ctx());
    let per_row = per_row.max(1);
    let gap = if instrument { 0. } else { 4. };
    let w = ui.available_width();
    let seg_w = ((w - gap * (per_row as f32 - 1.0)) / per_row as f32).max(24.0);
    let mut clicked = None;
    for (row_i, row) in items.chunks(per_row).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (j, (label, entry_key)) in row.iter().enumerate() {
                let label = *label;
                let i = row_i * per_row + j;
                let (_, r) = ui.allocate_space(vec2(seg_w, 24.0));
                let key = owner.map_or(ui.scope_id(), |owner| ui.scope_id().with(owner));
                let resp = HitArea::new(label.to_string(), key.with(("segment", id, *entry_key)))
                    .widget(format!("button:{id}-{entry_key}"))
                    .selected(active == Some(i))
                    .show_at(ui, r);
                let fill = if active == Some(i) {
                    t.pressed
                } else if resp.hovered() {
                    t.hover
                } else {
                    t.button
                };
                let p = ui.painter();
                p.rect(r, CornerRadius::same(4), fill, Stroke::new(1.0, t.button_border), StrokeKind::Inside);
                p.text(r.center(), Align2::CENTER_CENTER, label, t.semibold(11.5), t.text);
                // the face fills the leaf's focus ring: it goes under it, not over it
                resp.face_under_ring();
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
    }
    clicked
}
