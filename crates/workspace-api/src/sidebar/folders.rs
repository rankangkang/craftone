//! Catalog folders: neutral tree snapshot, drop counts and typed menu intents.
use std::sync::Arc;

use crate::Label;

/// Removed, the Folders choice whose rows above were last opened opens again.
pub const LIBFOLDER_REVEALED: &str = "libfolder-revealed";
/// How long photos dragged over a closed Folders row wait before it opens.
pub const SPRING_OPEN_SECONDS: f64 = 0.7;

/// One folder row in the library's folder tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderNode {
    pub name: String,
    pub path: String,
    /// Catalog folder identity (`folder_key`), used for expansion and selection.
    pub key: String,
    /// Last names, as context-menu titles show the folder.
    pub path_label: String,
    pub count: usize,
    pub own: usize,
    pub volume: bool,
    pub selectable: bool,
    pub label: Option<Label>,
    pub children: Vec<FolderNode>,
}

impl FolderNode {
    pub fn row_id(&self) -> String {
        format!("libfolder:{}", self.path)
    }

    pub fn open_id(&self) -> String {
        format!("libfolder-open:{}", self.key)
    }
}

/// The library folder tree for one library generation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderSnapshot {
    pub library: u64,
    pub nodes: Arc<[FolderNode]>,
    pub selection: FolderSelection,
}

impl FolderSnapshot {
    pub fn node(&self, path: &str) -> Option<&FolderNode> {
        folder_row_of(&self.nodes, path)
    }
}

/// The current folder choice and which ancestors should open to reveal it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderSelection {
    pub selected_key: Option<String>,
    pub chosen_key: Option<String>,
    pub reveal_open: Vec<String>,
}

/// A path split into the part `..` can't climb above, the names below it and whether it is
/// absolute. Kept lexical and toolkit-free so the sidebar and runtime agree on folder identity.
struct SplitPath {
    prefix: String,
    parts: Vec<String>,
    absolute: bool,
}

fn split_path(path: &str, lower_drive: bool) -> SplitPath {
    let mut s = path.replace('\\', "/");
    if let Some(rest) = s.strip_prefix("//?/").or_else(|| s.strip_prefix("//./")) {
        s = match rest.strip_prefix("UNC/") {
            Some(unc) => format!("//{unc}"),
            None => rest.to_string(),
        };
    }
    let (prefix, rest) = if let Some(unc) = s.strip_prefix("//").filter(|u| !u.is_empty() && !u.starts_with('/')) {
        let mut segs = unc.split('/').filter(|x| !x.is_empty());
        let (server, share) = (segs.next().unwrap_or(""), segs.next().unwrap_or(""));
        (format!("//{server}/{share}"), segs.collect::<Vec<_>>().join("/"))
    } else if let (true, Some(drive), Some(rest)) = (matches!(s.as_bytes(), [a, b':', ..] if a.is_ascii_alphabetic()), s.get(..2), s.get(2..)) {
        (if lower_drive { drive.to_ascii_lowercase() } else { drive.to_string() }, rest.to_string())
    } else {
        (String::new(), s.clone())
    };
    let absolute = rest.starts_with('/') || !prefix.is_empty();
    let mut parts: Vec<String> = Vec::new();
    for c in rest.split('/') {
        match c {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| p != "..") => {
                parts.pop();
            }
            ".." if absolute => {}
            c => parts.push(c.to_string()),
        }
    }
    SplitPath { prefix, parts, absolute }
}

/// A folder path's identity, matching the catalog's lexical spelling rules (no file-system
/// access): both separators, repeated and trailing separators, `.` and `..`, Windows verbatim
/// prefixes and drive-letter case; Windows also folds names to lower case.
pub fn folder_key(path: &str) -> String {
    let SplitPath { prefix, parts, absolute } = split_path(path, true);
    let key = if absolute { format!("{prefix}/{}", parts.join("/")) } else { parts.join("/") };
    if cfg!(windows) { key.to_lowercase() } else { key }
}

/// Whether two paths name the same folder, however they are spelled.
pub fn same_folder(a: &str, b: &str) -> bool {
    a == b || folder_key(a) == folder_key(b)
}

/// Whether `path` is `root` or lies inside it, however either is spelled.
pub fn folder_within(path: &str, root: &str) -> bool {
    key_within(&folder_key(path), &folder_key(root))
}

/// A folder named by its last two names (`photos/travel`), so two folders called `travel` are
/// told apart; the path itself when it has no names (`/`).
pub fn folder_label(path: &str) -> String {
    let names: Vec<&str> = path.split(['/', '\\']).filter(|n| !n.is_empty()).collect();
    if names.is_empty() { path.to_string() } else { names.iter().skip(names.len().saturating_sub(2)).copied().collect::<Vec<_>>().join("/") }
}

/// The Folders row that stands for folder `dir`, however it is spelled. `None` when no row is
/// that folder. Only the rows that hold `dir` are followed, and the tree is bounded in depth.
pub fn folder_row_of<'a>(tree: &'a [FolderNode], dir: &str) -> Option<&'a FolderNode> {
    tree.iter()
        .filter(|n| folder_within(dir, &n.path))
        .find_map(|n| if same_folder(&n.path, dir) { Some(n) } else { folder_row_of(&n.children, dir) })
}

/// The row key of the selectable Folders row for `path`, if one exists.
pub fn selected_folder_key(nodes: &[FolderNode], path: &str) -> Option<String> {
    fn find(nodes: &[FolderNode], path: &str) -> Option<String> {
        nodes.iter().find_map(|n| if n.selectable && same_folder(&n.path, path) { Some(n.row_id()) } else { find(&n.children, path) })
    }
    find(nodes, path)
}

/// Keys of the Folders rows above `chosen`, parents first, so the chosen folder can show in place.
pub fn reveal_folder_keys(nodes: &[FolderNode], chosen: &str) -> Vec<String> {
    fn walk(nodes: &[FolderNode], chosen: &str, out: &mut Vec<String>) {
        for n in nodes {
            if folder_within(chosen, &n.path) && !same_folder(chosen, &n.path) {
                out.push(n.key.clone());
                walk(&n.children, chosen, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(nodes, chosen, &mut out);
    out
}

/// Resolve the active Folders row, chosen folder and reveal ancestors for one library frame.
pub fn folder_selection(nodes: &[FolderNode], chosen: Option<&str>, selected: Option<&str>) -> FolderSelection {
    let chosen_key = chosen.map(folder_key).filter(|key| !key.is_empty());
    let selected_key = selected.and_then(|path| selected_folder_key(nodes, path));
    let reveal_open = chosen_key.as_deref().map(|path| reveal_folder_keys(nodes, path)).unwrap_or_default();
    FolderSelection { selected_key, chosen_key, reveal_open }
}

/// The node Synchronize Folder… of a Local folder `path` works on, with the name its dialog
/// shows: the Folders row for that very folder, else (a folder above rows) the folder itself, as
/// a folder holding other folders. `None` when no library photo lies in `path` or inside it.
pub fn library_node_for(tree: &[FolderNode], path: &str) -> Option<(FolderNode, String)> {
    fn exact<'a>(tree: &'a [FolderNode], path: &str) -> Option<&'a FolderNode> {
        tree.iter().find_map(|n| if same_folder(&n.path, path) { Some(n) } else { exact(&n.children, path) })
    }
    fn any_inside(tree: &[FolderNode], path: &str) -> bool {
        tree.iter().any(|n| (n.count > 0 && folder_within(&n.path, path)) || any_inside(&n.children, path))
    }
    if let Some(n) = exact(tree, path).filter(|n| n.count > 0) {
        return Some((n.clone(), folder_label(&n.path)));
    }
    if !any_inside(tree, path) {
        return None;
    }
    let name = folder_file_name(path);
    let node = FolderNode {
        name: name.clone(),
        path: path.to_string(),
        key: folder_key(path),
        path_label: folder_label(path),
        count: 0,
        own: 0,
        volume: false,
        selectable: false,
        label: None,
        children: Vec::new(),
    };
    Some((node, name))
}

/// One photo of a folder drop that is present in the catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragPhoto {
    pub local: bool,
    pub is_file: bool,
    pub path: Option<String>,
    pub parent_key: Option<String>,
}

/// Photos being dragged from the grid, classified for folder moves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderPhotoDrag {
    pub ids: Vec<u64>,
    pub photos: Vec<DragPhoto>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderDropRefusal {
    CoversSeveralDisks,
    LocalPhoto,
    NoFile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderPhotoDrop {
    pub refusal: Option<FolderDropRefusal>,
    pub files_moved: usize,
    pub all_here: bool,
}

/// Whether `path` is a directory's key or lies inside the directory with key `root`.
pub fn key_within(path: &str, root: &str) -> bool {
    if root.is_empty() {
        return false;
    }
    let (path, root) = (path.trim_end_matches('/'), root.trim_end_matches('/'));
    path == root || path.strip_prefix(root).is_some_and(|rest| rest.starts_with('/'))
}

/// Classify a photo drop on a folder row from the files dragged and the folder's identity.
pub fn folder_photo_drop(node: &FolderNode, drag: &FolderPhotoDrag) -> FolderPhotoDrop {
    let refusal = if !node.selectable {
        Some(FolderDropRefusal::CoversSeveralDisks)
    } else if drag.photos.iter().any(|photo| photo.local) {
        Some(FolderDropRefusal::LocalPhoto)
    } else if drag.photos.iter().any(|photo| !photo.is_file) {
        Some(FolderDropRefusal::NoFile)
    } else {
        None
    };
    let mut seen = std::collections::HashSet::new();
    let mut files_moved = 0;
    for photo in &drag.photos {
        if photo.local || !photo.is_file {
            continue;
        }
        if photo.parent_key.as_deref() == Some(node.key.as_str()) {
            continue;
        }
        if let Some(path) = &photo.path
            && seen.insert(path.as_str())
        {
            files_moved += 1;
        }
    }
    let all_here = !drag.photos.is_empty() && drag.photos.iter().all(|photo| photo.is_file && photo.parent_key.as_deref() == Some(node.key.as_str()));
    FolderPhotoDrop { refusal, files_moved, all_here }
}

/// What a Folders context-menu choice asks the host to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderMenuAction {
    Rename { path: String, name: String, label: String },
    MoveFolder { path: String },
    NewFolder { parent: String, label: String },
    MoveSelectedPhotosHere { path: String, name: String },
    Reveal { path: String },
    SetLabel { path: String, label: Option<Label> },
    EditLabelNames,
    LocateMissing { within: String },
    Synchronize { path: String, name: String, disk: bool },
    RemoveFromLibrary { path: String, name: String, count: usize, disk: bool },
}

/// The canonical lower-case name of a colour label in commands/menus (`none` for no label).
pub fn label_param(label: Option<Label>) -> &'static str {
    match label {
        None => "none",
        Some(Label::Red) => "red",
        Some(Label::Yellow) => "yellow",
        Some(Label::Green) => "green",
        Some(Label::Blue) => "blue",
        Some(Label::Purple) => "purple",
    }
}

/// The five colour labels in menu order.
pub const LABELS: [Label; 5] = [Label::Red, Label::Yellow, Label::Green, Label::Blue, Label::Purple];

/// Whether Move Folder To… may run while a library switch waits for its folder dialog.
pub fn can_move_folder<'a>(pending: impl IntoIterator<Item = &'a str>) -> Result<(), String> {
    let pending: Vec<&str> = pending.into_iter().collect();
    for (command, label) in [("app.openLibrary", "Open Library…"), ("app.newLibrary", "New Library…")] {
        if pending.contains(&command) {
            return Err(format!("wait for {label} to finish before moving a folder"));
        }
    }
    Ok(())
}

/// The last path component, as the rename/create prompts show it.
pub fn folder_file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or_else(|| path.to_string(), |name| name.to_string_lossy().to_string())
}

/// What moving `n` photos into folder `name` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovedMessage<'a> {
    AlreadyIn(&'a str),
    Moved { count: u64, name: &'a str },
}

pub fn moved_message(n: u64, name: &str) -> MovedMessage<'_> {
    if n == 0 { MovedMessage::AlreadyIn(name) } else { MovedMessage::Moved { count: n, name } }
}

/// The folder name and parent label a “Created folder” message shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedFolder {
    pub name: String,
    pub parent: String,
}

pub fn created_folder(name: &str, parent: &str) -> CreatedFolder {
    CreatedFolder { name: folder_file_name(name), parent: parent.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(selectable: bool) -> FolderNode {
        FolderNode {
            name: "home".into(),
            path: "/pics/home".into(),
            key: "/pics/home".into(),
            path_label: "pics/home".into(),
            count: 1,
            own: 1,
            volume: false,
            selectable,
            label: None,
            children: Vec::new(),
        }
    }

    #[test]
    fn folder_drop_counts_unique_files_and_refuses_what_cannot_move() {
        let node = folder(true);
        let drag = FolderPhotoDrag {
            ids: vec![1, 2, 3],
            photos: vec![
                DragPhoto { local: false, is_file: true, path: Some("/pics/trip/a.jpg".into()), parent_key: Some("/pics/trip".into()) },
                DragPhoto { local: false, is_file: true, path: Some("/pics/trip/a.jpg".into()), parent_key: Some("/pics/trip".into()) },
                DragPhoto { local: false, is_file: true, path: Some("/pics/home/b.jpg".into()), parent_key: Some("/pics/home".into()) },
            ],
        };
        let drop = folder_photo_drop(&node, &drag);
        assert_eq!(drop.refusal, None);
        assert_eq!(drop.files_moved, 1);
        assert!(!drop.all_here);

        let local = FolderPhotoDrag {
            ids: vec![1],
            photos: vec![DragPhoto { local: true, is_file: true, path: Some("/pics/trip/a.jpg".into()), parent_key: Some("/pics/trip".into()) }],
        };
        assert_eq!(folder_photo_drop(&node, &local).refusal, Some(FolderDropRefusal::LocalPhoto));
        assert_eq!(folder_photo_drop(&folder(false), &drag).refusal, Some(FolderDropRefusal::CoversSeveralDisks));
        assert!(key_within("/a/b/c", "/a/b"));
        assert!(!key_within("/a/bc", "/a/b"));
    }

    #[test]
    fn move_text_distinguishes_already_there_from_moved() {
        assert_eq!(moved_message(0, "trip"), MovedMessage::AlreadyIn("trip"));
        assert_eq!(moved_message(2, "trip"), MovedMessage::Moved { count: 2, name: "trip" });
        assert_eq!(created_folder("/tmp/Shoot/New", "a/Shoot"), CreatedFolder { name: "New".into(), parent: "a/Shoot".into() });
    }
}
