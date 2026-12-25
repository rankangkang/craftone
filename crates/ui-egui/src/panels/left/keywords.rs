//! Host adapter for the migrated sidebar Keywords tree.
use lightcraft_workspace_api::sidebar::KeywordEvent;
use lightcraft_workspace_runtime::sidebar as runtime;
use lightcraft_workspace_ui::sidebar::keywords::keyword_tree_picked;
use serde_json::json;

use super::albums::refuse_photos;
use super::rows::{apply_click, prune_selection, select_context, select_plain, words};
use super::{KeywordNode, LightcraftApp};

#[cfg(test)]
use lightcraft_workspace_api::sidebar::keyword_tip;

/// The sidebar Keywords tree, with photo counts (`a|b|c` keywords nest).
pub(super) fn keyword_rows(app: &mut LightcraftApp, ui: &mut egui::Ui, nodes: &[KeywordNode]) {
    let snapshot = runtime::keywords(app.runtime().session(), runtime::keyword_nodes(nodes));
    prune_selection(&mut app.ui.selected_keywords, &mut app.ui.keyword_selection_anchor, |path| snapshot.find(path).is_some());
    let labels = words(ui.ctx());
    let out = keyword_tree_picked(ui, &snapshot, app.ui.show_counts, app.runtime().active_photo_id().is_some(), &labels, &app.ui.selected_keywords);
    if let Some((path, mods, visible)) = out.pick {
        let seed = snapshot.selected.clone().or(app.ui.keyword_selection_anchor.clone());
        apply_click(&mut app.ui.selected_keywords, &mut app.ui.keyword_selection_anchor, &visible, path, mods, seed);
    }
    if let Some(path) = out.menu_path {
        select_context(&mut app.ui.selected_keywords, &mut app.ui.keyword_selection_anchor, path);
    }
    if let Some(keywords) = out.delete_many
        && let Err(e) = app.run("keyword.delete", json!({ "keywords": keywords }))
    {
        app.toast(ui.ctx(), e);
    }
    for event in &out.events {
        match event {
            KeywordEvent::Activate { path, .. } => {
                select_plain(&mut app.ui.selected_keywords, &mut app.ui.keyword_selection_anchor, path.clone());
                if let Ok(commands) = runtime::keyword_commands(app.runtime().session(), &snapshot, path) {
                    for (command, params) in commands {
                        let _ = app.run(command, params);
                    }
                }
            }
            KeywordEvent::Menu(action) => match runtime::keyword_menu(app.runtime().session(), &snapshot, action) {
                Ok(runtime::KeywordPlan::Commands(commands)) => {
                    for (command, params) in commands {
                        let _ = app.run(command, params);
                    }
                }
                Ok(runtime::KeywordPlan::Rename { from, to }) => {
                    app.ui.dialog = Some(crate::state::Dialog::RenameKeyword { from, to });
                }
                Ok(runtime::KeywordPlan::Merge { from, into }) => {
                    app.ui.dialog = Some(crate::state::Dialog::MergeKeywords { from, into });
                }
                Err(_) => {}
            },
        }
    }
    for row in &out.side.shown {
        refuse_photos(
            app,
            ui,
            row.rect,
            crate::i18n::tr("Add keywords in the Keyword List"),
            crate::i18n::tr("Give photos a keyword in the Keyword List (Window → Keywords, K): drop them on it there"),
        );
    }
}

#[cfg(test)]
mod tests {
    /// A sidebar keyword's hover text is on one line, as its name is painted (CodeRabbit on #2922).
    #[test]
    fn a_keyword_path_with_line_breaks_is_hovered_on_one_line() {
        let path = "Wedding|Bride\r\nGroom\u{2028}Guests\u{2029}Cake";
        for children in [false, true] {
            let tip = super::keyword_tip(path, children);
            assert!(!tip.contains(['\r', '\n', '\u{2028}', '\u{2029}']), "{tip:?}");
        }
    }

    #[test]
    fn sidebar_batch_keyword_delete_and_move_are_one_undo_step() {
        use lightcraft_catalog::{Photo, PhotoId, Source};
        use lightcraft_engine::Session;
        use serde_json::json;

        let mut session = Session::new();
        let id = session.catalog.alloc_photo_id();
        let photo = Photo::new(id, Source::Demo { scene: 1 }, "p.jpg", "JPEG", 8, 6, "2026-01-01T00:00:00");
        session.catalog.apply(lightcraft_catalog::Op::AddPhoto { photo: Box::new(photo) }).unwrap();
        session.selection.ids = vec![PhotoId(id.0)];
        session.execute("photo.setMeta", &json!({ "ids": [id.0], "addKeywords": ["Places", "People", "Travel"] })).unwrap();
        session.execute("keyword.delete", &json!({ "keywords": ["Places", "People"] })).unwrap();
        let left = session.catalog.photo(id).unwrap().meta.keywords.clone();
        assert!(left.iter().any(|k| k.eq_ignore_ascii_case("Travel")));
        assert!(!left.iter().any(|k| k.eq_ignore_ascii_case("Places")));
        session.execute("edit.undo", &json!({})).unwrap();
        session.execute("keyword.move", &json!({ "keywords": ["Places", "People"], "parent": "Travel" })).unwrap();
        session.execute("edit.undo", &json!({})).unwrap();
    }
}
