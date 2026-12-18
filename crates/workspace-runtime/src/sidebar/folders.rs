//! Catalog folder snapshots, drop classification and registered-command plans.
use std::sync::Arc;

use lightcraft_engine::{
    LibrarySource, Session,
    catalog::{ColorLabel, FolderNode as CatalogFolderNode, PhotoId, Source},
};
use lightcraft_workspace_api::sidebar::folders::folder_label as path_label;
use lightcraft_workspace_api::{
    Label,
    sidebar::{DragPhoto, FolderMenuAction, FolderNode, FolderPhotoDrag, FolderSnapshot, folder_key, folder_photo_drop, folder_selection, label_id},
};
use serde_json::json;

use super::{Command, check_library_generation};

pub use lightcraft_workspace_api::sidebar::folders::{
    FolderPhotoDrop, can_move_folder, created_folder, folder_file_name, folder_row_of, folder_within, library_node_for, moved_message, same_folder,
};

fn label_of(label: Option<ColorLabel>) -> Option<Label> {
    label.map(|label| match label {
        ColorLabel::Red => Label::Red,
        ColorLabel::Yellow => Label::Yellow,
        ColorLabel::Green => Label::Green,
        ColorLabel::Blue => Label::Blue,
        ColorLabel::Purple => Label::Purple,
    })
}

fn node_of(node: &CatalogFolderNode) -> FolderNode {
    FolderNode {
        name: node.name.clone(),
        path: node.path.clone(),
        key: folder_key(&node.path),
        path_label: path_label(&node.path),
        count: node.count,
        own: node.own,
        volume: node.volume,
        selectable: node.selectable,
        label: label_of(node.label),
        children: node.children.iter().map(node_of).collect(),
    }
}

/// Convert the catalog's folder tree and session folder choice to the workspace model.
pub fn snapshot(session: &Session, tree: &[CatalogFolderNode]) -> FolderSnapshot {
    let nodes: Arc<[FolderNode]> = tree.iter().map(node_of).collect::<Vec<_>>().into();
    let shown = if session.source == LibrarySource::LibraryFolder { session.library_folder.as_deref() } else { None };
    let selection = folder_selection(&nodes, shown, shown);
    FolderSnapshot { library: session.library_generation(), nodes, selection }
}

/// Classify the photos currently dragged from the grid for a folders drop.
pub fn photo_drag(session: &Session, ids: &[u64]) -> FolderPhotoDrag {
    let photos = ids
        .iter()
        .filter_map(|id| session.catalog.photo(PhotoId(*id)))
        .map(|photo| match &photo.source {
            Source::File { path } => {
                let parent = std::path::Path::new(path).parent().map(|dir| dir.to_string_lossy().into_owned());
                DragPhoto { local: photo.local, is_file: true, path: Some(path.clone()), parent_key: parent.map(|dir| folder_key(&dir)) }
            }
            _ => DragPhoto { local: photo.local, is_file: false, path: None, parent_key: None },
        })
        .collect();
    FolderPhotoDrag { ids: ids.to_vec(), photos }
}

/// Whether dropping `ids` on `node` would move any file, and why it may be refused.
pub fn photo_drop(node: &FolderNode, drag: &FolderPhotoDrag) -> FolderPhotoDrop {
    folder_photo_drop(node, drag)
}

/// Validate the library a folder click or drop came from, then classify its current drag.
pub fn snapshot_photo_drag(session: &Session, snapshot: &FolderSnapshot, ids: &[u64]) -> Result<FolderPhotoDrag, String> {
    check_library_generation(session, snapshot.library)?;
    Ok(photo_drag(session, ids))
}

/// The registered command for choosing a selectable Folders row.
pub fn row_command(session: &Session, snapshot: &FolderSnapshot, path: &str) -> Result<Command, String> {
    check_library_generation(session, snapshot.library)?;
    let node = snapshot.node(path).ok_or_else(|| format!("no folder {path}"))?;
    if !node.selectable {
        return Err("this row only opens and closes".into());
    }
    Ok(("library.source", json!({"kind": "libraryFolder", "path": node.path})))
}

/// Move photos (`ids`, else the selection) into `folder`, checked against the snapshot's library.
pub fn move_photos_command(session: &Session, library: u64, ids: Option<&[u64]>, folder: &str) -> Result<Command, String> {
    check_library_generation(session, library)?;
    if folder.is_empty() {
        return Err("no folder to move the photos into".into());
    }
    let mut params = json!({"folder": folder});
    if let Some(ids) = ids {
        params["ids"] = json!(ids);
    }
    Ok(("photo.moveToFolder", params))
}

/// [`move_photos_command`] for a drop or menu choice made against `snapshot`.
pub fn snapshot_move_photos_command(session: &Session, snapshot: &FolderSnapshot, ids: Option<&[u64]>, folder: &str) -> Result<Command, String> {
    move_photos_command(session, snapshot.library, ids, folder)
}

/// After a move: the photos no longer in the view leave the selection, and so does the active
/// photo when it left.
pub fn keep_selection_visible(session: &mut Session) {
    let visible: std::collections::HashSet<PhotoId> = session.visible_cloned().into_iter().collect();
    let selection = &mut session.selection;
    selection.ids.retain(|id| visible.contains(id));
    if selection.active.is_some_and(|active| !visible.contains(&active)) {
        selection.active = selection.ids.first().copied();
    }
}

/// Validate both folders of Move Folder To… (`folder.move`).
pub fn move_folder_command(session: &Session, library: u64, path: &str, into: &str) -> Result<Command, String> {
    check_library_generation(session, library)?;
    if path.is_empty() {
        return Err("no folder to move".into());
    }
    if into.is_empty() {
        return Err("no folder to move it into".into());
    }
    Ok(("folder.move", json!({"path": path, "into": into})))
}

/// What a Folders context-menu action asks the host to do.
#[derive(Clone, Debug, PartialEq)]
pub enum FolderPlan {
    Commands(Vec<Command>),
    Rename { path: String, name: String, label: String },
    MoveFolder { path: String },
    NewFolder { parent: String, label: String },
    MovePhotos { path: String, name: String, library: u64 },
    Synchronize { path: String, name: String, disk: bool },
    Reveal { path: String },
    RemoveFromLibrary { path: String, name: String, count: usize, disk: bool },
}

/// Validate and map a Folders context-menu action.
pub fn menu_plan(session: &Session, snapshot: &FolderSnapshot, action: &FolderMenuAction) -> Result<FolderPlan, String> {
    check_library_generation(session, snapshot.library)?;
    match action {
        FolderMenuAction::Rename { path, name, label } => Ok(FolderPlan::Rename { path: path.clone(), name: name.clone(), label: label.clone() }),
        FolderMenuAction::MoveFolder { path } => Ok(FolderPlan::MoveFolder { path: path.clone() }),
        FolderMenuAction::NewFolder { parent, label } => Ok(FolderPlan::NewFolder { parent: parent.clone(), label: label.clone() }),
        FolderMenuAction::MoveSelectedPhotosHere { path, name } => {
            if session.selection.ids.is_empty() {
                return Err("Select photos first".into());
            }
            Ok(FolderPlan::MovePhotos { path: path.clone(), name: name.clone(), library: snapshot.library })
        }
        FolderMenuAction::Reveal { path } => Ok(FolderPlan::Reveal { path: path.clone() }),
        FolderMenuAction::SetLabel { path, label } => {
            Ok(FolderPlan::Commands(vec![("folder.label", json!({"path": path, "label": label_id(*label)}))]))
        }
        FolderMenuAction::EditLabelNames => Ok(FolderPlan::Commands(vec![("dialog.labelNames", json!({}))])),
        FolderMenuAction::LocateMissing { within } => Ok(FolderPlan::Commands(vec![("file.findMissing", json!({"within": within}))])),
        FolderMenuAction::Synchronize { path, name, disk } => Ok(FolderPlan::Synchronize { path: path.clone(), name: name.clone(), disk: *disk }),
        FolderMenuAction::RemoveFromLibrary { path, name, count, disk } => {
            Ok(FolderPlan::RemoveFromLibrary { path: path.clone(), name: name.clone(), count: *count, disk: *disk })
        }
    }
}

/// The name a colour label has in command parameters.
pub fn label_parameter(label: Option<Label>) -> &'static str {
    label_id(label)
}

/// Whether the catalog is still the one `snapshot` describes (for host picker answers).
pub fn current(session: &Session, snapshot: &FolderSnapshot) -> bool {
    session.library_generation() == snapshot.library
}
