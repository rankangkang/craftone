//! Host adapter for the Keyword List panel.
//!
//! The tree layout, ticks, rows, controls, menus and drag feedback live in
//! `lightcraft-workspace-api`, `lightcraft-workspace-runtime` and `lightcraft-workspace-ui`. This
//! module owns the catalog caches, dialogs, toasts and registered commands.
use std::ops::Deref;
use std::sync::Arc;

use lightcraft_catalog::keywords::{KeywordInfo, same};
use lightcraft_catalog::{Catalog, PhotoId};
pub(crate) use lightcraft_workspace_api::keyword_list::Shown;
use lightcraft_workspace_api::keyword_list::{Action, DropTarget, FILTER, Flat as ApiFlat, MenuAction, ROW_PARTS, Ticks as ApiTicks};
#[cfg(test)]
pub(crate) use lightcraft_workspace_api::keyword_list::{Row, Tick};
use lightcraft_workspace_runtime::keyword_list as keyword_runtime;
use lightcraft_workspace_ui::{keyword_list as keyword_view, labels::Labels};

use crate::LightcraftApp;
use crate::state::Dialog;

/// Long edge of the keyword list layout cache; the host compatibility facade.
#[derive(Clone, Debug, Default)]
pub(crate) struct Flat(ApiFlat);

impl Deref for Flat {
    type Target = ApiFlat;
    fn deref(&self) -> &ApiFlat {
        &self.0
    }
}

impl Flat {
    #[cfg(test)]
    pub(crate) fn of(tree: &[lightcraft_catalog::KeywordNode]) -> Flat {
        Flat(keyword_runtime::flat_of(tree))
    }

    pub(crate) fn after(last: Option<&Flat>, tree: &[lightcraft_catalog::KeywordNode]) -> Flat {
        Flat(keyword_runtime::flat_after(last.map(|f| &f.0), tree))
    }
}

/// The selection's keyword tick boxes, over distinct selected photos.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ticks(ApiTicks);

impl Deref for Ticks {
    type Target = ApiTicks;
    fn deref(&self) -> &ApiTicks {
        &self.0
    }
}

impl Ticks {
    pub(crate) fn of(catalog: &Catalog, photos: &[PhotoId]) -> Ticks {
        Ticks(keyword_runtime::ticks(catalog, photos))
    }
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-keyword-list-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let text = Arc::new(Labels::new(keyword_view::KEYS.iter().map(|key| (*key, crate::i18n::tr(key).to_owned()))));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

#[cfg(test)]
fn spoken_path(path: &str) -> String {
    lightcraft_workspace_api::keyword_list::spoken_path(path)
}

fn hover_path(path: &str) -> String {
    lightcraft_workspace_api::keyword_list::hover_path(path)
}

#[cfg(test)]
fn drag_leaf(keyword: &str) -> String {
    lightcraft_workspace_api::keyword_list::drag_leaf(keyword)
}

#[cfg(test)]
fn inside_said(inside: &[String]) -> Option<String> {
    let named = inside.iter().take(lightcraft_workspace_api::keyword_list::INSIDE_NAMED).map(|name| spoken_path(name)).collect::<Vec<_>>().join(", ");
    let more = inside.len().saturating_sub(lightcraft_workspace_api::keyword_list::INSIDE_NAMED);
    let names = if more > 0 { format!("{named} {}", crate::i18n::tr_format!("+{n} more", n = more)) } else { named };
    (!inside.is_empty()).then(|| crate::i18n::tr_format!("Inside: {names}", names = names))
}

/// The Create Keyword Tag dialog's "Put inside …" tick box.
#[cfg(test)]
pub(crate) fn put_inside_label(parent: &str) -> String {
    crate::i18n::tr_format!("Put inside “{parent}”", parent = hover_path(parent))
}

/// `ui.revealWidget` on a Keyword List row: open its parents and scroll to it next frame.
pub(crate) fn reveal(app: &mut LightcraftApp, ctx: &egui::Context, id: &str) -> Result<(), String> {
    let Some(path) = ROW_PARTS.iter().find_map(|part| id.strip_prefix(part)) else {
        return Err(format!(
            "ui.revealWidget: `{id}` is not a Keyword List row ({}<keyword>): only those are revealed",
            ROW_PARTS.join("<keyword>, ")
        ));
    };
    if app.ui.right != crate::state::RightPanel::Keywords || app.ui.section_folded("keywordList") {
        return Err("ui.revealWidget: the Keyword List isn't shown (ui.set {\"right\": \"keywords\"}, and its title unfolded)".into());
    }
    let flat = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.keyword_flat(&runtime.session().catalog)
    };
    let filter: String = ctx.data(|d| d.get_temp(egui::Id::unique(FILTER)).unwrap_or_default());
    match keyword_runtime::reveal(&flat, path, &filter, &app.ui.keyword_list_open) {
        Ok(reveal) => {
            for parent in reveal.open {
                if !app.ui.keyword_list_open.iter().any(|open| same(open, &parent)) {
                    app.ui.keyword_list_open.push(parent);
                }
            }
            app.ui.keyword_list_reveal = Some(reveal.path);
            Ok(())
        }
        Err(lightcraft_workspace_api::keyword_list::RevealError::Unknown) => Err(format!("ui.revealWidget: there is no keyword `{path}`")),
        Err(lightcraft_workspace_api::keyword_list::RevealError::Filtered(filter)) => {
            Err(format!("ui.revealWidget: `{path}` is not in the Keyword List: its filter `{filter}` leaves it out"))
        }
    }
}

/// After the keyword `from` became `to`, keep the pick and open levels following it.
pub(crate) fn follow(app: &mut LightcraftApp, from: &str, to: &str) {
    let (runtime, ui) = app.split_runtime_ui_mut();
    keyword_runtime::follow_after(runtime.session_mut(), &mut ui.keyword_list_selected, &mut ui.keyword_list_open, from, to);
}

/// Draw the dragged keyword's label; clears the drag when the button is released.
pub fn drag_feedback(app: &mut LightcraftApp, ctx: &egui::Context) {
    let Some(keyword) = app.ui.dragging_keyword.clone() else { return };
    if !keyword_view::drag_feedback(ctx, &keyword) {
        app.ui.dragging_keyword = None;
    }
}

struct HostAdapter<'a> {
    caches: &'a mut crate::Caches,
    catalog: &'a Catalog,
    selection: &'a [PhotoId],
    dragging_photos: Option<Vec<u64>>,
}

impl keyword_view::Host for HostAdapter<'_> {
    fn rows(&mut self, filter: &str, open: &[String]) -> (Arc<ApiFlat>, Arc<Vec<Shown>>, Arc<ApiTicks>) {
        let flat = self.caches.keyword_flat(self.catalog);
        let (_, rows) = self.caches.keyword_rows(self.catalog, filter, open);
        let ticks = self.caches.keyword_ticks(self.catalog, self.selection);
        (Arc::new(flat.0.clone()), rows, Arc::new(ticks.0.clone()))
    }

    fn shown_under(&self, ui: &egui::Ui, rect: egui::Rect, pointer: Option<egui::Pos2>) -> bool {
        crate::docking::drop_target(ui, rect, pointer)
    }

    fn photo_drop(&self, path: &str) -> lightcraft_workspace_api::keyword_list::PhotoDrop {
        keyword_runtime::photo_drop(self.catalog, self.dragging_photos.as_deref().unwrap_or(&[]), path)
    }
}

fn run_keyword_command(app: &mut LightcraftApp, action: Action) -> Result<bool, String> {
    let scope = keyword_runtime::Scope::of(app.runtime().session());
    match keyword_runtime::command(app.runtime().session(), &scope, &action)? {
        Some((id, params)) => {
            app.run(id, params)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

fn show_photos(app: &mut LightcraftApp, path: &str, ctx: &egui::Context) {
    super::left::browse_all_photos(app, true);
    let action = Action::ShowPhotos(path.to_string());
    match run_keyword_command(app, action) {
        Ok(_) => {}
        Err(e) => app.toast(ctx, e),
    }
}

fn drop_keyword(app: &mut LightcraftApp, ctx: &egui::Context, keyword: &str, target: &DropTarget) {
    app.ui.dragging_keyword = None;
    let picks = keyword_view::list_picks(ctx);
    if picks.len() >= 2 && picks.iter().any(|known| same(known, keyword)) {
        let parent = match target {
            DropTarget::TopLevel => serde_json::Value::Null,
            DropTarget::Keyword(path) => serde_json::json!(path),
        };
        let keywords: Vec<String> = picks.into_iter().collect();
        match app.run("keyword.move", serde_json::json!({ "keywords": keywords, "parent": parent })) {
            Ok(_) => {}
            Err(e) => app.toast(ctx, e),
        }
        return;
    }
    let scope = keyword_runtime::Scope::of(app.runtime().session());
    match keyword_runtime::drop_keyword(app.runtime().session(), &scope, keyword, target) {
        Ok(keyword_runtime::DropOutcome::Ignore | keyword_runtime::DropOutcome::Refused) => {}
        Ok(keyword_runtime::DropOutcome::Move { keyword, to, command, .. }) => match app.run(command.0, command.1) {
            Ok(_) => follow(app, &keyword, &to),
            Err(e) => app.toast(ctx, e),
        },
        Ok(keyword_runtime::DropOutcome::Merge { keyword, parent, .. }) => {
            app.ui.dialog = Some(Dialog::MoveKeyword { keyword, parent });
        }
        Err(e) => app.toast(ctx, e),
    }
}

fn apply_menu(app: &mut LightcraftApp, ctx: &egui::Context, action: MenuAction) {
    match action {
        MenuAction::CreateInside(path) => {
            let mut d = create_dialog(app);
            if let Dialog::KeywordTag { parent, inside, .. } = &mut d {
                *parent = Some(path);
                *inside = true;
            }
            app.ui.dialog = Some(d);
        }
        MenuAction::Edit(path) => app.ui.dialog = Some(edit_dialog(app, &path)),
        MenuAction::Delete(path) => {
            let picks = keyword_view::list_picks(ctx);
            if picks.len() >= 2 {
                let keywords: Vec<String> = picks.into_iter().collect();
                if let Err(e) = app.run("keyword.delete", serde_json::json!({ "keywords": keywords })) {
                    app.toast(ctx, e);
                }
            } else {
                app.ui.dialog = Some(delete_dialog(app, &path));
            }
        }
        MenuAction::ShowPhotos(path) => show_photos(app, &path, ctx),
        other => {
            if let Err(e) = run_keyword_command(app, Action::Menu(other)) {
                app.toast(ctx, e);
            }
        }
    }
}

/// Drop the Keyword List's temp picks once when the library or sidebar generation changes.
fn sync_library_picks(app: &LightcraftApp, ctx: &egui::Context) {
    let key = egui::Id::unique("keyword-list-library");
    let library_key = (app.runtime().library_generation(), app.ui.sidebar_epoch);
    if ctx.data(|d| d.get_temp::<(u64, u64)>(key)) != Some(library_key) {
        keyword_view::clear_picks(ctx);
        ctx.data_mut(|d| d.insert_temp(key, library_key));
    }
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    sync_library_picks(app, ui.ctx());
    let text = words(ui.ctx());
    let default_parent = app.runtime().session().catalog.default_keyword_parent();
    let shortcuts = app.runtime().session().catalog.keyword_shortcut();
    let selection = app.runtime().session().selected();
    let dragging_photos = app.ui.dragging_photos.clone();
    let output = {
        let (runtime, caches, ui_state) = app.split_runtime_caches_ui();
        let mut host = HostAdapter { caches, catalog: &runtime.session().catalog, selection: &selection, dragging_photos };
        let model = keyword_view::Model {
            open: &ui_state.keyword_list_open,
            selected: ui_state.keyword_list_selected.as_deref(),
            dragging_keyword: ui_state.dragging_keyword.as_deref(),
            dragging_photos: ui_state.dragging_photos.as_deref(),
            reveal: ui_state.keyword_list_reveal.as_deref(),
            has_selection: !selection.is_empty(),
            default_parent: default_parent.as_deref(),
            shortcuts: &shortcuts,
            folded: ui_state.section_folded("keywordList"),
        };
        keyword_view::panel_view(ui, &model, &mut host, &text)
    };
    let ctx = ui.ctx().clone();
    for action in output.actions {
        match action {
            Action::TogglePanel => app.ui.toggle_folded("keywordList"),
            Action::ToggleOpen { path, open } => {
                let key = path.to_lowercase();
                if open {
                    if !app.ui.keyword_list_open.iter().any(|known| same(known, &key)) {
                        app.ui.keyword_list_open.push(key);
                    }
                } else {
                    app.ui.keyword_list_open.retain(|known| !same(known, &key));
                }
            }
            Action::Select(path) => app.ui.keyword_list_selected = Some(path),
            Action::StartKeywordDrag(path) => app.ui.dragging_keyword = Some(path),
            Action::CancelKeywordDrag(path) => {
                if app.ui.dragging_keyword.as_deref().is_some_and(|known| same(known, &path)) {
                    app.ui.dragging_keyword = None;
                }
            }
            Action::DropKeyword { keyword, target } => drop_keyword(app, &ctx, &keyword, &target),
            Action::DropPhotos { ids, path } => {
                app.ui.dragging_photos = None;
                let n = keyword_runtime::photo_drop(&app.runtime().session().catalog, &ids, &path).lacking;
                if n > 0 {
                    match run_keyword_command(app, Action::DropPhotos { ids, path: path.clone() }) {
                        Ok(true) => {
                            let keyword = hover_path(&path);
                            app.toast(
                                &ctx,
                                crate::i18n::tr_format!("Added “{keyword}” to {n} photo{}", if n == 1 { "" } else { "s" }, keyword = keyword, n = n),
                            );
                        }
                        Ok(false) => {}
                        Err(e) => app.toast(&ctx, e),
                    }
                }
            }
            Action::EndPhotoDrag => app.ui.dragging_photos = None,
            Action::Check { path, remove } => {
                let _ = run_keyword_command(app, Action::Check { path, remove });
            }
            Action::ShowPhotos(path) => show_photos(app, &path, &ctx),
            Action::Menu(action) => apply_menu(app, &ctx, action),
            Action::Edit(path) => app.ui.dialog = Some(edit_dialog(app, &path)),
            Action::CreateKeyword => app.ui.dialog = Some(create_dialog(app)),
            Action::DeleteKeyword(path) => {
                let picks = keyword_view::list_picks(&ctx);
                if picks.len() >= 2 {
                    let keywords: Vec<String> = picks.into_iter().collect();
                    if let Err(e) = app.run("keyword.delete", serde_json::json!({ "keywords": keywords })) {
                        app.toast(&ctx, e);
                    }
                } else {
                    app.ui.dialog = Some(delete_dialog(app, &path));
                }
            }
            Action::RevealTaken(path) => {
                if app.ui.keyword_list_reveal.as_deref() == Some(path.as_str()) {
                    app.ui.keyword_list_reveal = None;
                }
            }
        }
    }
}

/// Create Keyword Tag: inside the keyword picked in the list, else the default parent.
pub(crate) fn create_dialog(app: &LightcraftApp) -> Dialog {
    let picked = app.ui.keyword_list_selected.clone().filter(|k| app.runtime().session().catalog.has_keyword(k));
    create_dialog_inside(app, picked)
}

/// Create Keyword Tag for a keyword inside `parent`, else inside the default parent.
pub(crate) fn create_dialog_inside(app: &LightcraftApp, parent: Option<String>) -> Dialog {
    let parent = parent.or_else(|| app.runtime().session().catalog.default_keyword_parent());
    let d = KeywordInfo::default();
    Dialog::KeywordTag {
        editing: None,
        name: String::new(),
        inside: parent.is_some(),
        parent,
        synonyms: String::new(),
        include_on_export: d.include_on_export,
        export_containing: d.export_containing,
        export_synonyms: d.export_synonyms,
        person: d.person,
        add_to_selected: false,
        reveal: false,
    }
}

/// Edit Keyword Tag for `path`, showing its name and attributes.
pub(crate) fn edit_dialog(app: &LightcraftApp, path: &str) -> Dialog {
    let path = app.runtime().session().catalog.keyword_path(path).unwrap_or_else(|| path.to_string());
    let info = app.runtime().session().catalog.keyword_info(&path).cloned().unwrap_or_default();
    Dialog::KeywordTag {
        name: path.rsplit('|').next().unwrap_or(&path).to_string(),
        editing: Some(path),
        parent: None,
        inside: false,
        synonyms: info.synonyms.join(", "),
        include_on_export: info.include_on_export,
        export_containing: info.export_containing,
        export_synonyms: info.export_synonyms,
        person: info.person,
        add_to_selected: false,
        reveal: false,
    }
}

/// Delete Keyword, saying how many photos have it.
pub(crate) fn delete_dialog(app: &LightcraftApp, path: &str) -> Dialog {
    let keyword = app.runtime().session().catalog.keyword_path(path).unwrap_or_else(|| path.to_string());
    let count = keyword_runtime::photo_count(app.runtime().session(), &keyword);
    Dialog::DeleteKeyword { keyword, count }
}

/// The labels the Keyword List and its dialogs pass to `tr` through variables.
#[cfg(test)]
pub(crate) const VARIABLE_LABELS: &[&str] = &[
    "Include on Export",
    "Export Containing Keywords",
    "Export Synonyms",
    "Person",
    "Merge Keywords",
    "No keywords yet",
    "No keywords match",
    "Add to Selected Photos",
    "Remove from Selected Photos",
    "Keywords",
    "& Containing",
    "Will Export",
    "No keywords are exported",
    "Add to All Selected Photos",
    "Set name",
    "Edit Set…",
    "Edit Keyword Set",
    "A keyword set needs a name",
    "Recent Keywords",
    "Save as a new set",
    "Import Keywords…",
    "Export Keywords…",
];

#[cfg(test)]
mod tests {
    use lightcraft_catalog::{Op, Photo, Source};

    use super::*;

    #[test]
    fn a_keyword_path_with_line_breaks_is_read_and_hovered_on_one_line() {
        let path = "Wedding|Bride\r\nGroom\u{2028}Guests\u{2029}Cake";
        let breaks = |s: &str| s.contains(['\r', '\n', '\u{2028}', '\u{2029}']);
        assert!(!breaks(&spoken_path(path)), "{:?}", spoken_path(path));
        assert!(!breaks(&hover_path(path)), "{:?}", hover_path(path));
        assert!(hover_path(path).starts_with("Wedding › Bride"), "{:?}", hover_path(path));
    }

    #[test]
    fn a_dragged_keyword_and_the_keywords_inside_one_are_named_on_one_line() {
        let breaks = |s: &str| s.contains(['\r', '\n', '\u{2028}', '\u{2029}']);
        assert_eq!(drag_leaf("Wedding|Bride\nGroom"), "Bride Groom");
        let inside = inside_said(&["Rome\r\nCentre".to_string(), "Venice\u{2029}Lido".to_string()]).unwrap();
        assert!(!breaks(&inside), "{inside:?}");
        assert!(inside.contains("Rome Centre") && inside.contains("Venice Lido"), "{inside:?}");
    }

    #[test]
    fn the_put_inside_box_names_its_parent_on_one_line() {
        let label = put_inside_label("Wedding|Bride\r\nGroom\u{2028}Guests");
        assert!(!label.contains(['\r', '\n', '\u{2028}', '\u{2029}']), "{label:?}");
        assert!(label.contains("Wedding › Bride Groom"), "{label:?}");
    }

    fn library(keywords: &[&[&str]]) -> (Catalog, Vec<PhotoId>) {
        let mut c = Catalog::new();
        let mut ids = Vec::new();
        for k in keywords {
            let id = c.alloc_photo_id();
            let mut p = Photo::new(id, Source::Demo { scene: 1 }, "a.jpg", "JPEG", 3, 2, "2026-01-01");
            p.meta.keywords = k.iter().map(|s| s.to_string()).collect();
            c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
            ids.push(id);
        }
        (c, ids)
    }

    fn rows<'a>(flat: &'a Flat, filter: &str, open: &[&str]) -> Vec<Row<'a>> {
        let open: Vec<String> = open.iter().map(|o| o.to_string()).collect();
        flat.rows(filter, &open).into_iter().filter_map(|s| flat.row(s)).collect()
    }

    fn shown(rows: &[Row]) -> Vec<(String, usize, usize)> {
        rows.iter().map(|r| (r.path.to_string(), r.depth, r.count)).collect()
    }

    #[test]
    fn the_list_shows_the_levels_that_are_open() {
        let (c, _) = library(&[&["travel|Italy|Rome", "beach"], &["travel|Spain"]]);
        let tree = Flat::of(&c.keyword_tree());
        let closed = rows(&tree, "", &[]);
        assert_eq!(shown(&closed), [("beach".to_string(), 0, 1), ("travel".to_string(), 0, 2)]);
        assert!(closed[1].has_children && !closed[1].open && !closed[0].has_children);
        let open = rows(&tree, "", &["TRAVEL"]);
        assert_eq!(
            shown(&open),
            [("beach".to_string(), 0, 1), ("travel".to_string(), 0, 2), ("travel|Italy".to_string(), 1, 1), ("travel|Spain".to_string(), 1, 1)]
        );
    }

    #[test]
    fn filtering_shows_the_matches_with_their_parents() {
        let (c, _) = library(&[&["travel|Italy|Rome", "travel|Spain|Ronda", "beach"]]);
        let tree = Flat::of(&c.keyword_tree());
        let found = rows(&tree, "RO", &[]);
        assert_eq!(
            found.iter().map(|r| r.path).collect::<Vec<_>>(),
            ["travel", "travel|Italy", "travel|Italy|Rome", "travel|Spain", "travel|Spain|Ronda"]
        );
        assert!(found.iter().filter(|r| r.has_children).all(|r| r.open));
        assert_eq!(rows(&tree, "italy", &[]).iter().map(|r| r.path).collect::<Vec<_>>(), ["travel", "travel|Italy"]);
        assert!(rows(&tree, "lisbon", &[]).is_empty());
    }

    #[test]
    fn a_new_tree_keeps_the_layout_while_the_keywords_stay_the_same() {
        let (mut c, _) = library(&[&["travel|Italy", "beach"]]);
        let first = Flat::of(&c.keyword_tree());
        let id = c.alloc_photo_id();
        let mut p = Photo::new(id, Source::Demo { scene: 1 }, "b.jpg", "JPEG", 3, 2, "2026-01-01");
        p.meta.keywords = vec!["travel|Italy".into()];
        c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
        let second = Flat::after(Some(&first), &c.keyword_tree());
        assert!(second.same_layout(&first));
        let travel = |f: &Flat| rows(f, "", &["travel"]).iter().find(|r| r.path == "travel|Italy").map(|r| r.count);
        assert!(travel(&second) > travel(&first), "the counts are the new tree's: {:?} then {:?}", travel(&first), travel(&second));
        let id = c.alloc_photo_id();
        let mut p = Photo::new(id, Source::Demo { scene: 1 }, "c.jpg", "JPEG", 3, 2, "2026-01-01");
        p.meta.keywords = vec!["travel|Spain".into()];
        c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
        let third = Flat::after(Some(&second), &c.keyword_tree());
        assert!(!third.same_layout(&second));
        assert!(rows(&third, "", &["travel"]).iter().any(|r| r.path == "travel|Spain"));
    }

    #[test]
    fn the_tick_box_says_how_many_selected_photos_have_the_keyword() {
        let (c, ids) = library(&[&["Travel|Italy"], &["travel|italy", "beach"], &["travel|spain"]]);
        assert_eq!(Ticks::of(&c, &ids[..2]).tick("travel|Italy"), Tick::All, "whatever the case");
        let all = Ticks::of(&c, &ids);
        assert_eq!(all.tick("travel|Italy"), Tick::Some);
        assert_eq!(all.tick("travel"), Tick::No, "a keyword below doesn't tick its parent");
        assert_eq!(Ticks::of(&c, &[]).tick("beach"), Tick::No);
        assert_eq!(Ticks::of(&c, &ids[2..]).tick("beach"), Tick::No);
        let (c, ids) = library(&[&["Ärzte", "ÄRZTE"], &[]]);
        assert_eq!(Ticks::of(&c, &ids).tick("ärzte"), Tick::Some);
    }

    #[test]
    fn a_keyword_names_the_applied_keywords_inside_it() {
        let (c, ids) = library(&[&["Travel|Italy|Rome", "beach"], &["travel|italy|venice", "travel|Spain"], &["travel|italy|ROME"]]);
        let all = Ticks::of(&c, &ids);
        assert_eq!(all.inside("travel"), ["Italy|Rome", "Italy|venice", "Spain"].map(|k| k.rsplit('|').next().unwrap()));
        assert_eq!(all.inside("Travel|Italy"), ["Rome", "venice"]);
        assert_eq!(all.inside("travel|italy|rome"), [] as [&str; 0], "nothing is inside the applied keyword itself");
        assert_eq!(all.inside("travel|spain"), [] as [&str; 0]);
        assert_eq!(all.inside("beach"), [] as [&str; 0]);
        assert_eq!(all.inside("weddings"), [] as [&str; 0], "a keyword no photo has anything of");
        assert_eq!(Ticks::of(&c, &ids[2..]).inside("travel"), ["ROME"]);
        assert_eq!(Ticks::of(&c, &[]).inside("travel"), [] as [&str; 0]);
        let (c, ids) = library(&[&["travel", "travel|Italy"]]);
        let t = Ticks::of(&c, &ids);
        assert_eq!((t.tick("travel"), t.inside("travel")), (Tick::All, &["Italy".to_string()][..]));
        let (c, ids) = library(&[&["travelling|Rome"]]);
        assert_eq!(Ticks::of(&c, &ids).inside("travel"), [] as [&str; 0]);
    }

    fn headless_keyword_list() -> crate::headless::Headless {
        let app = crate::LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services { png: None, ..Default::default() });
        let mut h = crate::headless::Headless::new(app, [1400.0, 1000.0], 1.0);
        let ask = |h: &mut crate::headless::Headless, method: &str, params: serde_json::Value| {
            let answer = h.request(method, params.clone(), std::time::Duration::from_secs(20));
            assert_eq!(answer["ok"], true, "{method} {params}: {answer}");
            h.settle(std::time::Duration::from_secs(120));
        };
        ask(&mut h, "ui.set", serde_json::json!({"view": "photoGrid", "right": "keywords"}));
        h
    }

    #[test]
    fn sidebar_keyword_list_cmd_and_shift_clicks_multiselect_without_replacing_the_single_pick() {
        let mut h = headless_keyword_list();
        let ask = |h: &mut crate::headless::Headless, method: &str, params: serde_json::Value| {
            let answer = h.request(method, params.clone(), std::time::Duration::from_secs(20));
            assert_eq!(answer["ok"], true, "{method} {params}: {answer}");
            h.settle(std::time::Duration::from_secs(120));
        };
        for name in ["Seam boundary A", "Seam boundary B", "Seam boundary C"] {
            ask(&mut h, "engine.execute", serde_json::json!({"command": "keyword.create", "params": {"name": name}}));
        }
        ask(&mut h, "engine.execute", serde_json::json!({"command": "library.select", "params": {"ids": []}}));
        ask(&mut h, "ui.clickWidget", serde_json::json!({"id": "field:keywordFilter"}));
        ask(&mut h, "ui.text", serde_json::json!({"text": "Seam boundary"}));

        ask(&mut h, "ui.clickWidget", serde_json::json!({"id": "keywordRow:Seam boundary A"}));
        assert_eq!(h.app.ui.keyword_list_selected.as_deref(), Some("Seam boundary A"));
        ask(&mut h, "ui.clickWidget", serde_json::json!({"id": "keywordRow:Seam boundary C", "cmd": true}));
        assert_eq!(
            keyword_view::list_picks(&h.view.ctx),
            std::collections::BTreeSet::from(["Seam boundary A".to_string(), "Seam boundary C".to_string()]),
            "Cmd-click keeps both picks after the panel pass finishes"
        );
        assert_eq!(h.app.ui.keyword_list_selected.as_deref(), Some("Seam boundary A"), "a Cmd-click is not a single Select");
        ask(&mut h, "ui.clickWidget", serde_json::json!({"id": "keywordRow:Seam boundary B", "shift": true}));
        assert_eq!(
            keyword_view::list_picks(&h.view.ctx),
            std::collections::BTreeSet::from(["Seam boundary B".to_string(), "Seam boundary C".to_string()]),
            "Shift-click selects the visible range from the last anchor"
        );
        assert_eq!(h.app.ui.keyword_list_selected.as_deref(), Some("Seam boundary A"), "a Shift-click is not a single Select");
    }

    #[test]
    fn sidebar_keyword_list_picks_and_sidebar_selection_clear_when_another_library_opens() {
        let dir = std::env::temp_dir().join(format!("lc-ui-sidebar-switch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut session = lightcraft_engine::Session::new().with_fs();
        session.open_library(dir.join("first"), false).unwrap();
        let app = crate::LightcraftApp::new(session, crate::Services { png: None, ..Default::default() });
        let mut h = crate::headless::Headless::new(app, [1400.0, 1000.0], 1.0);
        let ask = |h: &mut crate::headless::Headless, method: &str, params: serde_json::Value| {
            let answer = h.request(method, params.clone(), std::time::Duration::from_secs(20));
            assert_eq!(answer["ok"], true, "{method} {params}: {answer}");
            h.settle(std::time::Duration::from_secs(120));
        };
        ask(&mut h, "ui.set", serde_json::json!({"view": "photoGrid", "right": "keywords"}));
        ask(&mut h, "engine.execute", serde_json::json!({"command": "keyword.create", "params": {"name": "Weddings"}}));
        ask(&mut h, "ui.clickWidget", serde_json::json!({"id": "keywordRow:Weddings"}));
        assert!(!keyword_view::list_picks(&h.view.ctx).is_empty(), "the click picked a keyword");
        h.app.ui.selected_albums.insert(1);
        h.app.ui.album_selection_anchor = Some(1);
        h.app.ui.selected_keywords.insert("Weddings".into());
        h.app.ui.keyword_selection_anchor = Some("Weddings".into());
        h.app.ui.selected_folders.insert("/pics".into());
        h.app.ui.folder_selection_anchor = Some("/pics".into());

        let r = h.app.run("app.openLibrary", serde_json::json!({"path": dir.join("second").to_string_lossy()}));
        assert!(r.is_ok(), "{r:?}");
        h.settle(std::time::Duration::from_secs(120));
        assert!(keyword_view::list_picks(&h.view.ctx).is_empty(), "temp Keyword List picks are dropped on library switch");
        assert!(h.app.ui.selected_albums.is_empty() && h.app.ui.album_selection_anchor.is_none());
        assert!(h.app.ui.selected_keywords.is_empty() && h.app.ui.keyword_selection_anchor.is_none());
        assert!(h.app.ui.selected_folders.is_empty() && h.app.ui.folder_selection_anchor.is_none());
        assert_eq!(h.app.ui.keyword_list_selected, None);
        drop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod focus_tests;

#[cfg(test)]
mod clip_tests;
