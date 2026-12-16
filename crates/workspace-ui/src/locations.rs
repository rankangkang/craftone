//! Saved-location list and menus over one runtime membership snapshot.
use crate::{form::register, labels::Labels, theme::Tokens};
use lightcraft_workspace_api::map as v;
pub fn list(
    ui: &mut egui::Ui,
    m: &mut v::LocationState,
    model: &v::Locations,
    labels: &Labels,
    options: crate::text_field::Options<'_>,
) -> Option<v::LocationRequest> {
    let t = Tokens::get(ui.ctx());
    let mut action = None;
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(egui::RichText::new(labels.text("Saved Locations")).strong().color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(8.0);
            let b = ui.button("+").on_hover_text(labels.text("New saved location: around the selected photos, or at the map's centre"));
            register(ui, "map:location:new", b.rect);
            if b.clicked() {
                action = Some((0, v::LocationAction::New));
            }
        });
    });
    ui.add_space(6.0);
    egui::ScrollArea::vertical().id_salt("map-locations").show(ui, |ui| {
        if model.rows.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(egui::RichText::new(labels.text("No saved locations. Click + to save.")).small().italics().color(t.text_dim));
            });
        }
        for l in &model.rows {
            let (count, selected) = (l.count, l.selected);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                // the checkbox: all its photos in view selected
                let mut all = selected;
                let cb = ui.add_enabled(count > 0, egui::Checkbox::without_text(&mut all));
                cb.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, count > 0, all, format!("{}: {}", l.name, labels.text("Select Photos")))
                });
                register(ui, format!("map:location:check:{}", l.id), cb.rect);
                if cb.changed() {
                    action = Some((l.id, v::LocationAction::Select(all)));
                }
                if m.renaming.as_ref().is_some_and(|(id, _)| *id == l.id) {
                    if let Some((_, text)) = m.renaming.as_mut() {
                        let r = crate::text_field::TextField::singleline("field:locationName", text).width(120.0).show(ui, options);
                        if r.committed() {
                            action = Some((l.id, v::LocationAction::Rename(text.clone())));
                        } else if r.cancelled() || !r.editing && !r.response.has_focus() && r.ending.is_some() {
                            m.renaming = None;
                        }
                        if !r.editing {
                            crate::text_field::focus(ui.ctx(), "field:locationName");
                        }
                    }
                } else {
                    let label = if l.private { format!("🔒 {}", l.name) } else { l.name.clone() };
                    let resp = ui.selectable_label(m.active == Some(l.id), label);
                    register(ui, format!("map:location:{}", l.id), resp.rect);
                    if resp.clicked() {
                        action = Some((l.id, v::LocationAction::GoTo));
                    }
                    resp.context_menu(|ui| {
                        for (key, label) in
                            [("goto", "Go To"), ("select", "Select Photos"), ("rename", "Rename…"), ("private", "Private"), ("delete", "Delete…")]
                        {
                            let b = if key == "private" {
                                let mut on = l.private;
                                let r = ui.checkbox(&mut on, labels.text(label));
                                if r.clicked() {
                                    action = Some((l.id, v::LocationAction::Private(on)));
                                    ui.close();
                                }
                                r
                            } else {
                                let r = ui.button(labels.text(label));
                                if r.clicked() {
                                    match key {
                                        "goto" => action = Some((l.id, v::LocationAction::GoTo)),
                                        "select" => action = Some((l.id, v::LocationAction::Select(true))),
                                        "rename" => m.renaming = Some((l.id, l.name.clone())),
                                        "delete" => m.confirm_delete = Some(l.id),
                                        _ => {}
                                    }
                                    ui.close();
                                }
                                r
                            };
                            register(ui, format!("map:location:menu:{key}"), b.rect);
                        }
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(count.to_string()).small().color(t.text_dim));
                });
            });
            // Delete… asks first
            if m.confirm_delete == Some(l.id) {
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    ui.label(egui::RichText::new(labels.format("Delete “{name}”?", &[("name", l.name.clone())])).small().color(t.text));
                    let d = ui.small_button(labels.text("Delete"));
                    register(ui, "map:location:confirmDelete", d.rect);
                    if d.clicked() {
                        action = Some((l.id, v::LocationAction::Remove));
                    }
                    if ui.small_button(labels.text("Cancel")).clicked() {
                        m.confirm_delete = None;
                    }
                });
            }
        }
    });
    action.map(|(id, action)| v::LocationRequest { library: model.library, revision: model.revision, id, action })
}

pub const KEYS: &[&str] = &[
    "Saved Locations",
    "New saved location: around the selected photos, or at the map's centre",
    "No saved locations. Click + to save.",
    "Go To",
    "Select Photos",
    "Rename…",
    "Private",
    "Delete…",
    "Delete",
    "Cancel",
    "Delete “{name}”?",
    "Cut",
    "Copy",
    "Paste",
    "Select All",
];
