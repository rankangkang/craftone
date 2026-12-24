//! Host adapter for the migrated sidebar Keywords tree.
use lightcraft_workspace_api::sidebar::KeywordEvent;
use lightcraft_workspace_runtime::sidebar as runtime;
use lightcraft_workspace_ui::sidebar::keywords::keyword_tree;

use super::albums::refuse_photos;
use super::rows::words;
use super::{KeywordNode, LightcraftApp};

#[cfg(test)]
use lightcraft_workspace_api::sidebar::keyword_tip;

/// The sidebar Keywords tree, with photo counts (`a|b|c` keywords nest).
pub(super) fn keyword_rows(app: &mut LightcraftApp, ui: &mut egui::Ui, nodes: &[KeywordNode]) {
    let snapshot = runtime::keywords(app.runtime().session(), runtime::keyword_nodes(nodes));
    let labels = words(ui.ctx());
    let out = keyword_tree(ui, &snapshot, app.ui.show_counts, app.runtime().active_photo_id().is_some(), &labels);
    for event in &out.events {
        match event {
            KeywordEvent::Activate { path, .. } => {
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
}
