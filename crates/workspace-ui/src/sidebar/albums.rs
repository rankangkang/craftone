//! Albums tree, drag feedback and context menu on the framework collection primitives.
use std::collections::{BTreeSet, HashMap};

use egui::{Align2, FontId, Rect, Stroke, StrokeKind, pos2, vec2};
use lightcraft_workspace_api::sidebar::albums::{ClickKind, ClickMods};
use lightcraft_workspace_api::sidebar::{
    ALBUM_LEVEL, ALBUM_LISTS, AlbumDevice, AlbumDrop, AlbumEntry, AlbumImportKind, AlbumMenuAction, AlbumPhotoAction, AlbumPhotoDrag, AlbumSnapshot,
    HOVER_OPEN_SECS, MAX_DEPTH, NewAlbumKind, SideEvent, SideRow, SideSpec, album_photo_action,
};

use crate::{labels::Labels, registry::register};

use super::rows::{SideOutput, click_mods, entry, rule, set_tree_open, set_tree_open_with, side_list_picked, submenu, tree_inside, tree_open};

/// The localized strings and format templates the Albums surface uses.
pub const KEYS: &[&str] = &[
    "Albums",
    "Album",
    "New",
    "Create Album…",
    "Create Smart Album…",
    "Create Smart Album from Filter…",
    "Create Folder…",
    "Sort Contents A–Z",
    "Go back to listing them by name",
    "Add Selected Photos",
    "Albums hold library photos: Add to My Photos first",
    "Import",
    "Import Photos…",
    "Import from Folder…",
    "Import from Device",
    "No Camera or Card Found",
    "Set as Target Album (B adds to it)",
    "Stop Using as Target Album",
    "Clear Quick Collection",
    "Edit Smart Album…",
    "Update Rules from Current Filter",
    "Export Album…",
    "Export Album with Preset",
    "Move to",
    "Top Level",
    "Rename…",
    "Delete",
    "Delete {n} Albums…",
    "Photos stay in All Photos. Deleting a folder also deletes its albums. You can undo this.",
    "Can't add to an album folder",
    "An album folder holds albums, not photos: drop on an album inside it",
    "Can't add to a smart album",
    "A smart album's rules choose its photos: change them with Edit Smart Album…",
    "Already in “{}”",
    "Add {n} photo{} to “{}”",
    "Added {n} photo{} to “{}”",
    "{n} already there",
    "{n} Local photo{} skipped: albums hold library photos (Add to My Photos first)",
];

/// What one Albums row stands for.
#[derive(Clone, Debug)]
pub struct AlbumNode {
    pub id: u64,
    pub depth: usize,
    pub folder: bool,
    pub open: bool,
    /// The row's own open state key; only folders with children have one.
    pub open_id: Option<egui::Id>,
    pub problems: bool,
}

/// A row event that needs the host.
#[derive(Clone, Debug, PartialEq)]
pub enum AlbumEvent {
    Activate {
        id: u64,
    },
    /// Cmd/Ctrl-click or Shift-click: update the multi-selection without opening the album.
    Pick {
        id: u64,
        mods: ClickMods,
        visible: Vec<u64>,
    },
    Menu {
        key: String,
        id: u64,
        at: [f32; 2],
    },
}

/// A batch Albums menu choice for two or more selected rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlbumBatchAction {
    Delete { ids: Vec<u64> },
    Move { ids: Vec<u64>, parent: Option<u64> },
}

/// One Albums pass: the list output, resolved row metadata and host events.
#[derive(Default)]
pub struct AlbumOutput {
    pub side: SideOutput,
    pub nodes: HashMap<String, AlbumNode>,
    pub events: Vec<AlbumEvent>,
}

impl AlbumOutput {
    pub fn node(&self, key: &str) -> Option<&AlbumNode> {
        self.nodes.get(key)
    }
}

fn flatten(
    ui: &egui::Ui,
    snapshot: &AlbumSnapshot,
    parent: Option<u64>,
    depth: usize,
    above: Option<lightcraft_workspace_api::sidebar::Said>,
    rows: &mut Vec<SideRow>,
    nodes: &mut HashMap<String, AlbumNode>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for album in snapshot.children(parent) {
        let key = album.row_id();
        if album.folder {
            let open_id = egui::Id::unique(("folder-open", album.id));
            let mut open = tree_open(ui, open_id, true, above);
            let inside = tree_inside(ui, open_id, above);
            if snapshot.open_to.contains(&album.id) && !open {
                open = true;
                set_tree_open(ui, open_id, true);
            }
            let has_children = !album.children.is_empty();
            let mut row = SideRow::new(key.clone(), album.icon(), album.name.clone()).depth(depth);
            if has_children {
                row = row.group(open, format!("albumToggle:{}", album.id));
            }
            rows.push(row);
            nodes.insert(key, AlbumNode { id: album.id, depth, folder: true, open, open_id: has_children.then_some(open_id), problems: false });
            if open && has_children {
                flatten(ui, snapshot, Some(album.id), depth + 1, inside, rows, nodes);
            }
        } else {
            let mut row = SideRow::new(key.clone(), album.icon(), album.display_label()).count(album.count).depth(depth);
            if let Some(tip) = &album.tip {
                row = row.tip(tip.clone());
            }
            rows.push(row);
            nodes.insert(key, AlbumNode { id: album.id, depth, folder: false, open: false, open_id: None, problems: album.problems });
        }
    }
}

/// Draw the Albums tree for `snapshot` and return row metadata and host-facing events.
pub fn album_tree(ui: &mut egui::Ui, snapshot: &AlbumSnapshot, show_counts: bool, salt: &str, labels: &Labels) -> AlbumOutput {
    album_tree_picked(ui, snapshot, show_counts, salt, labels, &BTreeSet::new())
}

/// [`album_tree`] with the current multi-selection highlighted.
pub fn album_tree_picked(
    ui: &mut egui::Ui,
    snapshot: &AlbumSnapshot,
    show_counts: bool,
    salt: &str,
    labels: &Labels,
    picked: &BTreeSet<u64>,
) -> AlbumOutput {
    let mut rows = Vec::new();
    let mut nodes = HashMap::new();
    flatten(ui, snapshot, None, 0, None, &mut rows, &mut nodes);
    let visible: Vec<u64> = rows.iter().filter_map(|row| nodes.get(&row.key).map(|node| node.id)).collect();
    let selected = snapshot.selected.map(|id| format!("album:{id}"));
    let extra: Vec<String> = picked.iter().filter_map(|id| snapshot.entry(*id).map(AlbumEntry::row_id)).collect();
    let spec = SideSpec::new(salt, labels.text("Albums"), show_counts).selected(selected.as_deref()).album_drag();
    let side = side_list_picked(ui, spec, rows, labels, &extra);
    let mods = click_mods(ui);
    let mut events = Vec::new();
    for event in &side.events {
        match event {
            SideEvent::Open { key, open } => {
                if let Some(open_id) = nodes.get(key).and_then(|node| node.open_id) {
                    let all = ui.input(|i| i.modifiers.alt);
                    set_tree_open_with(ui, open_id, *open, all);
                }
            }
            SideEvent::Activate(key) => {
                let Some(node) = nodes.get(key) else { continue };
                if mods.kind() != ClickKind::Plain {
                    events.push(AlbumEvent::Pick { id: node.id, mods, visible: visible.clone() });
                    continue;
                }
                if node.folder {
                    if let Some(open_id) = node.open_id {
                        set_tree_open(ui, open_id, !node.open);
                    }
                    events.push(AlbumEvent::Activate { id: node.id });
                } else {
                    events.push(AlbumEvent::Activate { id: node.id });
                }
            }
            SideEvent::Menu { key, at } => {
                if let Some(node) = nodes.get(key) {
                    events.push(AlbumEvent::Menu { key: key.clone(), id: node.id, at: *at });
                }
            }
        }
    }
    for shown in &side.shown {
        if let Some(node) = nodes.get(&shown.key)
            && node.problems
        {
            register(ui, format!("albumProblem:{}", node.id), shown.rect);
        }
    }
    AlbumOutput { side, nodes, events }
}

fn hover_id(salt: &str, id: u64) -> egui::Id {
    egui::Id::unique(("album-hover", salt, id))
}

/// Track how long a closed folder has been under a dragged album; true once it should open.
pub fn hover_open(ui: &egui::Ui, salt: &str, id: u64, inside: bool) -> bool {
    let id = hover_id(salt, id);
    if !inside {
        if ui.data(|d| d.get_temp::<f64>(id)).is_some() {
            ui.data_mut(|d| d.remove_temp::<f64>(id));
        }
        return false;
    }
    let now = ui.input(|i| i.time);
    let since = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    if now - since >= HOVER_OPEN_SECS {
        true
    } else {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        false
    }
}

/// Forget the hover timer of one album row in one list.
pub fn clear_hover(ui: &egui::Ui, salt: &str, id: u64) {
    let id = hover_id(salt, id);
    if ui.data(|d| d.get_temp::<f64>(id)).is_some() {
        ui.data_mut(|d| d.remove_temp::<f64>(id));
    }
}

/// Forget every hover timer for these albums across both album lists.
pub fn forget_hover(ctx: &egui::Context, ids: &[u64]) {
    ctx.data_mut(|d| {
        for id in ids {
            for salt in ALBUM_LISTS {
                d.remove_temp::<f64>(hover_id(salt, *id));
            }
        }
    });
}

/// Paint where a dragged album would land on a row: inside a folder or above/below a sibling.
pub fn paint_drop(ui: &egui::Ui, rect: Rect, depth: usize, drop: AlbumDrop, accent: egui::Color32) {
    match drop {
        AlbumDrop::Into(_) => {
            ui.painter().rect_stroke(rect.shrink2(vec2(8.0, 1.0)), 4.0, Stroke::new(1.5, accent), StrokeKind::Inside);
        }
        AlbumDrop::Place { above, .. } => {
            let y = if above { rect.top() + 0.5 } else { rect.bottom() - 0.5 };
            let (x0, x1) = (rect.left() + 18.0 + depth as f32 * ALBUM_LEVEL, ui.clip_rect().right() - 8.0);
            ui.painter().circle_stroke(pos2(x0, y), 3.0, Stroke::new(1.5, accent));
            ui.painter().line_segment([pos2(x0 + 3.0, y), pos2(x1.max(x0 + 3.0), y)], Stroke::new(2.0, accent));
        }
    }
}

/// Paint and register the Albums header's top-level drop target.
pub fn paint_top_level_drop(ui: &egui::Ui, header: Rect, accent: egui::Color32, dim: egui::Color32, font: FontId, hovered: bool, label: &str) {
    register(ui, "albumDrop:top", header);
    let stroke = if hovered { Stroke::new(1.5, accent) } else { Stroke::new(1.0, dim.gamma_multiply(0.5)) };
    ui.painter().rect_stroke(header.shrink2(vec2(8.0, 3.0)), 4.0, stroke, StrokeKind::Inside);
    let edge = header.right().min(ui.clip_rect().right());
    ui.painter().text(pos2(edge - 56.0, header.center().y), Align2::RIGHT_CENTER, label, font, dim);
}

/// What a photo drop on an album row says and does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlbumPhotoFeedback {
    Refuse { hint: String, why: String },
    Nothing { hint: String, why: Option<String>, skipped: usize },
    Add { hint: String, fresh: usize, already: usize },
}

/// Classify the dragged photos for an album row, including folder/smart-album refusals.
pub fn photo_feedback(entry: &AlbumEntry, drag: &AlbumPhotoDrag, labels: &Labels) -> AlbumPhotoFeedback {
    if entry.folder {
        return AlbumPhotoFeedback::Refuse {
            hint: labels.text("Can't add to an album folder").to_owned(),
            why: labels.text("An album folder holds albums, not photos: drop on an album inside it").to_owned(),
        };
    }
    if entry.smart {
        return AlbumPhotoFeedback::Refuse {
            hint: labels.text("Can't add to a smart album").to_owned(),
            why: labels.text("A smart album's rules choose its photos: change them with Edit Smart Album…").to_owned(),
        };
    }
    let hint = labels.text("Albums hold library photos: Add to My Photos first").to_owned();
    match album_photo_action(&entry.photos, drag) {
        AlbumPhotoAction::RefuseLocalOnly => AlbumPhotoFeedback::Refuse { hint: hint.clone(), why: hint },
        AlbumPhotoAction::RefuseLocal { skipped } => {
            let plural = if skipped == 1 { "" } else { "s" };
            let why = labels.format(
                "{n} Local photo{} skipped: albums hold library photos (Add to My Photos first)",
                &[("", plural.to_owned()), ("n", skipped.to_string())],
            );
            AlbumPhotoFeedback::Nothing { hint, why: Some(why), skipped }
        }
        AlbumPhotoAction::AlreadyIn => {
            let hint = labels.format("Already in “{}”", &[("", entry.name.clone())]);
            AlbumPhotoFeedback::Nothing { hint, why: None, skipped: 0 }
        }
        AlbumPhotoAction::Add { fresh, already } => {
            let plural = if fresh == 1 { "" } else { "s" };
            let hint = labels.format("Add {n} photo{} to “{}”", &[("", plural.to_owned()), ("", entry.name.clone()), ("n", fresh.to_string())]);
            AlbumPhotoFeedback::Add { hint, fresh, already }
        }
    }
}

/// "Added N photos to “album”", plus notes for photos already there and skipped Local photos.
pub fn added_message(name: &str, added: u64, skipped: u64, already: usize, labels: &Labels) -> String {
    let plural = if added == 1 { "" } else { "s" };
    let mut msg = labels.format("Added {n} photo{} to “{}”", &[("", plural.to_owned()), ("", name.to_owned()), ("n", added.to_string())]);
    if already > 0 {
        msg.push_str(" · ");
        msg.push_str(&labels.format("{n} already there", &[("n", already.to_string())]));
    }
    if skipped > 0 {
        msg.push_str(" · ");
        let plural = if skipped == 1 { "" } else { "s" };
        msg.push_str(&labels.format(
            "{n} Local photo{} skipped: albums hold library photos (Add to My Photos first)",
            &[("", plural.to_owned()), ("n", skipped.to_string())],
        ));
    }
    msg
}

/// Host inputs the Albums menu needs besides the snapshot.
pub struct AlbumMenuInput<'a> {
    pub export_presets: &'a [String],
    pub devices: &'a [AlbumDevice],
    pub local_only_selection: bool,
}

/// Draw the context menu of one album or folder row and return the chosen action.
pub fn album_context_menu(
    ui: &mut egui::Ui,
    snapshot: &AlbumSnapshot,
    id: u64,
    input: &AlbumMenuInput<'_>,
    labels: &Labels,
) -> Option<AlbumMenuAction> {
    let album = snapshot.entry(id)?;
    let mut action = None;
    if album.folder {
        submenu(ui, labels.text("New"), None, true, |ui, _| {
            for (label, kind) in [
                ("Create Album…", NewAlbumKind::Album),
                ("Create Smart Album…", NewAlbumKind::SmartAlbum),
                ("Create Smart Album from Filter…", NewAlbumKind::SmartAlbumFromFilter),
                ("Create Folder…", NewAlbumKind::Folder),
            ] {
                if entry("new", labels.text(label)).show(ui) {
                    action = Some(AlbumMenuAction::New { parent: album.id, kind });
                }
            }
        });
        if album.ordered && entry("album", labels.text("Sort Contents A–Z")).tip(labels.text("Go back to listing them by name")).show(ui) {
            action = Some(AlbumMenuAction::SortContents { parent: album.id });
        }
        rule(ui);
    }
    if !album.folder && !album.smart {
        let mut item = entry("album", labels.text("Add Selected Photos")).enabled(!input.local_only_selection);
        if input.local_only_selection {
            item = item.tip(labels.text("Albums hold library photos: Add to My Photos first"));
        }
        if item.show(ui) {
            action = Some(AlbumMenuAction::AddSelectedPhotos { id: album.id });
        }
        submenu(ui, labels.text("Import"), Some("button:albumImport"), true, |ui, _| {
            for (label, kind, widget) in [
                ("Import Photos…", AlbumImportKind::Photos, "button:albumImportPhotos"),
                ("Import from Folder…", AlbumImportKind::Folder, "button:albumImportFolder"),
            ] {
                if entry("import", labels.text(label)).widget(widget).show(ui) {
                    action = Some(AlbumMenuAction::Import { id: album.id, kind });
                }
            }
            submenu(ui, labels.text("Import from Device"), Some("button:albumImportDevice"), true, |ui, _| {
                if input.devices.is_empty() {
                    entry("device", labels.text("No Camera or Card Found")).enabled(false).show(ui);
                }
                for (i, device) in input.devices.iter().enumerate() {
                    let label = format!("{}…", device.name);
                    if entry(&label, &label).widget(format!("button:albumImportDevice:{i}")).show(ui) {
                        action = Some(AlbumMenuAction::ImportDevice { id: album.id, path: device.path.clone() });
                    }
                }
            });
        });
        let is_target = snapshot.is_target(album.id);
        if !is_target && entry("album", labels.text("Set as Target Album (B adds to it)")).show(ui) {
            action = Some(AlbumMenuAction::SetTarget { id: Some(album.id) });
        }
        if is_target && !album.quick && entry("album", labels.text("Stop Using as Target Album")).show(ui) {
            action = Some(AlbumMenuAction::SetTarget { id: None });
        }
    }
    if album.quick && entry("album", labels.text("Clear Quick Collection")).show(ui) {
        action = Some(AlbumMenuAction::ClearQuick { id: album.id });
    }
    if album.smart && entry("album", labels.text("Edit Smart Album…")).show(ui) {
        action = Some(AlbumMenuAction::EditSmart { id: album.id });
    }
    if album.smart && entry("album", labels.text("Update Rules from Current Filter")).show(ui) {
        action = Some(AlbumMenuAction::UpdateRulesFromFilter { id: album.id });
    }
    if !album.folder {
        if entry("album", labels.text("Export Album…")).enabled(album.exportable).show(ui) {
            action = Some(AlbumMenuAction::Export { id: album.id });
        }
        submenu(ui, labels.text("Export Album with Preset"), None, album.exportable, |ui, _| {
            for preset in input.export_presets {
                if entry("preset", preset).show(ui) {
                    action = Some(AlbumMenuAction::ExportWithPreset { id: album.id, preset: preset.clone() });
                }
            }
        });
        rule(ui);
    }
    submenu(ui, labels.text("Move to"), None, true, |ui, _| {
        if entry("move", labels.text("Top Level")).enabled(album.parent.is_some()).show(ui) {
            action = Some(AlbumMenuAction::Move { id: album.id, parent: None });
        }
        for folder in snapshot.move_targets(album.id) {
            if entry(&format!("move-{}", folder.id), &folder.name).enabled(album.parent != Some(folder.id)).show(ui) {
                action = Some(AlbumMenuAction::Move { id: album.id, parent: Some(folder.id) });
            }
        }
    });
    if entry("album", labels.text("Rename…")).show(ui) {
        action = Some(AlbumMenuAction::Rename { id: album.id, name: album.name.clone() });
    }
    let delete = entry("album", labels.text("Delete"))
        .widget(format!("albumDelete:{}", album.id))
        .tip(labels.text("Photos stay in All Photos. Deleting a folder also deletes its albums. You can undo this."))
        .show(ui);
    if delete {
        action = Some(AlbumMenuAction::Delete { id: album.id });
    }
    action
}

/// Folders every selected album may move into.
pub fn batch_move_targets(snapshot: &AlbumSnapshot, ids: &[u64]) -> Vec<u64> {
    snapshot
        .entries
        .iter()
        .filter(|entry| entry.folder && ids.iter().all(|id| snapshot.move_targets(*id).iter().any(|folder| folder.id == entry.id)))
        .map(|entry| entry.id)
        .collect()
}

/// Draw the batch context menu for two or more selected albums or folders.
pub fn album_batch_menu(ui: &mut egui::Ui, snapshot: &AlbumSnapshot, ids: &[u64], labels: &Labels) -> Option<AlbumBatchAction> {
    let mut action = None;
    submenu(ui, labels.text("Move to"), None, true, |ui, _| {
        if entry("move", labels.text("Top Level"))
            .enabled(ids.iter().any(|id| snapshot.entry(*id).is_some_and(|album| album.parent.is_some())))
            .show(ui)
        {
            action = Some(AlbumBatchAction::Move { ids: ids.to_vec(), parent: None });
        }
        for folder in batch_move_targets(snapshot, ids) {
            if let Some(entry_folder) = snapshot.entry(folder)
                && entry(&format!("move-{folder}"), &entry_folder.name).show(ui)
            {
                action = Some(AlbumBatchAction::Move { ids: ids.to_vec(), parent: Some(folder) });
            }
        }
    });
    let delete = labels.format("Delete {n} Albums…", &[("n", ids.len().to_string())]);
    if entry("album", &delete)
        .widget("albumDeleteMany")
        .tip(labels.text("Photos stay in All Photos. Deleting a folder also deletes its albums. You can undo this."))
        .show(ui)
    {
        action = Some(AlbumBatchAction::Delete { ids: ids.to_vec() });
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_workspace_api::sidebar::AlbumEntry;

    fn album_entry(id: u64, parent: Option<u64>, folder: bool, children: Vec<u64>) -> AlbumEntry {
        AlbumEntry {
            id,
            parent,
            name: format!("Album {id}"),
            folder,
            smart: false,
            quick: false,
            count: None,
            photos: Vec::new().into(),
            children,
            target: false,
            problems: false,
            tip: None,
            exportable: false,
            ordered: false,
        }
    }

    #[test]
    fn batch_move_targets_are_folders_every_selected_album_can_enter() {
        let snapshot = AlbumSnapshot {
            library: 1,
            top: vec![1, 3, 4],
            entries: vec![
                album_entry(1, None, true, vec![2]),
                album_entry(2, Some(1), false, Vec::new()),
                album_entry(3, None, false, Vec::new()),
                album_entry(4, None, true, Vec::new()),
            ],
            ..Default::default()
        };
        assert_eq!(batch_move_targets(&snapshot, &[2, 3]), vec![1, 4]);
        assert!(!batch_move_targets(&snapshot, &[1, 2]).contains(&1), "a folder is not a target for itself");
        let labels = Labels::default();
        assert_eq!(labels.format("Delete {n} Albums…", &[("n", "2".into())]), "Delete 2 Albums…");
        assert_eq!(AlbumBatchAction::Delete { ids: vec![2, 3] }, AlbumBatchAction::Delete { ids: vec![2, 3] });
        assert_eq!(AlbumBatchAction::Move { ids: vec![2, 3], parent: Some(4) }, AlbumBatchAction::Move { ids: vec![2, 3], parent: Some(4) });
    }
}
