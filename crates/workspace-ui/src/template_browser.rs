//! Print template browser. File access and registered commands are returned as owned requests.
use crate::{
    form::{measuring, register},
    labels::Labels,
    theme::Tokens,
};
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use lightcraft_workspace_api::printing::{TemplateIntent, Templates};
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderEdit {
    pub from: Option<String>,
    pub name: String,
}
#[derive(Clone, Debug, Default)]
pub struct State {
    pub template_name: String,
    pub save_folder: SaveFolder,
    pub folder_edit: Option<FolderEdit>,
    pub delete_folder: Option<String>,
    pub closed_folders: Vec<String>,
    pub dragging_template: Option<String>,
}
pub struct Info<'a> {
    pub can_import: bool,
    pub can_export: bool,
    pub floating: &'a [Rect],
    pub field_edges: Option<crate::text_field::Edges>,
}
fn field_options(labels: &Labels, edges: Option<crate::text_field::Edges>) -> crate::text_field::Options<'_> {
    crate::text_field::Options { menu: ["Cut", "Copy", "Paste", "Select All"].map(|s| labels.text(s)), edges }
}
fn text_button(ui: &mut Ui, labels: &Labels, id: &str, label: &str, on: bool) -> crate::text_button::TextButtonOutput {
    crate::text_button::show(ui, id, labels.text(label), on)
}
fn heading(ui: &mut Ui, t: &Tokens, text: &str, labels: &Labels) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(labels.text(text)).font(t.semibold(12.0)).color(t.text));
    ui.add_space(2.0);
}

fn drop_target(ui: &Ui, rect: Rect, pointer: Option<egui::Pos2>, floating: &[Rect]) -> bool {
    let rect = rect.intersect(ui.clip_rect());
    pointer.is_some_and(|pos| {
        rect.contains(pos) && ui.ctx().layer_id_at(pos) == Some(ui.layer_id()) && !floating.iter().any(|f| f.contains(pos) && !f.contains_rect(rect))
    })
}
/// A rejected command leaves the name and editor available for correction.
pub fn folder_saved(pu: &mut State, from: Option<&str>, made: Option<&str>) {
    if from.is_none() || pu.save_folder == SaveFolder::Named(from.unwrap_or_default().to_owned()) {
        pu.save_folder = made.map_or(SaveFolder::User, |s| SaveFolder::Named(s.to_owned()));
    }
    if let (Some(from), Some(to)) = (from, made) {
        for c in &mut pu.closed_folders {
            if *c == folder_key(from) {
                *c = folder_key(to)
            }
        }
    }
    pu.folder_edit = None;
}
pub fn folder_deleted(pu: &mut State, name: &str) {
    pu.delete_folder = None;
    pu.closed_folders.retain(|c| *c != folder_key(name));
}
pub use crate::printing::SaveFolder;

/// The folder a command names for `folder` (`None`: User Templates).
fn folder_param(folder: Option<&str>) -> &str {
    folder.unwrap_or("User Templates")
}

/// The key a folder's open or closed state is kept under: its name in ASCII lowercase, the case the
/// engine ignores when it keeps folder names unique.
fn folder_key(folder: &str) -> String {
    folder.to_ascii_lowercase()
}

/// How the Template Browser names `folder`: User Templates in the interface's language, a folder
/// of the user's as it was typed.
fn folder_label(folder: Option<&str>, labels: &Labels) -> String {
    folder.map_or_else(|| labels.text("User Templates").to_string(), str::to_string)
}

/// The folder the Folder selector shows, where Save puts the template: the one picked, or until a
/// folder is picked, the folder of the saved template with the typed name (any ASCII case).
fn shown_save_folder(view: &Templates, pu: &State) -> Option<String> {
    match &pu.save_folder {
        SaveFolder::Named(name) => return Some(name.clone()),
        SaveFolder::User => return None,
        SaveFolder::Unpicked => {}
    }
    let name = pu.template_name.trim();
    {
        view.rows
            .iter()
            .enumerate()
            .find(|(_, rows)| rows.iter().any(|t| t.name.eq_ignore_ascii_case(name)))
            .and_then(|(i, _)| view.folders[i].clone())
    }
}

/// The print templates: save the settings as one into a folder, import, and the Template Browser:
/// its folders (New Folder…, Rename Folder…, Delete Folder) and in each the saved templates to
/// apply, export, delete, and drag onto another folder or move there from their menu.
pub fn show(ui: &mut Ui, t: &Tokens, pu: &mut State, view: &Templates, info: &Info<'_>, labels: &Labels) -> Vec<TemplateIntent> {
    let mut actions = Vec::new();
    let ctx = ui.ctx().clone();
    heading(ui, t, "Templates", labels);
    // a folder deleted or renamed by a command is no longer the one Save uses
    if let SaveFolder::Named(name) = &pu.save_folder
        && !view.folders.iter().any(|f| f.as_ref() == Some(name))
    {
        pu.save_folder = SaveFolder::Unpicked;
    }
    ui.horizontal(|ui| {
        let name = crate::text_field::TextField::singleline("field:printTemplateName", &mut pu.template_name)
            .hint(labels.text("Template name"))
            .width(140.0)
            .show(ui, field_options(labels, info.field_edges));
        // The field resets its draft on Escape; the same key also dismisses uncovered Print.
        if name.cancelled() {
            crate::form::field_escape_closes(ui);
        }
        let sent = pu.save_folder.sent().map(|f| f.map(str::to_string));
        if text_button(ui, labels, "printSaveTemplate", "Save", false).clicked() && !pu.template_name.trim().is_empty() {
            actions.push(TemplateIntent::Save { name: pu.template_name.clone(), folder: sent });
        }
        if info.can_import && text_button(ui, labels, "printTemplateImport", "Import…", false).clicked() {
            actions.push(TemplateIntent::Import { folder: shown_save_folder(view, pu) });
        }
    });
    let folders = &view.folders;
    let shown = shown_save_folder(view, pu);
    // (a framework dropdown opens a menu, and a menu opened twice in one pass is two open stages with the same id: the
    // measuring and sizing passes draw this column too, so only the real pass opens it)
    let real = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(labels.text("Folder")).color(t.text_label));
        if !real {
            // (the face only, painted whole: a label here would be squeezed and cut to "User Tem…")
            let (rect, _) = ui.allocate_exact_size(vec2(160.0, 24.0), egui::Sense::hover());
            ui.painter().text(
                rect.left_center() + vec2(8.0, 0.0),
                egui::Align2::LEFT_CENTER,
                folder_label(shown.as_deref(), labels),
                t.font(12.0),
                t.text,
            );
            return;
        }
        // A folder pick closes its popup before Save can receive the next click. Take the picked value only after
        // the menu body has returned; measuring the menu does not commit a pick.
        let picked: std::cell::Cell<Option<Option<String>>> = std::cell::Cell::new(None);
        crate::menus::dropdown_menu(ui, "combo:printSaveFolder", labels.text("Folder"), &folder_label(shown.as_deref(), labels), Some(160.0), |ui| {
            for (j, f) in folders.iter().enumerate() {
                let id = format!("item:printSaveFolder-{j}");
                if crate::menus::menu_row(ui, j, Some(&id), &folder_label(f.as_deref(), labels), None, shown == *f, true) {
                    picked.set(Some(f.clone()));
                }
            }
        });
        if let Some(folder) = picked.into_inner() {
            pu.save_folder = folder.map_or(SaveFolder::User, SaveFolder::Named);
        }
        if text_button(ui, labels, "printTemplateNewFolder", "New Folder…", false).clicked() {
            pu.folder_edit = Some(FolderEdit::default());
            pu.delete_folder = None;
        }
    });
    folder_editor(ui, pu, info.field_edges, labels, &mut actions);
    folder_delete_confirmation(ui, t, pu, labels, &mut actions);
    // Moving or deleting a template during the loop would change later rows' indices or draw a moved row twice.
    let mut change = None;
    for (j, _) in folders.iter().enumerate() {
        folder_rows(ui, pu, j, &RowContext { theme: t, view, info, labels }, &mut actions, &mut change);
    }
    match change {
        Some(TemplateChange::Move { name, folder }) => actions.push(TemplateIntent::Move { name, folder }),
        Some(TemplateChange::Delete { name }) => {
            actions.push(TemplateIntent::Delete(name));
        }
        None => {}
    }
    template_drag_feedback(&ctx, t, pu);
    // nothing in the Templates column closes the dialog
    actions
}

/// The New Folder… / Rename Folder… field under the Save row, while one is open: Return or its
/// button runs the command, Esc or Cancel closes it. A refused name keeps it open, with the reason
/// in a toast.
fn folder_editor(ui: &mut Ui, pu: &mut State, edges: Option<crate::text_field::Edges>, labels: &Labels, actions: &mut Vec<TemplateIntent>) {
    let Some(mut edit) = pu.folder_edit.take() else { return };
    let (mut confirm, mut cancel) = (false, false);
    ui.horizontal(|ui| {
        let r = crate::text_field::TextField::singleline("field:printFolderName", &mut edit.name)
            .hint(labels.text("Folder name"))
            .width(140.0)
            .select_on_focus(true)
            .show(ui, field_options(labels, edges));
        if crate::form::just_opened(ui, "printFolderName") {
            r.response.request_focus();
        }
        match r.ending {
            Some(crate::text_field::Ending::Return) => confirm = true,
            Some(crate::text_field::Ending::Escape) => cancel = true,
            _ => {}
        }
        confirm |= text_button(ui, labels, "printFolderOk", if edit.from.is_some() { "Rename" } else { "Create" }, false).clicked();
        cancel |= text_button(ui, labels, "printFolderCancel", "Cancel", false).clicked();
    });
    if cancel {
        return;
    }
    if confirm && !measuring(ui) {
        actions.push(match &edit.from {
            None => TemplateIntent::CreateFolder(edit.name.clone()),
            Some(from) => TemplateIntent::RenameFolder { from: from.clone(), to: edit.name.clone() },
        });
    }
    pu.folder_edit = Some(edit);
}

/// Delete Folder's question, while it is asked: the folder's templates move to User Templates.
fn folder_delete_confirmation(ui: &mut Ui, t: &Tokens, pu: &mut State, labels: &Labels, actions: &mut Vec<TemplateIntent>) {
    let Some(name) = pu.delete_folder.clone() else { return };
    let question =
        format!("{} {}", labels.format("Delete “{name}”?", &[("name", name.clone())]), labels.text("Its templates move to User Templates."));
    ui.label(egui::RichText::new(question).color(t.text_label));
    ui.horizontal(|ui| {
        if text_button(ui, labels, "printFolderDeleteConfirm", "Delete Folder", false).clicked() {
            actions.push(TemplateIntent::DeleteFolder(name.clone()));
        }
        if text_button(ui, labels, "printFolderDeleteCancel", "Cancel", false).clicked() {
            pu.delete_folder = None;
        }
    });
}

enum TemplateChange {
    Move { name: String, folder: Option<String> },
    Delete { name: String },
}

/// One Template Browser folder: its row (a click opens or closes it, a template dropped on it moves
/// there, its menu has New Folder… and, for the user's folders, Rename Folder… and Delete Folder),
/// then, while it is open, its templates.
struct RowContext<'a, 'b> {
    theme: &'a Tokens,
    view: &'a Templates,
    info: &'a Info<'b>,
    labels: &'a Labels,
}
fn folder_rows(
    ui: &mut Ui,
    pu: &mut State,
    j: usize,
    context: &RowContext<'_, '_>,
    actions: &mut Vec<TemplateIntent>,
    change: &mut Option<TemplateChange>,
) {
    let (t, view, info, labels) = (context.theme, context.view, context.info, context.labels);
    let folders = &view.folders;
    let folder = folders[j].as_deref();
    let label = folder_label(folder, labels);
    let key = folder_key(folder_param(folder));
    let open = !pu.closed_folders.contains(&key);
    let count = view.rows.get(j).map_or(0, Vec::len);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    crate::registry::announce_disclosure(&resp, true, open, &label);
    register(ui, format!("printTemplateFolder-{j}"), r);
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let under_drag = pu.dragging_template.is_some() && drop_target(ui, r, pointer, info.floating);
    if under_drag {
        ui.painter().rect_stroke(r.shrink(1.0), 4.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.hover.gamma_multiply(0.6));
    }
    crate::icons::paint(
        ui.painter(),
        Rect::from_center_size(pos2(r.left() + 8.0, r.center().y), vec2(14.0, 14.0)),
        if open { crate::icons::Icon::ChevronDown } else { crate::icons::Icon::ChevronRight },
        t.text_label,
    );
    ui.painter().text(pos2(r.left() + 20.0, r.center().y), Align2::LEFT_CENTER, &label, t.semibold(12.0), t.text);
    ui.painter().text(pos2(r.right() - 4.0, r.center().y), Align2::RIGHT_CENTER, count.to_string(), t.font(11.0), t.text_dim);
    if resp.clicked() {
        if open {
            pu.closed_folders.push(key);
        } else {
            pu.closed_folders.retain(|c| *c != key);
        }
    }
    if !measuring(ui)
        && under_drag
        && ui.input(|i| i.pointer.primary_released())
        && let Some(name) = pu.dragging_template.take()
    {
        *change = Some(TemplateChange::Move { name, folder: folder.map(str::to_owned) });
    }
    crate::target::context_menu(ui, &resp, &label, |ui| {
        use crate::menus::menu_row;
        let new = format!("item:printFolderNew-{j}");
        if menu_row(ui, "new", Some(&new), labels.text("New Folder…"), None, false, true) {
            pu.folder_edit = Some(FolderEdit::default());
            pu.delete_folder = None;
        }
        if let Some(f) = folder {
            let rename = format!("item:printFolderRename-{j}");
            if menu_row(ui, "rename", Some(&rename), labels.text("Rename Folder…"), None, false, true) {
                pu.folder_edit = Some(FolderEdit { from: Some(f.to_string()), name: f.to_string() });
                pu.delete_folder = None;
            }
            let delete = format!("item:printFolderDelete-{j}");
            if menu_row(ui, "delete", Some(&delete), labels.text("Delete Folder"), None, false, true) {
                pu.delete_folder = Some(f.to_string());
                pu.folder_edit = None;
            }
        }
    });
    if !open {
        return;
    }
    let Some(rows) = view.rows.get(j) else { return };
    for item in rows {
        let (i, name) = (item.index, item.name.as_str());
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            let resp = ui.add(egui::Label::new(egui::RichText::new(name).color(t.text_label)).sense(Sense::click_and_drag()));
            register(ui, format!("printTemplate-{i}"), resp.rect);
            if resp.drag_started() {
                pu.dragging_template = Some(name.to_string());
            }
            crate::target::context_menu(ui, &resp, name, |ui| {
                let header = ui.label(labels.text("Move to Folder"));
                if !measuring(ui) {
                    register(ui, format!("item:printTemplateMoveMenu-{i}"), header.rect);
                }
                for (k, f) in folders.iter().enumerate().filter(|(_, f)| f.as_deref() != folder) {
                    let item = format!("item:printTemplateMove-{i}-{k}");
                    if crate::menus::menu_row(ui, k, Some(&item), &folder_label(f.as_deref(), labels), None, false, true) {
                        *change = Some(TemplateChange::Move { name: name.to_owned(), folder: f.clone() });
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if text_button(ui, labels, &format!("printTemplateDelete-{i}"), "Delete", false).clicked() {
                    *change = Some(TemplateChange::Delete { name: name.to_owned() });
                }
                if info.can_export && text_button(ui, labels, &format!("printTemplateExport-{i}"), "Export…", false).clicked() {
                    actions.push(TemplateIntent::Export { name: name.to_owned() });
                }
                if text_button(ui, labels, &format!("printTemplateApply-{i}"), "Apply", false).clicked() {
                    actions.push(TemplateIntent::Apply(name.to_owned()));
                }
            });
        });
    }
}

/// A template being dragged: its name follows the pointer, and the drag ends with the button's
/// release (after the folder rows, which take the drop) or with Esc.
fn template_drag_feedback(ctx: &egui::Context, t: &Tokens, pu: &mut State) {
    let Some(name) = pu.dragging_template.clone() else { return };
    let (released, down, at, esc) =
        ctx.input(|i| (i.pointer.any_released(), i.pointer.any_down(), i.pointer.latest_pos(), i.key_pressed(egui::Key::Escape)));
    if released || !down || esc {
        pu.dragging_template = None;
        return;
    }
    let Some(at) = at else { return };
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    egui::Area::new(egui::Id::unique("drag-print-template")).order(egui::Order::Tooltip).interactable(false).fixed_pos(at + vec2(14.0, 10.0)).show(
        ctx,
        |ui| {
            egui::Frame::NONE.fill(t.accent).corner_radius(10.0).inner_margin(egui::Margin::symmetric(9, 3)).show(ui, |ui| {
                ui.label(egui::RichText::new(name).color(Color32::WHITE).font(t.semibold(12.0)));
            });
        },
    );
}

pub const KEYS: &[&str] = &[
    "Apply",
    "Cancel",
    "Create",
    "Delete",
    "Delete Folder",
    "Delete “{name}”?",
    "Exported to {path}",
    "Export…",
    "Folder",
    "Folder name",
    "Imported {name}",
    "Import…",
    "Its templates move to User Templates.",
    "Move to Folder",
    "Moved {name} to {folder}",
    "New Folder…",
    "Rename",
    "Rename Folder…",
    "Save",
    "Template name",
    "Templates",
    "User Templates",
    "User Tem…",
    "combo:printSaveFolder",
    "delete",
    "drag-print-template",
    "field:printFolderName",
    "field:printTemplateName",
    "item:printFolderDelete-{j}",
    "item:printFolderNew-{j}",
    "item:printFolderRename-{j}",
    "item:printSaveFolder-{j}",
    "item:printTemplateMove-{i}-{k}",
    "item:printTemplateMoveMenu-{i}",
    "moved",
    "name",
    "new",
    "path",
    "printFolderCancel",
    "printFolderDeleteCancel",
    "printFolderDeleteConfirm",
    "printFolderName",
    "printFolderOk",
    "printSaveTemplate",
    "printTemplate-{i}",
    "printTemplateApply-{i}",
    "printTemplateDelete-{i}",
    "printTemplateExport-{i}",
    "printTemplateFolder-{j}",
    "printTemplateImport",
    "printTemplateNewFolder",
    "rename",
    "{} {}",
];
