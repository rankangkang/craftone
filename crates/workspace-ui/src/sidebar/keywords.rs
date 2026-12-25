//! Sidebar Keywords tree: flattened rows, open/fold state and context menu.
use std::collections::{BTreeSet, HashMap};

use egui::pos2;
use lightcraft_workspace_api::sidebar::albums::{ClickKind, ClickMods};
use lightcraft_workspace_api::{
    keywords::same,
    sidebar::{KeywordEvent, KeywordMenuAction, KeywordNode, KeywordSnapshot, MAX_DEPTH, Said, SideEvent, SideRow, SideSpec, keyword_tip},
};

use crate::labels::Labels;

use super::rows::{MenuAt, SideOutput, click_mods, entry, host_menu, rule, set_tree_open_with, side_list_picked, tree_inside, tree_open};

pub const KEYS: &[&str] = &[
    "Keywords",
    "Keyword",
    "Add to Selected Photos",
    "Remove from Selected Photos",
    "Rename Keyword…",
    "Merge into…",
    "Delete Keyword",
    "Delete {n} Keywords…",
];

/// What one sidebar Keywords pass emitted.
#[derive(Default)]
pub struct KeywordOutput {
    pub side: SideOutput,
    pub events: Vec<KeywordEvent>,
    /// Cmd/Ctrl-click or Shift-click on a row.
    pub pick: Option<(String, ClickMods, Vec<String>)>,
    /// A right-click on a row, before the menu runs.
    pub menu_path: Option<String>,
    /// Batch delete of the current multi-selection.
    pub delete_many: Option<Vec<String>>,
}

fn row_id(path: &str) -> String {
    format!("keyword:{path}")
}

fn open_key(path: &str) -> egui::Id {
    egui::Id::unique(("kw-open", path.to_lowercase()))
}

fn flatten(ui: &egui::Ui, nodes: &[KeywordNode], depth: usize, rows: &mut Vec<SideRow>, paths: &mut HashMap<String, String>, above: Option<Said>) {
    for node in nodes {
        let id = row_id(&node.path);
        let has_children = !node.children.is_empty();
        let open = has_children && tree_open(ui, open_key(&node.path), false, above);
        let inside = if has_children { tree_inside(ui, open_key(&node.path), above) } else { None };
        let tip = keyword_tip(&node.path, has_children);
        let mut row = SideRow::new(id.clone(), "pin", node.name.clone()).count(Some(node.count)).depth(depth).tip(tip);
        if has_children {
            row = row.group(open, format!("keywordToggle:{}", node.path));
        }
        paths.insert(id, node.path.clone());
        rows.push(row);
        if open && depth < MAX_DEPTH {
            flatten(ui, &node.children, depth + 1, rows, paths, inside);
        }
    }
}

/// Draw the sidebar Keywords tree and return its row events and context-menu choices.
pub fn keyword_tree(ui: &mut egui::Ui, snapshot: &KeywordSnapshot, show_counts: bool, has_selection: bool, labels: &Labels) -> KeywordOutput {
    keyword_tree_picked(ui, snapshot, show_counts, has_selection, labels, &BTreeSet::new())
}

/// [`keyword_tree`] with the current multi-selection highlighted.
pub fn keyword_tree_picked(
    ui: &mut egui::Ui,
    snapshot: &KeywordSnapshot,
    show_counts: bool,
    has_selection: bool,
    labels: &Labels,
    picked: &BTreeSet<String>,
) -> KeywordOutput {
    let chosen = snapshot.selected.as_deref();
    let mut rows = Vec::new();
    let mut paths = HashMap::new();
    flatten(ui, &snapshot.nodes, 0, &mut rows, &mut paths, None);
    let selected =
        rows.iter().find(|row| paths.get(&row.key).zip(chosen).is_some_and(|(path, chosen)| same(path, chosen))).map(|row| row.key.clone());
    let extra: Vec<String> = rows
        .iter()
        .filter(|row| paths.get(&row.key).is_some_and(|path| picked.iter().any(|known| same(known, path))))
        .map(|row| row.key.clone())
        .collect();
    let visible: Vec<String> = rows.iter().filter_map(|row| paths.get(&row.key).cloned()).collect();
    let spec = SideSpec::new("keywords", labels.text("Keywords"), show_counts).selected(selected.as_deref());
    let out = side_list_picked(ui, spec, rows, labels, &extra);
    let mods = click_mods(ui);
    let mut events = Vec::new();
    let mut request = None;
    let mut pick = None;
    let mut menu_path = None;
    for event in &out.events {
        match event {
            SideEvent::Open { key, open } => {
                if let Some(path) = paths.get(key) {
                    let all = ui.input(|i| i.modifiers.alt);
                    set_tree_open_with(ui, open_key(path), *open, all);
                }
            }
            SideEvent::Activate(key) => {
                if let Some(path) = paths.get(key) {
                    if mods.kind() != ClickKind::Plain {
                        pick = Some((path.clone(), mods, visible.clone()));
                    } else {
                        events.push(KeywordEvent::Activate { path: path.clone(), selected: selected.as_deref() == Some(key.as_str()) });
                    }
                }
            }
            SideEvent::Menu { key, at } => {
                request = Some((key.clone(), MenuAt::Point(pos2(at[0], at[1]))));
                menu_path = paths.get(key).cloned();
            }
        }
    }
    let mut delete_many = None;
    host_menu(ui, "keywords", labels.text("Keyword"), out.response.as_ref(), request, |ui, key| {
        let Some(path) = paths.get(key) else { return };
        if picked.len() >= 2 && picked.iter().any(|known| same(known, path)) {
            let ids: Vec<String> = picked.iter().cloned().collect();
            if keyword_batch_menu(ui, ids.len(), labels) {
                delete_many = Some(ids);
            }
        } else if let Some(action) = keyword_menu(ui, path, has_selection, labels) {
            events.push(KeywordEvent::Menu(action));
        }
    });
    KeywordOutput { side: out, events, pick, menu_path, delete_many }
}

/// A keyword's context menu: give or take the keyword on the selected photos, and rename, merge
/// or delete it across the library.
pub fn keyword_menu(ui: &mut egui::Ui, path: &str, has_selection: bool, labels: &Labels) -> Option<KeywordMenuAction> {
    let mut action = None;
    if entry("keyword", labels.text("Add to Selected Photos")).enabled(has_selection).show(ui) {
        action = Some(KeywordMenuAction::AddToSelected(path.to_owned()));
    }
    if entry("keyword", labels.text("Remove from Selected Photos")).enabled(has_selection).show(ui) {
        action = Some(KeywordMenuAction::RemoveFromSelected(path.to_owned()));
    }
    rule(ui);
    if entry("keyword", labels.text("Rename Keyword…")).show(ui) {
        action = Some(KeywordMenuAction::Rename(path.to_owned()));
    }
    if entry("keyword", labels.text("Merge into…")).show(ui) {
        action = Some(KeywordMenuAction::Merge(path.to_owned()));
    }
    if entry("keyword", labels.text("Delete Keyword")).show(ui) {
        action = Some(KeywordMenuAction::Delete(path.to_owned()));
    }
    action
}

/// Batch Keywords menu: delete every selected keyword.
pub fn keyword_batch_menu(ui: &mut egui::Ui, n: usize, labels: &Labels) -> bool {
    let delete = labels.format("Delete {n} Keywords…", &[("n", n.to_string())]);
    entry("keyword", &delete).show(ui)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_keyword_delete_label_counts_the_selection() {
        let labels = Labels::default();
        assert_eq!(labels.format("Delete {n} Keywords…", &[("n", "4".into())]), "Delete 4 Keywords…");
    }
}
