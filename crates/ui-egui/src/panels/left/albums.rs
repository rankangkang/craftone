//! Host adapter for Albums: caches, dialogs, drag state and registered commands.
use egui::{Rect, pos2, vec2};
use lightcraft_workspace_api::sidebar::{AlbumDrop, AlbumMenuAction, AlbumSnapshot, can_drop_album};
use lightcraft_workspace_runtime::sidebar::albums as runtime;
use lightcraft_workspace_ui::labels::Labels;
use lightcraft_workspace_ui::sidebar::albums as view;
use serde_json::json;

use super::rows::{AlbumDrag, MenuAt, apply_click, host_menu, prune_selection, select_context, select_plain, set_tree_open, words};
use super::{AlbumId, LightcraftApp, Tokens};

pub(crate) use lightcraft_workspace_api::sidebar::SIDEBAR_ALBUMS;
pub use lightcraft_workspace_api::sidebar::auto_scroll_speed;

fn filter_label_text(filter: &lightcraft_catalog::Filter, catalog: &lightcraft_catalog::Catalog) -> String {
    crate::i18n::filter_label(filter, catalog)
}

fn problem_line_text(problem: &lightcraft_catalog::rules::Problem) -> String {
    crate::i18n::problem_line(problem)
}

fn loop_note_text(catalog: &lightcraft_catalog::Catalog, id: lightcraft_catalog::AlbumId) -> Option<(String, String)> {
    crate::i18n::album_loop_note(catalog, id)
}

fn smart_title_text(rules: &str) -> String {
    crate::i18n::tr_format!("Smart album: {}", rules)
}

/// Albums: the tree of albums and the folders they are sorted into. `reveal`: an album just made,
/// whose folders open down to it. `salt`: which list this is (one of [`ALBUM_LISTS`]).
pub(crate) fn albums_rows(app: &mut LightcraftApp, ui: &mut egui::Ui, reveal: Option<u64>, salt: &str) {
    let (counts, problems) = {
        let (runtime, caches) = app.split_runtime_caches();
        let generation = runtime.library_generation();
        let now = (runtime.session().clock)();
        let catalog = &runtime.session().catalog;
        let counts = caches.album_counts(catalog, generation, &now, ui.ctx());
        let problems = caches.smart_album_problems(catalog);
        (counts, problems)
    };
    let fix_heading = crate::i18n::tr("Some rules need fixing (Edit Smart Album…):");
    let text = runtime::AlbumText {
        filter_label: &filter_label_text,
        problem_line: &problem_line_text,
        loop_note: &loop_note_text,
        smart_title: &smart_title_text,
        fix_heading,
    };
    let snapshot = runtime::snapshot(app.runtime().session(), &counts, &problems, reveal, &text);
    prune_selection(&mut app.ui.selected_albums, &mut app.ui.album_selection_anchor, |id| snapshot.entry(*id).is_some());
    let labels = words(ui.ctx());
    let out = view::album_tree_picked(ui, &snapshot, app.ui.show_counts, salt, &labels, &app.ui.selected_albums);
    let mut request: Option<(String, MenuAt)> = None;
    for event in &out.events {
        match event {
            view::AlbumEvent::Activate { id } => {
                select_plain(&mut app.ui.selected_albums, &mut app.ui.album_selection_anchor, *id);
                if let Ok((command, params)) = runtime::source_command(app.runtime().session(), &snapshot, *id) {
                    let _ = app.run(command, params);
                }
            }
            view::AlbumEvent::Pick { id, mods, visible } => {
                let seed = snapshot.selected.or(app.ui.album_selection_anchor);
                apply_click(&mut app.ui.selected_albums, &mut app.ui.album_selection_anchor, visible, *id, *mods, seed);
            }
            view::AlbumEvent::Menu { key, id, at } => {
                select_context(&mut app.ui.selected_albums, &mut app.ui.album_selection_anchor, *id);
                request = Some((key.clone(), MenuAt::Point(pos2(at[0], at[1]))));
            }
        }
    }
    let drag = app.ui.dragging_photos.as_deref().map(|ids| runtime::photo_drag(app.runtime().session(), ids));
    for shown in &out.side.shown {
        let Some(node) = out.node(&shown.key) else { continue };
        if app.ui.dragging_album.is_some() {
            album_drag_over(app, ui, shown.rect, node, &snapshot, salt);
        } else if app.ui.dragging_photos.is_some()
            && let Some(drag) = &drag
        {
            photo_drop_target(app, ui, shown.rect, node, &snapshot, drag, &labels);
        }
    }
    host_menu(ui, salt, crate::i18n::tr("Album"), out.side.response.as_ref(), request, |ui, key| {
        let Some(node) = out.node(key) else { return };
        let devices = runtime::devices();
        let presets: Vec<String> = app.runtime().session().all_export_presets().into_iter().map(|(preset, _)| preset.name).collect();
        let input = view::AlbumMenuInput {
            export_presets: &presets,
            devices: &devices,
            local_only_selection: runtime::local_only_selection(app.runtime().session()),
        };
        if app.ui.selected_albums.len() >= 2 && app.ui.selected_albums.contains(&node.id) {
            let ids: Vec<u64> = app.ui.selected_albums.iter().copied().collect();
            if let Some(action) = view::album_batch_menu(ui, &snapshot, &ids, &labels) {
                apply_album_batch(app, ui, action);
            }
        } else if let Some(action) = view::album_context_menu(ui, &snapshot, node.id, &input, &labels) {
            apply_album_action(app, ui, &snapshot, action);
        }
    });
}

fn apply_album_batch(app: &mut LightcraftApp, ui: &mut egui::Ui, action: view::AlbumBatchAction) {
    let result = match action {
        view::AlbumBatchAction::Delete { ids } => app.run("album.delete", json!({ "ids": ids })),
        view::AlbumBatchAction::Move { ids, parent } => app.run("album.move", json!({ "ids": ids, "parent": parent })),
    };
    if let Err(e) = result {
        app.toast(ui.ctx(), e);
    }
}

/// Run one Albums context-menu action through the runtime command plan.
fn apply_album_action(app: &mut LightcraftApp, ui: &mut egui::Ui, snapshot: &AlbumSnapshot, action: AlbumMenuAction) {
    match runtime::menu_plan(app.runtime().session(), snapshot, &action) {
        Ok(runtime::AlbumPlan::Commands(commands)) => {
            let mut error = None;
            for (command, params) in commands {
                match app.run(command, params) {
                    Ok(result) => {
                        if matches!(action, AlbumMenuAction::AddSelectedPhotos { .. }) {
                            crate::panels::grid::toast_skipped(app, ui.ctx(), &result);
                        }
                    }
                    Err(e) => error = Some(e),
                }
            }
            if let Some(e) = error {
                app.toast(ui.ctx(), e);
            }
        }
        Ok(runtime::AlbumPlan::Rename { id, name }) => {
            app.ui.dialog = Some(crate::state::Dialog::RenameAlbum { id, name });
        }
        Err(e) => app.toast(ui.ctx(), e),
    }
}

/// Whether the pointer is over `rect` and over what the panel shows of it (a row scrolled out of
/// sight is not a drop target).
fn pointer_over(ui: &egui::Ui, rect: Rect) -> bool {
    crate::docking::drop_target(ui, rect, ui.input(|i| i.pointer.latest_pos()))
}

/// [`pointer_over`] for a row: a row scrolled beneath the pinned header is covered by it, so the
/// pointer there is over the header, not over the row.
pub(super) fn pointer_over_row(ui: &egui::Ui, rect: Rect) -> bool {
    pointer_over(ui, rect) && !pointer_on_pinned_header(ui)
}

/// A row that can't hold photos, while photos are dragged from the grid: the not-allowed cursor
/// and a label saying so (`hint`); a release there says why (`why`) and changes nothing.
pub(super) fn refuse_photos(app: &mut LightcraftApp, ui: &mut egui::Ui, rect: Rect, hint: &str, why: &str) {
    if app.ui.dragging_photos.is_none() || !pointer_over_row(ui, rect) {
        return;
    }
    let released = ui.input(|i| i.pointer.primary_released());
    crate::panels::grid::refuse_drop(app, ui.ctx(), hint.to_string(), why, released);
}

/// Where the pinned header was drawn last frame, if one was (rows are laid out before it).
fn pinned_rect(ui: &egui::Ui) -> Option<Rect> {
    ui.data(|d| d.get_temp::<Option<Rect>>(egui::Id::unique("left-pinned-rect"))).flatten()
}

fn pointer_on_pinned_header(ui: &egui::Ui) -> bool {
    let pos = ui.input(|i| i.pointer.latest_pos());
    pinned_rect(ui).zip(pos).is_some_and(|(r, p)| r.contains(p))
}

/// While an album, or photos from the grid, are dragged over the sidebar: scrolls it when the
/// pointer is near its top or bottom edge, so rows beyond the visible part can be reached. Call
/// inside the scroll area.
pub(crate) fn drag_auto_scroll(app: &LightcraftApp, ui: &egui::Ui) {
    if app.ui.dragging_album.is_none() && app.ui.dragging_photos.is_none() && app.ui.dragging_section.is_none() {
        return;
    }
    let view = ui.clip_rect();
    let Some(p) = ui.input(|i| i.pointer.latest_pos()).filter(|p| p.x >= view.left() && p.x <= view.right()) else { return };
    let from_pinned = egui::Id::unique("left-section-drag-from-pinned");
    if app.ui.dragging_section.is_some() && ui.data(|d| d.get_temp::<bool>(from_pinned)) == Some(true) {
        if pointer_on_pinned_header(ui) {
            return;
        }
        ui.data_mut(|d| d.insert_temp(from_pinned, false));
    }
    let speed = auto_scroll_speed(p.y, view.top(), view.bottom());
    if speed != 0.0 {
        ui.scroll_with_delta_animation(vec2(0.0, -speed * ui.input(|i| i.stable_dt).min(0.1)), egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
}

/// Ends a drag that ran `result`: the folders down to the album open so it shows in its new place.
fn finish_drop(app: &mut LightcraftApp, ui: &egui::Ui, dragged: u64, result: Result<serde_json::Value, String>) {
    forget_hover(app, ui.ctx());
    match result {
        Ok(_) => {
            app.ui.reveal_album = Some(dragged);
            ui.ctx().request_repaint();
        }
        Err(e) => app.toast(ui.ctx(), e),
    }
    app.ui.dragging_album = None;
}

/// Forgets how long the pointer rested on each folder (a new drag starts counting again).
pub(crate) fn forget_hover(app: &LightcraftApp, ctx: &egui::Context) {
    let ids: Vec<u64> = app.runtime().session().catalog.albums().filter(|album| album.folder).map(|album| album.id.0).collect();
    view::forget_hover(ctx, &ids);
}

fn moving_albums(app: &LightcraftApp, dragged: u64) -> Vec<u64> {
    if app.ui.selected_albums.len() >= 2 && app.ui.selected_albums.contains(&dragged) {
        app.ui.selected_albums.iter().copied().collect()
    } else {
        vec![dragged]
    }
}

fn drop_albums(app: &mut LightcraftApp, snapshot: &AlbumSnapshot, dragged: u64, drop: AlbumDrop) -> Result<serde_json::Value, String> {
    let ids = moving_albums(app, dragged);
    if ids.len() >= 2 {
        return match drop {
            AlbumDrop::Into(folder) => app.run("album.move", json!({ "ids": ids, "parent": folder })),
            AlbumDrop::Place { .. } => {
                Err(crate::i18n::tr("Drop several albums on a folder to move them together; placing between rows moves one album at a time")
                    .to_string())
            }
        };
    }
    runtime::drop_command(app.runtime().session(), snapshot, dragged, drop).and_then(|(command, params)| app.run(command, params))
}

fn drop_albums_top(app: &mut LightcraftApp, snapshot: &AlbumSnapshot, dragged: u64) -> Result<serde_json::Value, String> {
    let ids = moving_albums(app, dragged);
    if ids.len() >= 2 {
        return app.run("album.move", json!({ "ids": ids, "parent": null }));
    }
    runtime::top_level_drop_command(app.runtime().session(), snapshot, dragged).and_then(|(command, params)| app.run(command, params))
}

/// A row while an album is dragged: paint where it would land and run the move or placement on
/// release. A closed folder opens once the pointer rests on it.
fn album_drag_over(app: &mut LightcraftApp, ui: &mut egui::Ui, rect: Rect, node: &view::AlbumNode, snapshot: &AlbumSnapshot, salt: &str) {
    let Some(dragged) = app.ui.dragging_album else { return };
    let Some(pos) = ui.input(|i| i.pointer.latest_pos()).filter(|_| pointer_over_row(ui, rect)) else {
        if node.open_id.is_some() {
            view::clear_hover(ui, salt, node.id);
        }
        return;
    };
    let frac = ((pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    let drop = lightcraft_workspace_api::sidebar::album_drop_at(snapshot, dragged, node.id, frac, node.open);
    let inside = matches!(drop, Some(AlbumDrop::Into(_)));
    if let Some(open_id) = node.open_id {
        if inside && !node.open {
            if view::hover_open(ui, salt, node.id, true) {
                set_tree_open(ui, open_id, true);
            }
        } else {
            view::hover_open(ui, salt, node.id, false);
        }
    }
    if let Some(drop) = drop {
        let t = Tokens::get(ui.ctx());
        view::paint_drop(ui, rect, node.depth, drop, t.accent);
        if ui.input(|i| i.pointer.primary_released()) {
            let result = drop_albums(app, snapshot, dragged, drop);
            finish_drop(app, ui, dragged, result);
        }
    }
}

/// While an album that sits in a folder is dragged: the "Albums" header takes it back to the top
/// level (outlined, with a hint). The header stays in view however long the tree is, and nothing
/// moves when it appears.
pub(crate) fn top_level_drop_target(app: &mut LightcraftApp, ui: &mut egui::Ui, header: Rect) {
    let Some(dragged) = app.ui.dragging_album else { return };
    let snapshot = runtime::topology(app.runtime().session());
    if !can_drop_album(&snapshot, dragged, None) {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let over = pointer_over(ui, header);
    view::paint_top_level_drop(ui, header, t.accent, t.text_dim, t.font(12.5), over, crate::i18n::tr("Top Level"));
    if over && ui.input(|i| i.pointer.primary_released()) {
        let result = drop_albums_top(app, &snapshot, dragged);
        finish_drop(app, ui, dragged, result);
    }
}

/// While an album is dragged in the sidebar: its name at the pointer; the drag ends when the
/// button is up (the drop targets act on the release frame, before this runs).
pub fn album_drag_feedback(app: &mut LightcraftApp, ctx: &egui::Context) {
    let Some(id) = app.ui.dragging_album else { return };
    let (released, down, pos) = ctx.input(|i| (i.pointer.primary_released(), i.pointer.primary_down(), i.pointer.latest_pos()));
    if released || !down {
        app.ui.dragging_album = None;
        forget_hover(app, ctx);
        return;
    }
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    if craft::ui::runtime::drag::active::<AlbumDrag>(ctx).is_some() {
        return;
    }
    let (Some(pos), Some(name)) = (pos, app.runtime().session().catalog.album(AlbumId(id)).map(|album| album.name.clone())) else { return };
    let t = Tokens::get(ctx);
    egui::Area::new(egui::Id::unique("drag-album")).order(egui::Order::Tooltip).interactable(false).fixed_pos(pos + vec2(14.0, 10.0)).show(
        ctx,
        |ui| {
            egui::Frame::NONE.fill(t.accent).corner_radius(10.0).inner_margin(egui::Margin::symmetric(9, 3)).show(ui, |ui| {
                ui.label(egui::RichText::new(name).color(egui::Color32::WHITE).font(t.semibold(12.0)));
            });
        },
    );
}

/// An album row while photos are dragged from the grid: highlighted under the pointer, the dragged
/// label saying how many photos a release there adds; a release adds them and says how it went.
fn photo_drop_target(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    rect: Rect,
    node: &view::AlbumNode,
    snapshot: &AlbumSnapshot,
    drag: &lightcraft_workspace_api::sidebar::AlbumPhotoDrag,
    labels: &Labels,
) {
    let Some(album) = snapshot.entry(node.id) else { return };
    if !pointer_over_row(ui, rect) {
        return;
    }
    let released = ui.input(|i| i.pointer.primary_released());
    match view::photo_feedback(album, drag, labels) {
        view::AlbumPhotoFeedback::Refuse { hint, why } => {
            crate::panels::grid::refuse_drop(app, ui.ctx(), hint, &why, released);
        }
        view::AlbumPhotoFeedback::Nothing { hint, why: Some(why), .. } => {
            crate::panels::grid::refuse_drop(app, ui.ctx(), hint, &why, released);
        }
        view::AlbumPhotoFeedback::Nothing { hint, why: None, .. } => {
            crate::panels::grid::drag_hint(ui.ctx(), hint);
            if released {
                app.ui.dragging_photos = None;
            }
        }
        view::AlbumPhotoFeedback::Add { hint, already, .. } => {
            crate::panels::grid::drag_hint(ui.ctx(), hint);
            let t = Tokens::get(ui.ctx());
            view::paint_drop(ui, rect, node.depth, AlbumDrop::Into(node.id), t.accent);
            if released {
                let ids = app.ui.dragging_photos.clone().unwrap_or_default();
                app.ui.dragging_photos = None;
                let name = app
                    .runtime()
                    .session()
                    .catalog
                    .album(lightcraft_catalog::AlbumId(album.id))
                    .map(|album| crate::destination::album(&app.runtime().session().catalog, album))
                    .unwrap_or_else(|| album.name.clone());
                let result = runtime::add_photos_command(app.runtime().session(), snapshot, album.id, Some(&ids))
                    .and_then(|(command, params)| app.run(command, params));
                match result {
                    Ok(value) => {
                        let summary = runtime::added_summary(&value);
                        app.toast(ui.ctx(), view::added_message(&name, summary.added, summary.skipped, already, labels));
                    }
                    Err(e) => app.toast(ui.ctx(), e),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_engine::Session;
    use serde_json::json;

    fn album(session: &mut Session, name: &str) -> u64 {
        session.execute("album.create", &json!({ "name": name })).unwrap()["id"].as_u64().unwrap()
    }

    #[test]
    fn sidebar_batch_album_delete_and_move_are_one_undo_step() {
        let mut session = Session::new();
        let folder = session.execute("album.create", &json!({ "name": "Folder", "folder": true })).unwrap()["id"].as_u64().unwrap();
        let a = album(&mut session, "A");
        let b = album(&mut session, "B");
        let c = album(&mut session, "C");
        session.execute("album.delete", &json!({ "ids": [a, c] })).unwrap();
        assert!(session.catalog.album(AlbumId(a)).is_none());
        assert!(session.catalog.album(AlbumId(b)).is_some());
        session.execute("edit.undo", &json!({})).unwrap();
        assert!(session.catalog.album(AlbumId(a)).is_some() && session.catalog.album(AlbumId(c)).is_some());
        session.execute("album.move", &json!({ "ids": [a, b], "parent": folder })).unwrap();
        assert_eq!(session.catalog.album(AlbumId(a)).unwrap().parent, Some(AlbumId(folder)));
        session.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(session.catalog.album(AlbumId(a)).unwrap().parent, None);
    }

    #[test]
    fn sidebar_multi_album_drop_moves_all_into_a_folder_and_refuses_edge_placement() {
        let mut app = LightcraftApp::new(Session::new(), crate::Services { png: None, ..Default::default() });
        let folder = app.run("album.create", json!({ "name": "Folder", "folder": true })).unwrap()["id"].as_u64().unwrap();
        let a = app.run("album.create", json!({ "name": "A" })).unwrap()["id"].as_u64().unwrap();
        let b = app.run("album.create", json!({ "name": "B" })).unwrap()["id"].as_u64().unwrap();
        let c = app.run("album.create", json!({ "name": "C" })).unwrap()["id"].as_u64().unwrap();
        app.ui.selected_albums = [a, b].into_iter().collect();

        let snapshot = runtime::topology(app.runtime().session());
        let err = drop_albums(&mut app, &snapshot, a, AlbumDrop::Place { parent: None, before: Some(c), above: true }).unwrap_err();
        assert!(err.contains("folder"), "multi-album edge placement is refused, not applied to one album: {err}");
        assert_eq!(app.runtime().session().catalog.album(AlbumId(a)).unwrap().parent, None);
        assert_eq!(app.runtime().session().catalog.album(AlbumId(b)).unwrap().parent, None);

        let snapshot = runtime::topology(app.runtime().session());
        drop_albums(&mut app, &snapshot, a, AlbumDrop::Into(folder)).unwrap();
        assert_eq!(app.runtime().session().catalog.album(AlbumId(a)).unwrap().parent, Some(AlbumId(folder)));
        assert_eq!(app.runtime().session().catalog.album(AlbumId(b)).unwrap().parent, Some(AlbumId(folder)));
    }
}
