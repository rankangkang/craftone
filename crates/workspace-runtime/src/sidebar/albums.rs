//! Albums snapshots, library-generation validation and registered-command plans.
use std::collections::HashMap;
use std::sync::Arc;

use lightcraft_engine::{
    LibrarySource, Session,
    catalog::{Album, AlbumId, Catalog, Filter, PhotoId, rules::Problem},
};
use lightcraft_workspace_api::sidebar::{
    AlbumDevice, AlbumDrop, AlbumEntry, AlbumImportKind, AlbumMenuAction, AlbumPhotoDrag, AlbumSnapshot, NewAlbumKind, can_drop_album, is_within,
    reveal_folders,
};
use serde_json::{Value, json};

use super::{Command, check_library_generation};

/// Localized pieces that the runtime otherwise treats as opaque display text.
pub struct AlbumText<'a> {
    pub filter_label: &'a dyn Fn(&Filter, &Catalog) -> String,
    pub problem_line: &'a dyn Fn(&Problem) -> String,
    pub loop_note: &'a dyn Fn(&Catalog, AlbumId) -> Option<(String, String)>,
    pub smart_title: &'a dyn Fn(&str) -> String,
    pub fix_heading: &'a str,
}

/// The Albums tree for the current catalog and cached counts/problems.
pub fn snapshot(
    session: &Session,
    counts: &HashMap<AlbumId, usize>,
    problems: &HashMap<AlbumId, Vec<Problem>>,
    reveal: Option<u64>,
    text: &AlbumText<'_>,
) -> AlbumSnapshot {
    let cat = &session.catalog;
    let kids = cat.album_children_by_parent();
    let target = session.target_album.filter(|id| cat.album(*id).is_some()).or_else(|| cat.quick_collection());
    let mut entries: Vec<AlbumEntry> = cat
        .albums()
        .map(|album| {
            let children = kids.get(&Some(album.id)).map_or_else(Vec::new, |list| list.iter().map(|child| child.id.0).collect());
            let smart_problems = problems.get(&album.id).map(Vec::as_slice).unwrap_or(&[]);
            let tip = album.smart.as_ref().map(|rules| {
                let mut tip = (text.smart_title)(&(text.filter_label)(rules, cat));
                if !smart_problems.is_empty() {
                    tip.push_str("\n\n");
                    tip.push_str(text.fix_heading);
                    for problem in smart_problems {
                        tip.push('\n');
                        tip.push_str(&(text.problem_line)(problem));
                    }
                }
                if let Some((title, body)) = (text.loop_note)(cat, album.id) {
                    tip.push_str("\n\n");
                    tip.push_str(&title);
                    tip.push('\n');
                    tip.push_str(&body);
                }
                tip
            });
            let photos: Arc<[u64]> =
                if album.folder || album.is_smart() { Vec::new().into() } else { album.photos.iter().map(|id| id.0).collect::<Vec<_>>().into() };
            AlbumEntry {
                id: album.id.0,
                parent: album.parent.map(|id| id.0),
                name: album.name.clone(),
                folder: album.folder,
                smart: album.is_smart(),
                quick: album.quick,
                count: (!album.folder).then(|| counts.get(&album.id).copied()).flatten(),
                photos,
                children,
                target: target == Some(album.id),
                problems: !smart_problems.is_empty(),
                tip,
                exportable: !album.folder && cat.album_count(album.id) > 0,
                ordered: album.folder && cat.album_children_are_ordered(Some(album.id)),
            }
        })
        .collect();
    entries.sort_by_key(|entry| entry.id);
    let top = kids.get(&None).map_or_else(Vec::new, |list| list.iter().map(|album| album.id.0).collect());
    let selected = match session.source {
        LibrarySource::Album(id) => cat.album(id).filter(|album| !album.folder).map(|album| album.id.0),
        _ => None,
    };
    let mut out = AlbumSnapshot {
        library: session.library_generation(),
        top,
        entries,
        selected,
        target: target.map(|id| id.0),
        open_to: Vec::new(),
        root_ordered: cat.album_children_are_ordered(None),
    };
    out.open_to = reveal_folders(&out, reveal);
    out
}

/// Minimal album hierarchy for drop placement when counts and display text are unnecessary.
pub fn topology(session: &Session) -> AlbumSnapshot {
    let cat = &session.catalog;
    let kids = cat.album_children_by_parent();
    let mut entries: Vec<AlbumEntry> = cat
        .albums()
        .map(|album| AlbumEntry {
            id: album.id.0,
            parent: album.parent.map(|id| id.0),
            name: album.name.clone(),
            folder: album.folder,
            smart: album.is_smart(),
            quick: album.quick,
            count: None,
            photos: Vec::new().into(),
            children: kids.get(&Some(album.id)).map_or_else(Vec::new, |list| list.iter().map(|child| child.id.0).collect()),
            target: false,
            problems: false,
            tip: None,
            exportable: false,
            ordered: false,
        })
        .collect();
    entries.sort_by_key(|entry| entry.id);
    AlbumSnapshot {
        library: session.library_generation(),
        top: kids.get(&None).map_or_else(Vec::new, |list| list.iter().map(|album| album.id.0).collect()),
        entries,
        ..Default::default()
    }
}

fn album(session: &Session, id: u64) -> Result<&Album, String> {
    session.catalog.album(AlbumId(id)).ok_or_else(|| format!("no album {id}"))
}

/// Whether the selection contains only Local photos (so album actions are disabled).
pub fn local_only_selection(session: &Session) -> bool {
    let ids = &session.selection.ids;
    !ids.is_empty() && ids.iter().all(|id| session.catalog.photo(*id).is_some_and(|photo| photo.local))
}

/// Classify the photos currently dragged from the grid.
pub fn photo_drag(session: &Session, ids: &[u64]) -> AlbumPhotoDrag {
    let library_count = ids.iter().filter(|id| session.catalog.photo(PhotoId(**id)).is_some_and(|photo| !photo.local)).count();
    let local_only = !ids.is_empty() && ids.iter().all(|id| session.catalog.photo(PhotoId(*id)).is_some_and(|photo| photo.local));
    AlbumPhotoDrag { ids: ids.to_vec(), library_count, local_only }
}

/// Cameras and cards offered by an album's Import submenu.
pub fn devices() -> Vec<AlbumDevice> {
    lightcraft_engine::devices::devices().into_iter().map(|device| AlbumDevice { name: device.name, path: device.path }).collect()
}

/// The registered command for opening an album from the sidebar.
pub fn source_command(session: &Session, snapshot: &AlbumSnapshot, id: u64) -> Result<Command, String> {
    check_library_generation(session, snapshot.library)?;
    let album = album(session, id)?;
    if album.folder {
        return Err("album folders hold no photos".into());
    }
    Ok(("library.source", json!({"kind": "album", "id": id})))
}

/// The registered command for dropping a dragged album on a row.
pub fn drop_command(session: &Session, snapshot: &AlbumSnapshot, dragged: u64, drop: AlbumDrop) -> Result<Command, String> {
    check_library_generation(session, snapshot.library)?;
    album(session, dragged)?;
    let current = topology(session);
    match drop {
        AlbumDrop::Into(folder) => {
            if !can_drop_album(&current, dragged, Some(folder)) {
                return Err("that album cannot move there".into());
            }
            Ok(("album.move", json!({"id": dragged, "parent": folder})))
        }
        AlbumDrop::Place { parent, before, .. } => reorder_command(&current, dragged, parent, before),
    }
}

fn reorder_command(current: &AlbumSnapshot, dragged: u64, parent: Option<u64>, before: Option<u64>) -> Result<Command, String> {
    album_entry(current, dragged)?;
    if let Some(parent) = parent {
        let folder = album_entry(current, parent)?;
        if !folder.folder || is_within(current, parent, dragged) {
            return Err("that album cannot move there".into());
        }
    }
    if let Some(before) = before {
        album_entry(current, before)?;
    }
    Ok(("album.reorder", json!({"id": dragged, "parent": parent, "before": before})))
}

fn album_entry(snapshot: &AlbumSnapshot, id: u64) -> Result<&AlbumEntry, String> {
    snapshot.entry(id).ok_or_else(|| format!("no album {id}"))
}

/// The registered command for dropping a dragged album on the Albums header (top level).
pub fn top_level_drop_command(session: &Session, snapshot: &AlbumSnapshot, dragged: u64) -> Result<Command, String> {
    check_library_generation(session, snapshot.library)?;
    album(session, dragged)?;
    let current = topology(session);
    if !can_drop_album(&current, dragged, None) {
        return Err("the album is already at the top level".into());
    }
    Ok(("album.move", json!({"id": dragged, "parent": null})))
}

/// The registered command for adding photos (or the current selection) to an album.
pub fn add_photos_command(session: &Session, snapshot: &AlbumSnapshot, album_id: u64, ids: Option<&[u64]>) -> Result<Command, String> {
    check_library_generation(session, snapshot.library)?;
    let album = album(session, album_id)?;
    if album.folder || album.is_smart() {
        return Err("only a regular album can take photos".into());
    }
    let mut params = json!({"id": album_id});
    if let Some(ids) = ids {
        params["ids"] = json!(ids);
    }
    Ok(("album.addPhotos", params))
}

/// What an Albums context-menu action asks the host to run.
#[derive(Clone, Debug, PartialEq)]
pub enum AlbumPlan {
    Commands(Vec<Command>),
    Rename { id: u64, name: String },
}

/// Validate and map an Albums context-menu action.
pub fn menu_plan(session: &Session, snapshot: &AlbumSnapshot, action: &AlbumMenuAction) -> Result<AlbumPlan, String> {
    check_library_generation(session, snapshot.library)?;
    match action {
        AlbumMenuAction::New { parent, kind } => {
            let folder = album(session, *parent)?;
            if !folder.folder {
                return Err("new albums can only be created in a folder".into());
            }
            let command = match kind {
                NewAlbumKind::Album => "dialog.newAlbum",
                NewAlbumKind::SmartAlbum => "dialog.smartAlbum",
                NewAlbumKind::SmartAlbumFromFilter => "dialog.newSmartAlbum",
                NewAlbumKind::Folder => "dialog.newFolder",
            };
            Ok(AlbumPlan::Commands(vec![(command, json!({"parent": parent}))]))
        }
        AlbumMenuAction::SortContents { parent } => {
            let folder = album(session, *parent)?;
            if !folder.folder {
                return Err("only a folder holds ordered albums".into());
            }
            Ok(AlbumPlan::Commands(vec![("album.sort", json!({"parent": parent}))]))
        }
        AlbumMenuAction::AddSelectedPhotos { id } => {
            let album = album(session, *id)?;
            if album.folder || album.is_smart() {
                return Err("only a regular album can take photos".into());
            }
            if local_only_selection(session) {
                return Err("Albums hold library photos: Add to My Photos first".into());
            }
            Ok(AlbumPlan::Commands(vec![("album.addPhotos", json!({"id": id}))]))
        }
        AlbumMenuAction::SetTarget { id } => {
            let target = match id {
                Some(id) => {
                    let album = album(session, *id)?;
                    if album.folder || album.is_smart() {
                        return Err("only a regular album can be the target".into());
                    }
                    if album.quick { Value::Null } else { json!(id) }
                }
                None => Value::Null,
            };
            Ok(AlbumPlan::Commands(vec![("album.setTarget", json!({"id": target}))]))
        }
        AlbumMenuAction::ClearQuick { id } => {
            let album = album(session, *id)?;
            if !album.quick {
                return Err("that album is not the Quick Collection".into());
            }
            Ok(AlbumPlan::Commands(vec![("album.clearQuick", json!({}))]))
        }
        AlbumMenuAction::EditSmart { id } => {
            if !album(session, *id)?.is_smart() {
                return Err("that album is not a smart album".into());
            }
            Ok(AlbumPlan::Commands(vec![("dialog.smartAlbum", json!({"id": id}))]))
        }
        AlbumMenuAction::UpdateRulesFromFilter { id } => {
            if !album(session, *id)?.is_smart() {
                return Err("that album is not a smart album".into());
            }
            Ok(AlbumPlan::Commands(vec![("album.setRules", json!({"id": id, "fromView": true}))]))
        }
        AlbumMenuAction::Export { id } => {
            let album = album(session, *id)?;
            if album.folder || session.catalog.album_count(album.id) == 0 {
                return Err("this album has no photos to export".into());
            }
            Ok(AlbumPlan::Commands(vec![
                ("library.source", json!({"kind": "album", "id": id})),
                ("library.selectAll", json!({})),
                ("dialog.export", json!({})),
            ]))
        }
        AlbumMenuAction::ExportWithPreset { id, preset } => {
            let album = album(session, *id)?;
            if album.folder || session.catalog.album_count(album.id) == 0 {
                return Err("this album has no photos to export".into());
            }
            if !session.all_export_presets().iter().any(|(candidate, _)| candidate.name == *preset) {
                return Err(format!("no export preset “{preset}”"));
            }
            Ok(AlbumPlan::Commands(vec![
                ("library.source", json!({"kind": "album", "id": id})),
                ("library.selectAll", json!({})),
                ("app.export", json!({"preset": preset, "background": true})),
            ]))
        }
        AlbumMenuAction::Import { id, kind } => {
            let album = album(session, *id)?;
            if album.folder || album.is_smart() {
                return Err("import can only be aimed at a regular album".into());
            }
            let command = match kind {
                AlbumImportKind::Photos => "file.addPhotos",
                AlbumImportKind::Folder => "file.addFolder",
            };
            Ok(AlbumPlan::Commands(vec![(command, json!({"album": id}))]))
        }
        AlbumMenuAction::ImportDevice { id, path } => {
            let album = album(session, *id)?;
            if album.folder || album.is_smart() {
                return Err("import can only be aimed at a regular album".into());
            }
            Ok(AlbumPlan::Commands(vec![("file.addFromDevice", json!({"path": path, "album": id}))]))
        }
        AlbumMenuAction::Move { id, parent } => {
            let album = album(session, *id)?;
            if album.parent.map(|p| p.0) == *parent {
                return Err("the album is already there".into());
            }
            let current = topology(session);
            if let Some(parent) = parent {
                let folder = album_entry(&current, *parent)?;
                if !folder.folder || is_within(&current, *parent, *id) {
                    return Err("that album cannot move there".into());
                }
            }
            Ok(AlbumPlan::Commands(vec![("album.move", json!({"id": id, "parent": parent}))]))
        }
        AlbumMenuAction::Rename { id, name } => {
            album(session, *id)?;
            Ok(AlbumPlan::Rename { id: *id, name: name.clone() })
        }
        AlbumMenuAction::Delete { id } => {
            album(session, *id)?;
            Ok(AlbumPlan::Commands(vec![("album.delete", json!({"id": id}))]))
        }
    }
}

/// Values of an `album.addPhotos` result, for the host's localized confirmation message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AlbumAddSummary {
    pub added: u64,
    pub skipped: u64,
}

pub fn added_summary(value: &Value) -> AlbumAddSummary {
    AlbumAddSummary {
        added: value.get("added").and_then(Value::as_u64).unwrap_or(0),
        skipped: value.get("skipped").and_then(Value::as_u64).unwrap_or(0),
    }
}
