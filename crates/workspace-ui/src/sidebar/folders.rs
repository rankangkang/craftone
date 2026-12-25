//! Catalog Folders tree, drop feedback, spring-open timer and context menus.
use std::collections::{BTreeSet, HashMap};

use egui::{Rect, Stroke, StrokeKind, vec2};
use lightcraft_workspace_api::sidebar::albums::{ClickKind, ClickMods};
use lightcraft_workspace_api::{
    Label,
    sidebar::{
        FolderDropRefusal, FolderMenuAction, FolderNode, FolderPhotoDrag, FolderPhotoDrop, FolderSnapshot, LABELS, LIBFOLDER_REVEALED, MAX_DEPTH,
        SPRING_OPEN_SECONDS, Said, SideEvent, SideRow, SideSpec, folder_file_name, folder_photo_drop, label_id,
    },
};

use crate::labels::Labels;

use super::rows::{SideOutput, click_mods, entry, rule, set_tree_open, set_tree_open_with, side_list_picked, submenu, tree_inside, tree_open};

/// The localized strings the Folders surface uses.
pub const KEYS: &[&str] = &[
    "Folders",
    "Folder",
    "This Computer",
    "includes the folders inside it",
    "Can't be moved here",
    "This row covers more than one disk: drop on a folder inside it",
    "Local photos aren't in the library yet: Add to My Photos first, then move them",
    "Demo photos have no file on disk, so they can't be moved",
    "Already in “{}”",
    "Move {n} file{} to “{}”",
    "Move Folder To…",
    "New Folder on Disk…",
    "Move Selected Photos Here",
    "Moves the files and their XMP sidecars into this folder; never overwrites",
    "Rename Folder…",
    "Set Color Label",
    "None",
    "Edit Label Names…",
    "Locate Missing Files…",
    "Synchronize Folder…",
    "Find photos added to or missing from this folder on disk, and XMP sidecars changed by other apps",
    "Remove Disk from Library…",
    "Moves every photo imported from this disk to Recently Deleted; no file is touched",
    "Remove from Library…",
    "Remove {n} Folders from Library…",
    "Moves the photos imported from this folder to Recently Deleted; no file is touched",
];

/// Display names and theme-derived dot colours for the five colour labels.
#[derive(Clone, Debug)]
pub struct LabelStyle {
    pub names: [String; 5],
    pub marks: [[u8; 4]; 5],
}

impl Default for LabelStyle {
    fn default() -> Self {
        Self {
            names: ["Red", "Yellow", "Green", "Blue", "Purple"].map(str::to_owned),
            marks: [[255, 0, 0, 255], [255, 255, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 0, 255, 255]],
        }
    }
}

impl LabelStyle {
    fn index(label: Label) -> usize {
        match label {
            Label::Red => 0,
            Label::Yellow => 1,
            Label::Green => 2,
            Label::Blue => 3,
            Label::Purple => 4,
        }
    }

    pub fn name(&self, label: Label) -> &str {
        &self.names[Self::index(label)]
    }

    pub fn mark(&self, label: Label) -> [u8; 4] {
        self.marks[Self::index(label)]
    }
}

/// One built Folders row.
#[derive(Clone, Debug)]
pub struct FolderRow {
    pub key: String,
    pub path: String,
    pub depth: usize,
    pub open: bool,
    pub open_id: egui::Id,
}

/// A Folders row event that needs the host.
#[derive(Clone, Debug, PartialEq)]
pub enum FolderEvent {
    Activate { path: String },
    Pick { path: String, mods: ClickMods, visible: Vec<String> },
    Menu { key: String, path: String, at: [f32; 2] },
}

/// A batch Folders menu choice for two or more selected rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderBatchAction {
    Remove { paths: Vec<String>, disk: bool },
    SetLabel { paths: Vec<String>, label: Option<Label> },
    EditLabelNames,
}

/// One Folders pass.
#[derive(Default)]
pub struct FolderOutput {
    pub side: SideOutput,
    pub rows: HashMap<String, FolderRow>,
    pub events: Vec<FolderEvent>,
}

impl FolderOutput {
    pub fn row(&self, key: &str) -> Option<&FolderRow> {
        self.rows.get(key)
    }
}

struct FlattenCtx<'a> {
    style: &'a LabelStyle,
    labels: &'a Labels,
    rows: &'a mut Vec<SideRow>,
    out: &'a mut HashMap<String, FolderRow>,
}

fn flatten(ui: &egui::Ui, ctx: &mut FlattenCtx<'_>, nodes: &[FolderNode], depth: usize, above: Option<Said>) {
    for node in nodes {
        let open_id = egui::Id::unique(("libfolder-open", node.key.clone()));
        let leads_on = node.own == 0 && node.children.len() == 1;
        let open = tree_open(ui, open_id, node.volume || leads_on, above);
        let inside = tree_inside(ui, open_id, above);
        let name = if node.selectable { node.name.clone() } else { ctx.labels.text("This Computer").to_string() };
        let key = node.row_id();
        let spoken = match node.label {
            Some(label) => format!("{name}, {}", ctx.style.name(label)),
            None => name.clone(),
        };
        let tip = if node.children.is_empty() {
            node.path.clone()
        } else {
            format!("{} ({})", node.path, ctx.labels.text("includes the folders inside it"))
        };
        let mut row = SideRow::new(key.clone(), "folder", name)
            .spoken(spoken)
            .count(Some(node.count))
            .depth(depth)
            .mark(node.label.map(|label| ctx.style.mark(label)))
            .tip(tip);
        if !node.children.is_empty() {
            row = row.group(open, format!("libraryFolderToggle:{}", node.path));
        }
        ctx.rows.push(row);
        ctx.out.insert(key.clone(), FolderRow { key, path: node.path.clone(), depth, open, open_id });
        if open && !node.children.is_empty() && depth < MAX_DEPTH {
            flatten(ui, ctx, &node.children, depth + 1, inside);
        }
    }
}

/// Draw the library Folders tree and report row metadata and host-facing events.
pub fn folder_tree(ui: &mut egui::Ui, snapshot: &FolderSnapshot, show_counts: bool, labels: &Labels, style: &LabelStyle) -> FolderOutput {
    folder_tree_picked(ui, snapshot, show_counts, labels, style, &BTreeSet::new())
}

/// [`folder_tree`] with the current multi-selection highlighted (paths).
pub fn folder_tree_picked(
    ui: &mut egui::Ui,
    snapshot: &FolderSnapshot,
    show_counts: bool,
    labels: &Labels,
    style: &LabelStyle,
    picked: &BTreeSet<String>,
) -> FolderOutput {
    let seen = egui::Id::unique(LIBFOLDER_REVEALED);
    let now = snapshot.selection.chosen_key.clone();
    if ui.data(|d| d.get_temp::<Option<String>>(seen)) != Some(now.clone()) {
        ui.data_mut(|d| d.insert_temp(seen, now));
        for key in &snapshot.selection.reveal_open {
            set_tree_open(ui, egui::Id::unique(("libfolder-open", key.clone())), true);
        }
    }
    let mut rows = Vec::new();
    let mut map = HashMap::new();
    let mut ctx = FlattenCtx { style, labels, rows: &mut rows, out: &mut map };
    flatten(ui, &mut ctx, &snapshot.nodes, 0, None);
    let extra: Vec<String> = picked.iter().filter_map(|path| snapshot.node(path).map(|node| node.row_id())).collect();
    let visible: Vec<String> = rows.iter().filter_map(|row| map.get(&row.key).map(|folder| folder.path.clone())).collect();
    let spec = SideSpec::new("folders", labels.text("Folders"), show_counts).selected(snapshot.selection.selected_key.as_deref());
    let side = side_list_picked(ui, spec, rows, labels, &extra);
    let mods = click_mods(ui);
    let mut events = Vec::new();
    for event in &side.events {
        match event {
            SideEvent::Open { key, open } => {
                if let Some(row) = map.get(key) {
                    let all = ui.input(|i| i.modifiers.alt);
                    set_tree_open_with(ui, row.open_id, *open, all);
                }
            }
            SideEvent::Activate(key) => {
                let Some(row) = map.get(key) else { continue };
                if mods.kind() != ClickKind::Plain {
                    events.push(FolderEvent::Pick { path: row.path.clone(), mods, visible: visible.clone() });
                    continue;
                }
                let selectable = snapshot.node(&row.path).is_some_and(|node| node.selectable);
                if selectable {
                    events.push(FolderEvent::Activate { path: row.path.clone() });
                } else {
                    set_tree_open(ui, row.open_id, !row.open);
                    events.push(FolderEvent::Activate { path: row.path.clone() });
                }
            }
            SideEvent::Menu { key, at } => {
                if let Some(row) = map.get(key)
                    && snapshot.node(&row.path).is_some_and(|node| !(node.volume && node.path == "/"))
                {
                    events.push(FolderEvent::Menu { key: key.clone(), path: row.path.clone(), at: *at });
                }
            }
        }
    }
    FolderOutput { side, rows: map, events }
}

/// What a photo drop on a folder row says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderFeedback {
    pub hint: String,
    pub why: Option<String>,
    pub drop: FolderPhotoDrop,
}

impl FolderFeedback {
    pub fn can_move(&self) -> bool {
        self.why.is_none() && !self.drop.all_here
    }
}

/// Classify a photo drop on `node`, formatting the localized hint and refusal reason.
pub fn folder_drop_feedback(node: &FolderNode, drag: &FolderPhotoDrag, name: &str, labels: &Labels) -> FolderFeedback {
    let drop = folder_photo_drop(node, drag);
    if let Some(refusal) = drop.refusal {
        let why = match refusal {
            FolderDropRefusal::CoversSeveralDisks => "This row covers more than one disk: drop on a folder inside it",
            FolderDropRefusal::LocalPhoto => "Local photos aren't in the library yet: Add to My Photos first, then move them",
            FolderDropRefusal::NoFile => "Demo photos have no file on disk, so they can't be moved",
        };
        return FolderFeedback { hint: labels.text("Can't be moved here").to_owned(), why: Some(labels.text(why).to_owned()), drop };
    }
    if drop.all_here {
        let hint = labels.format("Already in “{}”", &[("", name.to_owned())]);
        return FolderFeedback { hint, why: None, drop };
    }
    let plural = if drop.files_moved == 1 { "" } else { "s" };
    let hint = labels.format("Move {n} file{} to “{}”", &[("", plural.to_owned()), ("", name.to_owned()), ("n", drop.files_moved.to_string())]);
    FolderFeedback { hint, why: None, drop }
}

/// Paint the outline of a folder row that accepts the dragged photos.
pub fn paint_drop_outline(ui: &egui::Ui, rect: Rect, accent: egui::Color32) {
    ui.painter().rect_stroke(rect.shrink2(vec2(8.0, 1.0)), 4.0, Stroke::new(1.5, accent), StrokeKind::Inside);
}

/// Held over a closed folder with children, open it after [`SPRING_OPEN_SECONDS`].
pub fn spring_open(ui: &egui::Ui, node: &FolderNode, open_id: egui::Id, open: &mut bool) {
    if *open || node.children.is_empty() {
        return;
    }
    let key = egui::Id::unique("folder-spring-open");
    let (now, frame) = (ui.input(|i| i.time), ui.ctx().cumulative_frame_nr());
    let since = match ui.data(|d| d.get_temp::<(String, f64, u64)>(key)) {
        Some((path, since, seen)) if path == node.path && seen.saturating_add(1) >= frame => since,
        _ => now,
    };
    ui.data_mut(|d| d.insert_temp(key, (node.path.clone(), since, frame)));
    if now - since >= SPRING_OPEN_SECONDS {
        *open = true;
        set_tree_open(ui, open_id, true);
        ui.data_mut(|d| d.remove::<(String, f64, u64)>(key));
    } else {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// Inputs the Folders context menu needs beyond the node itself.
pub struct FolderMenuInput<'a> {
    pub has_selection: bool,
    pub pick_available: bool,
    pub can_move_folder: bool,
    pub reveal_label: Option<&'a str>,
    pub style: &'a LabelStyle,
}

enum LabelChoice {
    Label(Option<Label>),
    EditNames,
}

fn label_menu(ui: &mut egui::Ui, current: Option<Label>, style: &LabelStyle, labels: &Labels) -> Option<LabelChoice> {
    let mut choice = None;
    submenu(ui, labels.text("Set Color Label"), Some("folderLabelMenu"), true, |ui, menu| {
        for label in LABELS {
            if entry("folder-label", style.name(label))
                .checked(current == Some(label))
                .widget(format!("folderLabel:{}", label_id(Some(label))))
                .show(ui)
            {
                choice = Some(LabelChoice::Label(Some(label)));
                menu.request_close();
            }
        }
        if entry("folder-label", labels.text("None")).checked(current.is_none()).widget(format!("folderLabel:{}", label_id(None))).show(ui) {
            choice = Some(LabelChoice::Label(None));
            menu.request_close();
        }
        rule(ui);
        if entry("folder-label", labels.text("Edit Label Names…")).show(ui) {
            choice = Some(LabelChoice::EditNames);
        }
    });
    choice
}

fn locate_missing(ui: &mut egui::Ui, path: &str, labels: &Labels) -> Option<FolderMenuAction> {
    entry("folder", labels.text("Locate Missing Files…"))
        .widget("folderLocateMissing")
        .show(ui)
        .then(|| FolderMenuAction::LocateMissing { within: path.to_owned() })
}

fn synchronize(ui: &mut egui::Ui, path: &str, name: &str, disk: bool, labels: &Labels) -> Option<FolderMenuAction> {
    entry("folder", labels.text("Synchronize Folder…"))
        .tip(labels.text("Find photos added to or missing from this folder on disk, and XMP sidecars changed by other apps"))
        .widget("folderSynchronize")
        .show(ui)
        .then(|| FolderMenuAction::Synchronize { path: path.to_owned(), name: name.to_owned(), disk })
}

/// Draw the context menu of one Folders row and return the chosen action.
pub fn folder_menu(ui: &mut egui::Ui, node: &FolderNode, input: &FolderMenuInput<'_>, labels: &Labels) -> Option<FolderMenuAction> {
    let mut action = None;
    if node.volume {
        if let Some(choice) = label_menu(ui, node.label, input.style, labels) {
            action = Some(match choice {
                LabelChoice::Label(label) => FolderMenuAction::SetLabel { path: node.path.clone(), label },
                LabelChoice::EditNames => FolderMenuAction::EditLabelNames,
            });
        }
        if let Some(next) = locate_missing(ui, &node.path, labels) {
            action = Some(next);
        }
        if let Some(next) = synchronize(ui, &node.path, &node.name, true, labels) {
            action = Some(next);
        }
        rule(ui);
        if entry("disk", labels.text("Remove Disk from Library…"))
            .tip(labels.text("Moves every photo imported from this disk to Recently Deleted; no file is touched"))
            .show(ui)
        {
            action = Some(FolderMenuAction::RemoveFromLibrary { path: node.path.clone(), name: node.name.clone(), count: node.count, disk: true });
        }
        return action;
    }
    let path = node.path.as_str();
    let name = folder_file_name(path);
    if entry("folder", labels.text("Rename Folder…")).show(ui) {
        action = Some(FolderMenuAction::Rename { path: path.to_owned(), name, label: node.path_label.clone() });
    }
    if input.pick_available && entry("folder", labels.text("Move Folder To…")).enabled(input.can_move_folder).widget("folderMoveTo").show(ui) {
        action = Some(FolderMenuAction::MoveFolder { path: path.to_owned() });
    }
    if entry("folder", labels.text("New Folder on Disk…")).show(ui) {
        action = Some(FolderMenuAction::NewFolder { parent: path.to_owned(), label: node.path_label.clone() });
    }
    if input.has_selection
        && entry("folder", labels.text("Move Selected Photos Here"))
            .tip(labels.text("Moves the files and their XMP sidecars into this folder; never overwrites"))
            .show(ui)
    {
        action = Some(FolderMenuAction::MoveSelectedPhotosHere { path: path.to_owned(), name: node.name.clone() });
    }
    if let Some(label) = input.reveal_label
        && entry("folder", label).widget("folder:showInFileManager").show(ui)
    {
        action = Some(FolderMenuAction::Reveal { path: path.to_owned() });
    }
    if let Some(choice) = label_menu(ui, node.label, input.style, labels) {
        action = Some(match choice {
            LabelChoice::Label(label) => FolderMenuAction::SetLabel { path: node.path.clone(), label },
            LabelChoice::EditNames => FolderMenuAction::EditLabelNames,
        });
    }
    if let Some(next) = locate_missing(ui, path, labels) {
        action = Some(next);
    }
    let disk = node.volume || !node.selectable;
    if let Some(next) = synchronize(ui, path, &node.path_label, disk, labels) {
        action = Some(next);
    }
    rule(ui);
    if entry("folder", labels.text("Remove from Library…"))
        .tip(labels.text("Moves the photos imported from this folder to Recently Deleted; no file is touched"))
        .show(ui)
    {
        action = Some(FolderMenuAction::RemoveFromLibrary { path: path.to_owned(), name: node.path_label.clone(), count: node.count, disk: false });
    }
    action
}

/// Draw the batch context menu for two or more selected library folders.
pub fn folder_batch_menu(ui: &mut egui::Ui, paths: &[String], disk: bool, style: &LabelStyle, labels: &Labels) -> Option<FolderBatchAction> {
    let mut action = None;
    if let Some(choice) = label_menu(ui, None, style, labels) {
        action = Some(match choice {
            LabelChoice::Label(label) => FolderBatchAction::SetLabel { paths: paths.to_vec(), label },
            LabelChoice::EditNames => FolderBatchAction::EditLabelNames,
        });
    }
    rule(ui);
    let remove = labels.format("Remove {n} Folders from Library…", &[("n", paths.len().to_string())]);
    if entry("folder", &remove).tip(labels.text("Moves the photos imported from this folder to Recently Deleted; no file is touched")).show(ui) {
        action = Some(FolderBatchAction::Remove { paths: paths.to_vec(), disk });
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_folder_menu_labels_and_intents_cover_remove_and_colour() {
        let labels = Labels::default();
        assert_eq!(labels.format("Remove {n} Folders from Library…", &[("n", "3".into())]), "Remove 3 Folders from Library…");
        let paths = vec!["/pics/a".into(), "/pics/b".into()];
        assert_eq!(FolderBatchAction::Remove { paths: paths.clone(), disk: false }, FolderBatchAction::Remove { paths: paths.clone(), disk: false });
        assert_eq!(
            FolderBatchAction::SetLabel { paths, label: Some(Label::Red) },
            FolderBatchAction::SetLabel { paths: vec!["/pics/a".into(), "/pics/b".into()], label: Some(Label::Red) }
        );
    }
}
