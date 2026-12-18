//! Local places tree, active folder selection, hidden places and context menus.
use std::collections::HashMap;
use std::sync::Arc;

use egui::Rect;
use lightcraft_workspace_api::sidebar::{
    HiddenPlace, LOCAL_BROWSE, LOCAL_RESTORE, LocalMenuAction, LocalSnapshot, MAX_DEPTH, SideEvent, SideRow, SideSpec, SyncTarget, folder_within,
    same_folder,
};

use crate::labels::Labels;

use super::rows::{SideOutput, entry, rule, set_tree_open, set_tree_open_with, side_list, tree_inside, tree_open};

/// The localized strings the Local surface adds beyond the Folders menu labels.
pub const KEYS: &[&str] = &[
    "Local",
    "Browse Folder…",
    "Show {hidden} hidden location{}",
    "Put the locations you removed from Local back (no files change)",
    "Keep in Local",
    "Add to Local",
    "List this folder in Local from now on",
    "Remove from Local",
    "Hides this shortcut only; the folder and its photos stay as they are",
    "Rename Folder…",
    "Move Folder To…",
    "Synchronize Folder…",
    "Restore All",
];

/// One row of the Local tree.
#[derive(Clone, Debug)]
pub struct LocalRow {
    pub key: String,
    pub path: String,
    pub name: String,
    pub depth: usize,
    pub transient: bool,
    pub builtin: bool,
    pub place: String,
    pub sync: Option<SyncTarget>,
}

/// A Local row event that needs the host.
#[derive(Clone, Debug, PartialEq)]
pub enum LocalEvent {
    Browse,
    RestoreSingle { path: String },
    RestoreMenu { key: String, rect: Rect },
    Activate { path: String },
    Menu { key: String, path: String, at: [f32; 2] },
}

/// One Local pass.
#[derive(Default)]
pub struct LocalOutput {
    pub side: SideOutput,
    pub rows: HashMap<String, LocalRow>,
    pub events: Vec<LocalEvent>,
}

impl LocalOutput {
    pub fn row(&self, key: &str) -> Option<&LocalRow> {
        self.rows.get(key)
    }
}

fn open_key(place: &str, path: &str) -> egui::Id {
    egui::Id::unique(("folder-open", place.to_string(), path.to_string()))
}

struct LocalNode<'a> {
    place: &'a str,
    name: &'a str,
    path: &'a str,
    depth: usize,
    transient: bool,
    builtin: bool,
    sync: Option<SyncTarget>,
}

struct FlattenCtx<'a> {
    subfolders: &'a dyn Fn(&egui::Ui, &str) -> Arc<Vec<(String, String)>>,
    current: Option<&'a str>,
    reveal: bool,
    rows: &'a mut Vec<SideRow>,
    meta: &'a mut HashMap<String, LocalRow>,
}

fn flatten(ui: &egui::Ui, ctx: &mut FlattenCtx<'_>, node: LocalNode<'_>, above: Option<lightcraft_workspace_api::sidebar::Said>) {
    let open_id = open_key(node.place, node.path);
    let selected = ctx.current.is_some_and(|current| same_folder(current, node.path));
    let on_the_way = !selected && ctx.current.is_some_and(|current| folder_within(current, node.path));
    let mut open = tree_open(ui, open_id, false, above);
    let inside = tree_inside(ui, open_id, above);
    if ctx.reveal && on_the_way {
        let revealed_id = egui::Id::unique(("folder-revealed", node.place.to_string(), node.path.to_string()));
        let target = ctx.current.map(str::to_string);
        if ui.data(|d| d.get_temp::<Option<String>>(revealed_id)) != Some(target.clone()) {
            open = true;
            set_tree_open(ui, open_id, true);
            ui.data_mut(|d| d.insert_temp(revealed_id, target));
        }
    }
    let key = format!("local:{}\u{1f}{}", node.place, node.path);
    let id = format!("local:{}", node.path);
    ctx.rows.push(
        SideRow::new(id, "folder", node.name).key(key.clone()).depth(node.depth).group(open, format!("folderToggle:{}", node.path)).tip(node.path),
    );
    ctx.meta.insert(
        key.clone(),
        LocalRow {
            key,
            path: node.path.to_string(),
            name: node.name.to_string(),
            depth: node.depth,
            transient: node.transient,
            builtin: node.builtin,
            place: node.place.to_string(),
            sync: node.sync,
        },
    );
    if open && node.depth < MAX_DEPTH.min(8) {
        let subfolders = (ctx.subfolders)(ui, node.path);
        for (name, path) in subfolders.iter() {
            flatten(
                ui,
                ctx,
                LocalNode { place: node.place, name, path, depth: node.depth + 1, transient: false, builtin: false, sync: None },
                inside,
            );
        }
    }
}

/// Draw Local's places, Browse Folder…, and the restore-hidden row.
///
/// `subfolders` returns already-probed subfolders for a path; this view never touches the file
/// system itself.
pub fn local_tree(
    ui: &mut egui::Ui,
    snapshot: &LocalSnapshot,
    show_counts: bool,
    labels: &Labels,
    subfolders: &dyn Fn(&egui::Ui, &str) -> Arc<Vec<(String, String)>>,
) -> LocalOutput {
    let current = snapshot.current.as_deref();
    let mut rows = Vec::new();
    let mut meta = HashMap::new();
    for place in &snapshot.places {
        let mut ctx = FlattenCtx { subfolders, current, reveal: place.reveal, rows: &mut rows, meta: &mut meta };
        flatten(
            ui,
            &mut ctx,
            LocalNode {
                place: &place.path,
                name: &place.name,
                path: &place.path,
                depth: 0,
                transient: place.transient,
                builtin: place.builtin,
                sync: place.sync.clone(),
            },
            None,
        );
    }
    if snapshot.browse_available {
        rows.push(SideRow::new("local:browse", "plus", labels.text("Browse Folder…")).key(LOCAL_BROWSE));
    }
    let hidden = snapshot.hidden.len();
    if hidden > 0 {
        let plural = if hidden == 1 { "" } else { "s" };
        let label = labels.format("Show {hidden} hidden location{}", &[("", plural.to_owned()), ("hidden", hidden.to_string())]);
        rows.push(
            SideRow::new("local:restoreHidden", "folder", label)
                .key(LOCAL_RESTORE)
                .tip(labels.text("Put the locations you removed from Local back (no files change)")),
        );
    }
    let selected =
        rows.iter().find_map(|row| meta.get(&row.key).filter(|m| current.is_some_and(|c| same_folder(c, &m.path))).map(|_| row.key.clone()));
    let spec = SideSpec::new("local", labels.text("Local"), show_counts).selected(selected.as_deref());
    let side = side_list(ui, spec, rows, labels);
    let mut events = Vec::new();
    for event in &side.events {
        match event {
            SideEvent::Open { key, open } => {
                if let Some(row) = meta.get(key) {
                    let all = ui.input(|i| i.modifiers.alt) && !*open;
                    set_tree_open_with(ui, open_key(&row.place, &row.path), *open, all);
                }
            }
            SideEvent::Activate(key) if key == LOCAL_BROWSE => events.push(LocalEvent::Browse),
            SideEvent::Activate(key) if key == LOCAL_RESTORE => {
                if hidden == 1 {
                    events.push(LocalEvent::RestoreSingle { path: snapshot.hidden[0].path.clone() });
                } else if let Some(rect) = side.rect_of(LOCAL_RESTORE) {
                    events.push(LocalEvent::RestoreMenu { key: key.clone(), rect });
                }
            }
            SideEvent::Activate(key) => {
                if let Some(row) = meta.get(key) {
                    events.push(LocalEvent::Activate { path: row.path.clone() });
                }
            }
            SideEvent::Menu { key, at } => {
                if let Some(row) = meta.get(key) {
                    events.push(LocalEvent::Menu { key: key.clone(), path: row.path.clone(), at: *at });
                }
            }
        }
    }
    LocalOutput { side, rows: meta, events }
}

/// Host inputs the Local context menu needs besides the row.
pub struct LocalMenuInput<'a> {
    pub pick_available: bool,
    pub can_move_folder: bool,
    pub reveal_label: Option<&'a str>,
    pub sync: Option<SyncTarget>,
}

/// Draw the context menu of one Local folder row.
pub fn local_context_menu(ui: &mut egui::Ui, row: &LocalRow, input: &LocalMenuInput<'_>, labels: &Labels) -> Option<LocalMenuAction> {
    let mut action = None;
    let top = row.depth == 0;
    if (row.transient || !top)
        && entry("local", labels.text(if row.transient { "Keep in Local" } else { "Add to Local" }))
            .tip(labels.text("List this folder in Local from now on"))
            .show(ui)
    {
        action = Some(LocalMenuAction::AddToLocal { path: row.path.clone() });
    }
    if top
        && entry("local", labels.text("Remove from Local"))
            .tip(labels.text("Hides this shortcut only; the folder and its photos stay as they are"))
            .show(ui)
    {
        action = Some(LocalMenuAction::RemoveFromLocal { path: row.path.clone() });
    }
    if !(top && row.builtin) {
        if entry("local", labels.text("Rename Folder…")).show(ui) {
            action = Some(LocalMenuAction::Rename { path: row.path.clone(), name: row.name.clone() });
        }
        if input.pick_available && entry("local", labels.text("Move Folder To…")).enabled(input.can_move_folder).widget("folderMoveTo").show(ui) {
            action = Some(LocalMenuAction::MoveFolder { path: row.path.clone() });
        }
    }
    if let Some(label) = input.reveal_label
        && entry("local", label).widget("folder:showInFileManager").show(ui)
    {
        action = Some(LocalMenuAction::Reveal { path: row.path.clone() });
    }
    if let Some(sync) = &input.sync
        && entry("folder", labels.text("Synchronize Folder…"))
            .tip(labels.text("Find photos added to or missing from this folder on disk, and XMP sidecars changed by other apps"))
            .widget("folderSynchronize")
            .show(ui)
    {
        action = Some(LocalMenuAction::Synchronize { path: row.path.clone(), name: sync.name.clone(), disk: sync.disk });
    }
    action
}

/// The list behind "Show N hidden locations": each place by name, then Restore All.
pub fn hidden_places_menu(ui: &mut egui::Ui, hidden: &[HiddenPlace], labels: &Labels) -> Option<LocalMenuAction> {
    let mut action = None;
    for place in hidden {
        if entry(&place.path, &place.name).tip(&place.path).widget(format!("local:restoreHidden:{}", place.path)).show(ui) {
            action = Some(LocalMenuAction::RestoreHidden { path: Some(place.path.clone()) });
        }
    }
    rule(ui);
    if entry("all", labels.text("Restore All")).widget("local:restoreHidden:all").show(ui) {
        action = Some(LocalMenuAction::RestoreHidden { path: None });
    }
    action
}
