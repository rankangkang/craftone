//! Host adapter for Catalog Folders: cached tree, drop dialog, pickers and registered commands.
use lightcraft_workspace_api::Label;
use lightcraft_workspace_api::sidebar::{FolderMenuAction, FolderSnapshot, LABELS, MovedMessage, folder_within, moved_message, same_folder};
use lightcraft_workspace_runtime::sidebar::folders as runtime;
use lightcraft_workspace_ui::sidebar::folders as view;

use super::albums::pointer_over_row;
use super::rows::{MenuAt, apply_click, host_menu, prune_selection, select_context, select_plain, words};
use super::{LightcraftApp, Tokens, json};

fn catalog_label(label: Label) -> lightcraft_catalog::ColorLabel {
    match label {
        Label::Red => lightcraft_catalog::ColorLabel::Red,
        Label::Yellow => lightcraft_catalog::ColorLabel::Yellow,
        Label::Green => lightcraft_catalog::ColorLabel::Green,
        Label::Blue => lightcraft_catalog::ColorLabel::Blue,
        Label::Purple => lightcraft_catalog::ColorLabel::Purple,
    }
}

fn label_style(catalog: &lightcraft_catalog::Catalog) -> view::LabelStyle {
    let mut names: [String; 5] = std::array::from_fn(|_| String::new());
    let mut marks = [[0u8; 4]; 5];
    for (i, label) in LABELS.into_iter().enumerate() {
        let label = catalog_label(label);
        names[i] = crate::i18n::color_label(catalog, label);
        marks[i] = crate::theme::label_color(label).to_array();
    }
    view::LabelStyle { names, marks }
}

pub(super) fn folder_rows(app: &mut LightcraftApp, ui: &mut egui::Ui, nodes: &[lightcraft_catalog::FolderNode]) {
    let snapshot = runtime::snapshot(app.runtime().session(), nodes);
    prune_selection(&mut app.ui.selected_folders, &mut app.ui.folder_selection_anchor, |path| snapshot.node(path).is_some());
    let labels = words(ui.ctx());
    let style = label_style(&app.runtime().session().catalog);
    let out = view::folder_tree_picked(ui, &snapshot, app.ui.show_counts, &labels, &style, &app.ui.selected_folders);
    let mut request: Option<(String, MenuAt)> = None;
    let seed = snapshot.selection.selected_key.as_deref().and_then(|key| key.strip_prefix("libfolder:")).map(str::to_string);
    for event in &out.events {
        match event {
            view::FolderEvent::Activate { path } => {
                select_plain(&mut app.ui.selected_folders, &mut app.ui.folder_selection_anchor, path.clone());
                if let Ok((command, params)) = runtime::row_command(app.runtime().session(), &snapshot, path) {
                    let _ = app.run(command, params);
                }
            }
            view::FolderEvent::Pick { path, mods, visible } => {
                let from = seed.clone().or(app.ui.folder_selection_anchor.clone());
                apply_click(&mut app.ui.selected_folders, &mut app.ui.folder_selection_anchor, visible, path.clone(), *mods, from);
            }
            view::FolderEvent::Menu { key, path, at } => {
                select_context(&mut app.ui.selected_folders, &mut app.ui.folder_selection_anchor, path.clone());
                request = Some((key.clone(), MenuAt::Point(egui::pos2(at[0], at[1]))));
            }
        }
    }
    if app.ui.dragging_photos.is_some() {
        let ids = app.ui.dragging_photos.clone().unwrap_or_default();
        if let Ok(drag) = runtime::snapshot_photo_drag(app.runtime().session(), &snapshot, &ids) {
            for shown in &out.side.shown {
                let Some(row) = out.row(&shown.key) else { continue };
                let Some(node) = snapshot.node(&row.path) else { continue };
                if !pointer_over_row(ui, shown.rect) {
                    continue;
                }
                let mut open = row.open;
                view::spring_open(ui, node, row.open_id, &mut open);
                let name = crate::destination::folder(nodes, &node.path);
                let feedback = view::folder_drop_feedback(node, &drag, &name, &labels);
                let released = ui.input(|i| i.pointer.primary_released());
                if let Some(why) = feedback.why {
                    crate::panels::grid::refuse_drop(app, ui.ctx(), feedback.hint, &why, released);
                    continue;
                }
                crate::panels::grid::drag_hint(ui.ctx(), feedback.hint);
                if feedback.drop.all_here {
                    if released {
                        app.ui.dragging_photos = None;
                    }
                    continue;
                }
                let t = Tokens::get(ui.ctx());
                view::paint_drop_outline(ui, shown.rect, t.accent);
                if released {
                    app.ui.dragging_photos = None;
                    if app.ui.settings.ask_before_move {
                        app.ui.dialog = Some(crate::state::Dialog::MovePhotos {
                            ids: ids.clone(),
                            folder: node.path.clone(),
                            name,
                            files: feedback.drop.files_moved,
                            dont_ask: false,
                            library: snapshot.library,
                        });
                    } else {
                        move_photos_at(app, ui.ctx(), Some(&ids), &node.path, &name, snapshot.library);
                    }
                }
            }
        }
    }
    host_menu(ui, "folders", crate::i18n::tr("Folder"), out.side.response.as_ref(), request, |ui, key| {
        let Some(row) = out.row(key) else { return };
        let Some(node) = snapshot.node(&row.path) else { return };
        let reveal_label = app.services.reveal.is_some().then(|| crate::menus::reveal_label());
        let input = view::FolderMenuInput {
            has_selection: !app.runtime().session().selection.ids.is_empty(),
            pick_available: app.services.pick_folder.is_some() || app.services.picker.is_some(),
            can_move_folder: can_move_folder(app).is_ok(),
            reveal_label,
            style: &style,
        };
        if app.ui.selected_folders.len() >= 2
            && app.ui.selected_folders.iter().any(|path| lightcraft_workspace_api::sidebar::same_folder(path, &node.path))
        {
            let paths: Vec<String> = app.ui.selected_folders.iter().cloned().collect();
            if let Some(action) = view::folder_batch_menu(ui, &paths, &style, &labels) {
                apply_folder_batch(app, ui, action);
            }
        } else if let Some(action) = view::folder_menu(ui, node, &input, &labels) {
            apply_folder_action(app, ui, &snapshot, action);
        }
    });
}

fn apply_folder_batch(app: &mut LightcraftApp, ui: &mut egui::Ui, action: view::FolderBatchAction) {
    let result = match action {
        // Removal asks in a dialog that names one folder or disk, so a batch cannot skip it.
        view::FolderBatchAction::Remove { disk, .. } => Err(crate::i18n::tr(if disk {
            "Remove a disk from Library from its own menu so it asks first"
        } else {
            "Remove folders one at a time so each asks before its photos move to Recently Deleted"
        })
        .to_string()),
        view::FolderBatchAction::SetLabel { paths, label } => {
            app.run("folder.label", json!({ "paths": paths, "label": lightcraft_workspace_api::sidebar::label_id(label) }))
        }
        view::FolderBatchAction::EditLabelNames => app.run("dialog.labelNames", json!({})),
    };
    if let Err(e) = result {
        app.toast(ui.ctx(), e);
    }
}

/// The Folders row that stands for folder `dir`, however it is spelled. `None` when no row is
/// that folder.
pub(crate) fn folder_row_of<'a>(tree: &'a [lightcraft_catalog::FolderNode], dir: &str) -> Option<&'a lightcraft_catalog::FolderNode> {
    tree.iter()
        .filter(|n| folder_within(dir, &n.path))
        .find_map(|n| if same_folder(&n.path, dir) { Some(n) } else { folder_row_of(&n.children, dir) })
}

/// Move photos (`ids`, else the selection) into the folder `path` on disk (`photo.moveToFolder`).
/// Photos that leave the view leave the selection, so nothing done next reaches photos no longer
/// on screen. How many moved, or why none did.
pub(crate) fn move_photos(app: &mut LightcraftApp, ids: Option<&[u64]>, path: &str) -> Result<u64, String> {
    let library = app.runtime().library_generation();
    let (command, params) = runtime::move_photos_command(app.runtime().session(), library, ids, path)?;
    let result = app.run(command, params)?;
    keep_selection_visible(app);
    Ok(result["moved"].as_u64().unwrap_or(0))
}

/// [`move_photos`] against the library generation a drop or menu choice came from.
fn move_photos_at(app: &mut LightcraftApp, ctx: &egui::Context, ids: Option<&[u64]>, path: &str, name: &str, library: u64) {
    let result = runtime::move_photos_command(app.runtime().session(), library, ids, path).and_then(|(command, params)| app.run(command, params));
    match result {
        Ok(result) => {
            runtime::keep_selection_visible(app.runtime_mut().session_mut());
            app.toast(ctx, moved_text(result["moved"].as_u64().unwrap_or(0), name));
        }
        Err(e) => app.toast(ctx, e),
    }
}

/// After a move: the photos no longer in the view leave the selection, and the active photo
/// with them.
pub(crate) fn keep_selection_visible(app: &mut LightcraftApp) {
    runtime::keep_selection_visible(app.runtime_mut().session_mut());
}

/// What a move of `n` photos into the folder `name` says: how many moved and that Undo moves them
/// back, or that they were there already.
pub(crate) fn moved_text(n: u64, name: &str) -> String {
    match moved_message(n, name) {
        MovedMessage::AlreadyIn(name) => crate::i18n::tr_format!("Already in “{}”", name),
        MovedMessage::Moved { count, name } => {
            crate::i18n::tr_format!("Moved {n} file{} to “{}”. Edit → Undo moves them back.", if count == 1 { "" } else { "s" }, name, n = count)
        }
    }
}

/// What `folder.create` of the folder at `path` inside `parent` says when it succeeds: the folder
/// is on disk now, but it has no photos, so the Folders list may not show it yet.
pub(crate) fn created_text(path: &str, parent: &str) -> String {
    let created = lightcraft_workspace_api::sidebar::created_folder(path, parent);
    let parent = lightcraft_catalog::folders::folder_label(&created.parent);
    crate::i18n::tr_format!("Created folder “{name}” in “{parent}”", name = created.name, parent = parent)
}

/// Move Folder To… can't start while Open Library… or New Library… waits for its folder.
pub(super) fn can_move_folder(app: &LightcraftApp) -> Result<(), String> {
    runtime::can_move_folder(app.pending_picks.iter().map(|p| p.command.as_str()))
}

/// Move Folder To… of a folder row: asks for the destination through the shared folder dialog,
/// off the UI thread where the host has one, and runs `folder.move` when it closes.
pub(super) fn move_folder_item(app: &mut LightcraftApp, ui: &mut egui::Ui, path: &str) {
    if app.services.pick_folder.is_none() && app.services.picker.is_none() {
        return;
    }
    if let Err(e) = can_move_folder(app) {
        app.toast(ui.ctx(), e);
        return;
    }
    let req = crate::pick::PickRequest::folder(crate::i18n::tr("Move Folder To…"));
    let params = json!({"path": path});
    let picked = crate::pick::ask(app, "folder.move", &params, "into", req, |s| s.pick_folder.as_mut().and_then(|f| f()).map(|x| vec![x]));
    if let crate::pick::Picked::Now(v) = picked
        && let Some(into) = v.into_iter().next()
    {
        let said = runtime::move_folder_command(app.runtime().session(), app.runtime().library_generation(), path, &into)
            .and_then(|(command, params)| app.run(command, params))
            .map(|r| crate::pick::answered_message("folder.move", &r));
        match said {
            Ok(Some(text)) | Err(text) => app.toast(ui.ctx(), text),
            Ok(None) => {}
        }
    }
}

/// Open Synchronize Folder… for `path`, saying why when it cannot start.
pub(super) fn synchronize_folder(app: &mut LightcraftApp, ctx: &egui::Context, path: &str, name: &str, disk: bool) {
    if let Err(e) = crate::sync::open(app, path, name, disk) {
        app.toast(ctx, e);
    }
}

/// Show `path` in Finder / Explorer through the host's reveal worker.
pub(super) fn reveal_folder(app: &mut LightcraftApp, path: &str) {
    let _ = crate::menus::reveal_path(app, path);
}

fn apply_folder_action(app: &mut LightcraftApp, ui: &mut egui::Ui, snapshot: &FolderSnapshot, action: FolderMenuAction) {
    match runtime::menu_plan(app.runtime().session(), snapshot, &action) {
        Ok(runtime::FolderPlan::Commands(commands)) => {
            for (command, params) in commands {
                if let Err(e) = app.run(command, params) {
                    app.toast(ui.ctx(), e);
                }
            }
        }
        Ok(runtime::FolderPlan::Rename { path, name, label }) => {
            app.ui.dialog = Some(crate::state::Dialog::TextPrompt {
                title: crate::i18n::tr_format!("Rename “{name}”", name = label),
                hint: "Folder name (renamed on disk; its photos follow)".into(),
                value: name,
                command: "folder.rename".into(),
                params: json!({"path": path}),
                key: "name".into(),
                scope: None,
            });
        }
        Ok(runtime::FolderPlan::MoveFolder { path }) => move_folder_item(app, ui, &path),
        Ok(runtime::FolderPlan::NewFolder { parent, label }) => {
            app.ui.dialog = Some(crate::state::Dialog::TextPrompt {
                title: crate::i18n::tr_format!("New Folder in “{name}”", name = label),
                hint: "Folder name (created on disk)".into(),
                value: String::new(),
                command: "folder.create".into(),
                params: json!({"parent": parent}),
                key: "name".into(),
                scope: None,
            });
        }
        Ok(runtime::FolderPlan::MovePhotos { path, name: _, library }) => {
            let tree = {
                let (runtime, caches) = app.split_runtime_caches();
                caches.folder_tree(&runtime.session().catalog)
            };
            let name = crate::destination::folder(&tree, &path);
            move_photos_at(app, ui.ctx(), None, &path, &name, library);
        }
        Ok(runtime::FolderPlan::Synchronize { path, name, disk }) => synchronize_folder(app, ui.ctx(), &path, &name, disk),
        Ok(runtime::FolderPlan::Reveal { path }) => reveal_folder(app, &path),
        Ok(runtime::FolderPlan::RemoveFromLibrary { path, name, count, disk }) => {
            app.ui.dialog = Some(crate::state::Dialog::RemoveFolder { path, name, count, disk });
        }
        Err(e) => app.toast(ui.ctx(), e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_catalog::{Op, Photo, Source};
    use lightcraft_engine::Session;
    use serde_json::json;

    #[test]
    fn sidebar_batch_folder_remove_and_label_are_one_undo_step() {
        let mut session = Session::new();
        for path in ["/pics/2025/alps/a.jpg", "/pics/2026/beach/c.jpg"] {
            let id = session.catalog.alloc_photo_id();
            let photo = Photo::new(id, Source::File { path: path.into() }, "x.jpg", "JPEG", 8, 6, "2026-01-01T00:00:00");
            session.catalog.apply(Op::AddPhoto { photo: Box::new(photo) }).unwrap();
        }
        let paths = ["/pics/2025/alps", "/pics/2026/beach"];
        session.execute("folder.label", &json!({ "paths": paths, "label": "red" })).unwrap();
        session.execute("edit.undo", &json!({})).unwrap();
        session.execute("library.removeFolder", &json!({ "paths": paths })).unwrap();
        session.execute("edit.undo", &json!({})).unwrap();
    }

    #[test]
    fn sidebar_batch_folder_remove_is_refused_instead_of_bypassing_confirmation() {
        let mut session = Session::new();
        for path in ["/pics/2025/alps/a.jpg", "/pics/2026/beach/c.jpg"] {
            let id = session.catalog.alloc_photo_id();
            let photo = Photo::new(id, Source::File { path: path.into() }, "x.jpg", "JPEG", 8, 6, "2026-01-01T00:00:00");
            session.catalog.apply(Op::AddPhoto { photo: Box::new(photo) }).unwrap();
        }
        let mut app = crate::LightcraftApp::new(session, crate::Services { png: None, ..Default::default() });
        let ctx = egui::Context::default();
        for (disk, needle) in [(false, "one at a time"), (true, "own menu")] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                apply_folder_batch(&mut app, ui, view::FolderBatchAction::Remove { paths: vec!["/pics/2025/alps".into()], disk });
            });
            output.textures_delta.clear();
            let toast = app.ui.toast.as_ref().map(|toast| toast.0.clone()).unwrap_or_default();
            assert!(toast.contains(needle), "disk={disk}: {toast}");
        }
        assert!(app.runtime().session().catalog.photos().all(|photo| !photo.deleted), "no photo moved to Recently Deleted");
    }
}
