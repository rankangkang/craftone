//! Settings › Slideshow › Templates: the Template Browser listing, hover preview, menus and
//! save/rename/delete flows. File pickers and command execution stay with the host.

use craft::theme::Variant;
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::runtime::env::Label;
use egui::{RichText, Sense, Stroke, Ui, vec2};
use lightcraft_workspace_api::settings::{PREVIOUS_TEMPLATE, TemplateAction, TemplateEntry, TemplateListing};

use crate::labels::Labels;
use crate::registry;
use crate::text_button;
use crate::text_field;
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, field, heading, hint};

/// The user templates list is at most this tall (it scrolls past it).
const USER_LIST_H: f32 = 180.0;

pub const KEYS: &[&str] = &[
    "Templates",
    "Built-in",
    "Your templates",
    "Before the last template",
    "None yet: save the current settings as a template below.",
    "Slideshow template",
    "Apply",
    "Update with Current Settings",
    "Rename…",
    "Export…",
    "Delete",
    "Cancel",
    "Delete “{name}”?",
    "New template name",
    "Save as Template",
    "Import…",
    "Your own templates need a settings folder, which this build doesn't have; the built-in ones work.",
    "Click a template to apply it; point at one to preview it on the selected photo. Right-click your own to update, rename, export or delete it.",
    "Skipped {problem}",
    "…and {more} more",
    "Plain Black",
    "Gallery Wall",
    "Edge to Edge",
    "Cinema Wide",
    "Shooting Data",
    "Previous settings",
];

fn hovered_key() -> egui::Id {
    egui::Id::unique("settingsSlideshowTemplateHovered")
}

/// The template the pointer is over in the browser (its id), which the preview shows.
pub fn hovered(ctx: &egui::Context) -> Option<String> {
    ctx.data(|data| data.get_temp::<Option<String>>(hovered_key())).flatten()
}

fn set_hovered(ctx: &egui::Context, id: Option<String>) {
    ctx.data_mut(|data| data.insert_temp(hovered_key(), id));
}

fn menu_target_key() -> egui::Id {
    egui::Id::unique("settingsSlideshowTemplateMenuTarget")
}

fn menu_target(ctx: &egui::Context) -> Option<String> {
    ctx.data(|data| data.get_temp::<Option<String>>(menu_target_key())).flatten()
}

fn set_menu_target(ctx: &egui::Context, id: Option<String>) {
    ctx.data_mut(|data| data.insert_temp(menu_target_key(), id));
}

#[derive(Clone, Debug, PartialEq)]
enum Pending {
    Rename(String, String),
    Delete(String),
}

fn pending_key() -> egui::Id {
    egui::Id::unique("settingsSlideshowTemplatePending")
}

fn pending(ctx: &egui::Context) -> Option<Pending> {
    ctx.data(|data| data.get_temp::<Option<Pending>>(pending_key())).flatten()
}

fn set_pending(ctx: &egui::Context, pending: Option<Pending>) {
    ctx.data_mut(|data| data.insert_temp(pending_key(), pending));
}

fn shown_name(labels: &Labels, template: &TemplateEntry) -> String {
    if template.builtin || template.id == PREVIOUS_TEMPLATE { labels.text(&template.name).to_owned() } else { template.name.clone() }
}

fn item(ui: &mut Ui, labels: &Labels, id: &str, label: &str, enabled: bool) -> bool {
    let shown = MenuItem::new(labels.text(label).to_owned()).id_salt(("settings-template-item", id)).enabled(enabled).show(ui);
    if !controls::live(ui) {
        return false;
    }
    registry::register_response(format!("button:{id}"), shown.response.rect, &shown.response);
    enabled && ui.is_enabled() && shown.ran
}

struct SectionState<'a> {
    t: &'a Tokens,
    labels: &'a Labels,
    chrome: PageChrome,
    can_export: bool,
    hovered: Option<String>,
    actions: Vec<TemplateAction>,
}

fn menu(ui: &mut Ui, state: &mut SectionState<'_>, template: &TemplateEntry) {
    if item(ui, state.labels, "slideshowTemplateApply", "Apply", true) {
        state.actions.push(TemplateAction::Apply(template.id.clone()));
    }
    let user = !template.builtin && template.id != PREVIOUS_TEMPLATE;
    if user {
        if item(ui, state.labels, "slideshowTemplateUpdate", "Update with Current Settings", true) {
            state.actions.push(TemplateAction::Update(template.id.clone()));
        }
        if item(ui, state.labels, "slideshowTemplateRename", "Rename…", true) {
            set_pending(ui.ctx(), Some(Pending::Rename(template.id.clone(), template.name.clone())));
        }
    }
    if template.id != PREVIOUS_TEMPLATE && item(ui, state.labels, "slideshowTemplateExport", "Export…", state.can_export) {
        state.actions.push(TemplateAction::Export(template.id.clone()));
    }
    if user {
        Divider::horizontal().show(ui);
        if item(ui, state.labels, "slideshowTemplateDelete", "Delete", true) {
            set_pending(ui.ctx(), Some(Pending::Delete(template.id.clone())));
        }
    }
}

fn plain_row(ui: &mut Ui, state: &mut SectionState<'_>, template: &TemplateEntry, name: &str) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    if !controls::live(ui) {
        return;
    }
    let face = Button::new(name.replace('&', "&&"))
        .id_salt(("settings-template", template.id.as_str()))
        .painted(Label::Empty)
        .variant(Variant::GHOST)
        .show_at(ui, rect);
    let resp = face.response.clone();
    registry::register_response(format!("template:{}", template.id), rect, &resp);
    if resp.hovered() || menu_target(ui.ctx()).as_deref() == Some(template.id.as_str()) {
        state.hovered = Some(template.id.clone());
    }
    if resp.secondary_clicked() {
        set_menu_target(ui.ctx(), Some(template.id.clone()));
    }
    let painter = ui.painter();
    if template.current {
        painter.rect_stroke(rect.shrink(0.5), 3.0, Stroke::new(1.0, state.t.accent), egui::StrokeKind::Inside);
    }
    let colour = if template.current { state.t.text } else { state.t.text_label };
    painter.text(rect.left_center() + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, name, state.t.font(12.0), colour);
    if ui.is_enabled() && face.clicked() {
        state.actions.push(TemplateAction::Apply(template.id.clone()));
    }
    let shown = Menu::context(state.labels.text("Slideshow template").to_owned(), &resp)
        .id_salt(("settings-template-menu", template.id.as_str()))
        .show(ui, |ui, _| menu(ui, state, template));
    if shown.output.closed.is_some() && menu_target(ui.ctx()).as_deref() == Some(template.id.as_str()) {
        set_menu_target(ui.ctx(), None);
    }
}

fn rename_row(ui: &mut Ui, state: &mut SectionState<'_>, template: &TemplateEntry, id: String, mut text: String) {
    let r = field(
        ui,
        text_field::TextField::singleline("field:slideshowTemplateRename", &mut text)
            .width(ui.available_width().clamp(80.0, 260.0))
            .select_on_focus(true),
        controls::opts(ui, state.labels, state.chrome),
    );
    if !controls::live(ui) {
        return;
    }
    if !r.editing && r.ending.is_none() {
        text_field::focus_id(ui.ctx(), r.response.id);
    }
    if r.committed() {
        set_pending(ui.ctx(), None);
        if text.trim() != template.name {
            state.actions.push(TemplateAction::Rename { id, name: text });
        }
    } else if r.cancelled() {
        set_pending(ui.ctx(), None);
    } else {
        set_pending(ui.ctx(), Some(Pending::Rename(id, text)));
    }
}

fn delete_row(ui: &mut Ui, state: &mut SectionState<'_>, template: &TemplateEntry, name: &str) {
    ui.horizontal(|ui| {
        let line = state.labels.format("Delete “{name}”?", &[("name", name.to_owned())]);
        ui.label(RichText::new(line).color(state.t.caution));
        if text_button::show(ui, "slideshowTemplateDeleteConfirm", state.labels.text("Delete"), false).clicked()
            && controls::live(ui)
            && ui.is_enabled()
        {
            set_pending(ui.ctx(), None);
            state.actions.push(TemplateAction::Delete(template.id.clone()));
        }
        if text_button::show(ui, "slideshowTemplateDeleteCancel", state.labels.text("Cancel"), false).clicked()
            && controls::live(ui)
            && ui.is_enabled()
        {
            set_pending(ui.ctx(), None);
        }
    });
}

fn template_row(ui: &mut Ui, state: &mut SectionState<'_>, template: &TemplateEntry) {
    let name = shown_name(state.labels, template);
    if let Some(Pending::Rename(id, text)) = pending(ui.ctx()).filter(|p| matches!(p, Pending::Rename(id, _) if *id == template.id)) {
        rename_row(ui, state, template, id, text);
    } else if pending(ui.ctx()) == Some(Pending::Delete(template.id.clone())) {
        delete_row(ui, state, template, &name);
    } else {
        plain_row(ui, state, template, &name);
    }
}

fn group(ui: &mut Ui, t: &Tokens, labels: &Labels, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(labels.text(text)).size(11.0).color(t.text_dim));
}

/// Draw the Templates section and return its typed actions.
pub fn section(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, listing: &TemplateListing) -> Vec<TemplateAction> {
    let mut state = SectionState { t, labels, chrome, can_export: listing.can_export, hovered: None, actions: Vec::new() };
    heading(ui, t, "Templates", labels.text("Templates"));

    group(ui, t, labels, "Built-in");
    for template in listing.templates.iter().filter(|template| template.builtin) {
        template_row(ui, &mut state, template);
    }
    group(ui, t, labels, "Your templates");
    let user: Vec<_> = listing.templates.iter().filter(|template| !template.builtin).collect();
    if user.is_empty() {
        hint(ui, t, labels.text("None yet: save the current settings as a template below."));
    } else {
        egui::ScrollArea::vertical().id_salt("settingsSlideshowTemplatesUser").max_height(USER_LIST_H).auto_shrink([false, true]).show(ui, |ui| {
            for template in &user {
                template_row(ui, &mut state, template);
            }
        });
    }
    if let Some(prev) = &listing.previous {
        group(ui, t, labels, "Before the last template");
        template_row(ui, &mut state, prev);
    }
    if controls::live(ui) {
        set_hovered(ui.ctx(), state.hovered);
    }

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let mem = egui::Id::unique("settingsSlideshowTemplateNewName");
        let mut name: String = ui.data(|data| data.get_temp(mem)).unwrap_or_default();
        let r = field(
            ui,
            text_field::TextField::singleline("field:slideshowTemplateName", &mut name).hint(labels.text("New template name")).width(180.0),
            controls::opts(ui, labels, chrome),
        );
        let save_clicked = text_button::show(ui, "slideshowTemplateSave", labels.text("Save as Template"), false).clicked();
        let enter = r.ending == Some(text_field::Ending::Return) && !name.trim().is_empty();
        if controls::live(ui) && ui.is_enabled() && (save_clicked || enter) {
            state.actions.push(TemplateAction::Save(name.trim().to_owned()));
        }
        if controls::live(ui) {
            ui.data_mut(|data| data.insert_temp(mem, name));
        }
        if listing.can_import
            && text_button::show(ui, "slideshowTemplateImport", labels.text("Import…"), false).clicked()
            && controls::live(ui)
            && ui.is_enabled()
        {
            state.actions.push(TemplateAction::Import);
        }
    });
    if !listing.has_dir {
        hint(ui, t, labels.text("Your own templates need a settings folder, which this build doesn't have; the built-in ones work."));
    } else {
        hint(
            ui,
            t,
            labels.text(
                "Click a template to apply it; point at one to preview it on the selected photo. Right-click your own to update, rename, export or delete it.",
            ),
        );
    }
    for problem in listing.problems.iter().take(4) {
        let line = labels.format("Skipped {problem}", &[("problem", problem.clone())]);
        ui.label(RichText::new(line).size(11.0).color(t.caution));
    }
    if listing.problems.len() > 4 {
        let more = labels.format("…and {more} more", &[("more", (listing.problems.len() - 4).to_string())]);
        ui.label(RichText::new(more).size(11.0).color(t.caution));
    }
    state.actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cover_the_template_browser() {
        for key in ["Templates", "Built-in", "Your templates", "Save as Template"] {
            assert!(KEYS.contains(&key), "{key}");
        }
    }
}
