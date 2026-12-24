//! Sidebar Keywords tree: flattened rows, open/fold state and context menu.
use std::collections::HashMap;

use egui::pos2;
use lightcraft_workspace_api::{
    keywords::same,
    sidebar::{KeywordEvent, KeywordMenuAction, KeywordNode, KeywordSnapshot, MAX_DEPTH, Said, SideEvent, SideRow, SideSpec, keyword_tip},
};

use crate::labels::Labels;

use super::rows::{MenuAt, SideOutput, entry, host_menu, rule, set_tree_open_with, side_list, tree_inside, tree_open};

pub const KEYS: &[&str] =
    &["Keywords", "Keyword", "Add to Selected Photos", "Remove from Selected Photos", "Rename Keyword…", "Merge into…", "Delete Keyword"];

/// What one sidebar Keywords pass emitted.
#[derive(Default)]
pub struct KeywordOutput {
    pub side: SideOutput,
    pub events: Vec<KeywordEvent>,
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
    let chosen = snapshot.selected.as_deref();
    let mut rows = Vec::new();
    let mut paths = HashMap::new();
    flatten(ui, &snapshot.nodes, 0, &mut rows, &mut paths, None);
    let selected =
        rows.iter().find(|row| paths.get(&row.key).zip(chosen).is_some_and(|(path, chosen)| same(path, chosen))).map(|row| row.key.clone());
    let spec = SideSpec::new("keywords", labels.text("Keywords"), show_counts).selected(selected.as_deref());
    let out = side_list(ui, spec, rows, labels);
    let mut events = Vec::new();
    let mut request = None;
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
                    events.push(KeywordEvent::Activate { path: path.clone(), selected: selected.as_deref() == Some(key.as_str()) });
                }
            }
            SideEvent::Menu { key, at } => request = Some((key.clone(), MenuAt::Point(pos2(at[0], at[1])))),
        }
    }
    host_menu(ui, "keywords", labels.text("Keyword"), out.response.as_ref(), request, |ui, key| {
        let Some(path) = paths.get(key) else { return };
        if let Some(action) = keyword_menu(ui, path, has_selection, labels) {
            events.push(KeywordEvent::Menu(action));
        }
    });
    KeywordOutput { side: out, events }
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
