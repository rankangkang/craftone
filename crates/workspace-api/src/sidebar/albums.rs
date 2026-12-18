//! Albums and smart albums: display snapshot, hierarchy rules, drop placement and menu intents.
use std::sync::Arc;

/// The sidebar's Albums list's salt; the Map view's own list has another.
pub const SIDEBAR_ALBUMS: &str = "albums";
/// Every list [`AlbumSnapshot`] is drawn for.
pub const ALBUM_LISTS: [&str; 2] = [SIDEBAR_ALBUMS, "map-albums"];
/// How far each level of the albums tree steps in.
pub const ALBUM_LEVEL: f32 = 16.0;
/// How close to the top or bottom edge a dragged item starts scrolling the sidebar.
pub const SCROLL_EDGE: f32 = 36.0;
/// The fastest the sidebar scrolls for a drag (points per second).
pub const SCROLL_MAX_SPEED: f32 = 700.0;
/// How long a dragged album must rest on a closed folder before it opens.
pub const HOVER_OPEN_SECS: f64 = 0.6;

/// How fast the sidebar scrolls (points per second, positive = down) for a dragged item with the
/// pointer at `y`, the visible part being `top..bottom`.
pub fn auto_scroll_speed(y: f32, top: f32, bottom: f32) -> f32 {
    let depth = |dist: f32| ((SCROLL_EDGE - dist) / SCROLL_EDGE).clamp(0.0, 1.0);
    SCROLL_MAX_SPEED * (depth(bottom - y) - depth(y - top))
}

/// One album or album folder in the sidebar tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumEntry {
    pub id: u64,
    pub parent: Option<u64>,
    pub name: String,
    pub folder: bool,
    pub smart: bool,
    pub quick: bool,
    /// Sidebar count, when known (smart-album counts can arrive asynchronously).
    pub count: Option<usize>,
    /// Manual album members, for photo-drop eligibility counts.
    pub photos: Arc<[u64]>,
    /// Direct children in the order the sidebar lists them.
    pub children: Vec<u64>,
    /// This album is the Quick Collection target (` +` suffix).
    pub target: bool,
    /// A smart album whose rules currently report problems.
    pub problems: bool,
    /// Already translated/already formatted tooltip text.
    pub tip: Option<String>,
    /// Export actions need at least one photo (direct catalog count, independent of async counts).
    pub exportable: bool,
    /// The folder's children were ordered by hand.
    pub ordered: bool,
}

impl AlbumEntry {
    pub fn icon(&self) -> &'static str {
        if self.folder {
            "folder"
        } else if self.smart {
            "sparkles"
        } else {
            "bookmark"
        }
    }

    pub fn row_id(&self) -> String {
        format!("{}:{}", if self.folder { "folder" } else { "album" }, self.id)
    }

    pub fn display_label(&self) -> String {
        let label = if self.target { format!("{} +", self.name) } else { self.name.clone() };
        if self.problems { format!("\u{26a0} {label}") } else { label }
    }
}

/// The Albums tree for one library generation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlbumSnapshot {
    pub library: u64,
    /// Top-level albums and folders, in order.
    pub top: Vec<u64>,
    pub entries: Vec<AlbumEntry>,
    /// The chosen album row (only regular/smart albums are sources).
    pub selected: Option<u64>,
    /// The resolved target album (`session.target_album`, else the Quick Collection).
    pub target: Option<u64>,
    /// Folders forced open this frame on the way down to a just-made album.
    pub open_to: Vec<u64>,
    /// Top-level children were ordered by hand.
    pub root_ordered: bool,
}

impl AlbumSnapshot {
    pub fn entry(&self, id: u64) -> Option<&AlbumEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Children of `parent` (`None`: the top level), in list order.
    pub fn children(&self, parent: Option<u64>) -> Vec<&AlbumEntry> {
        let ids = match parent {
            None => &self.top,
            Some(id) => self.entry(id).map_or(&[][..], |entry| entry.children.as_slice()),
        };
        ids.iter().filter_map(|id| self.entry(*id)).collect()
    }

    pub fn is_target(&self, id: u64) -> bool {
        self.target == Some(id)
    }

    /// Folders an album may move into (not itself or one of its own subfolders), sorted by name.
    pub fn move_targets(&self, id: u64) -> Vec<&AlbumEntry> {
        let mut folders: Vec<&AlbumEntry> = self.entries.iter().filter(|entry| entry.folder && !is_within(self, entry.id, id)).collect();
        folders.sort_by_key(|entry| entry.name.to_lowercase());
        folders
    }
}

/// Folders above `reveal`, forcing them open so a newly made album shows.
pub fn reveal_folders(snapshot: &AlbumSnapshot, reveal: Option<u64>) -> Vec<u64> {
    let mut out = Vec::new();
    let mut current = reveal.and_then(|id| snapshot.entry(id)).and_then(|entry| entry.parent);
    while let Some(id) = current.filter(|id| !out.contains(id) && out.len() < 64) {
        out.push(id);
        current = snapshot.entry(id).and_then(|entry| entry.parent);
    }
    out
}

/// Whether `id` is `ancestor` or lies inside it.
pub fn is_within(snapshot: &AlbumSnapshot, id: u64, ancestor: u64) -> bool {
    let mut current = Some(id);
    let mut guard = 0;
    while let Some(id) = current {
        if id == ancestor {
            return true;
        }
        current = snapshot.entry(id).and_then(|entry| entry.parent);
        guard += 1;
        if guard > 64 {
            break;
        }
    }
    false
}

/// Whether the album `dragged` may be dropped into `target` (`None`: the top level): a folder
/// other than where it already is, and not itself or something inside it.
pub fn can_drop_album(snapshot: &AlbumSnapshot, dragged: u64, target: Option<u64>) -> bool {
    let Some(dragged) = snapshot.entry(dragged) else { return false };
    match target {
        None => dragged.parent.is_some(),
        Some(target) => {
            snapshot.entry(target).is_some_and(|folder| folder.folder) && dragged.parent != Some(target) && !is_within(snapshot, target, dragged.id)
        }
    }
}

/// What dropping the dragged album on a row would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlbumDrop {
    /// Into the folder.
    Into(u64),
    /// Beside the row: in `parent`, before `before` (`None`: last of its kind).
    Place { parent: Option<u64>, before: Option<u64>, above: bool },
}

/// What dropping `dragged` at `frac` (0 = top edge, 1 = bottom edge) of the row of `target` does.
pub fn album_drop_at(snapshot: &AlbumSnapshot, dragged: u64, target: u64, frac: f32, expanded: bool) -> Option<AlbumDrop> {
    let target = snapshot.entry(target)?;
    let dragged_entry = snapshot.entry(dragged)?;
    let into = || can_drop_album(snapshot, dragged, Some(target.id)).then_some(AlbumDrop::Into(target.id));
    if dragged_entry.folder != target.folder {
        return if target.folder { into() } else { None };
    }
    if target.id == dragged {
        return None;
    }
    let after = frac >= if target.folder { 0.7 } else { 0.5 };
    if target.folder && frac >= 0.3 && (!after || expanded) {
        return into();
    }
    let parent = target.parent;
    if parent.is_some_and(|parent| is_within(snapshot, parent, dragged)) {
        return None;
    }
    let siblings = snapshot.children(parent);
    let at = siblings.iter().position(|entry| entry.id == target.id)?;
    let was = siblings.iter().position(|entry| entry.id == dragged);
    if !after {
        (was.map(|was| was + 1) != Some(at)).then_some(AlbumDrop::Place { parent, before: Some(target.id), above: true })
    } else {
        let next = siblings.iter().skip(at + 1).find(|entry| entry.id != dragged).filter(|entry| entry.folder == target.folder).map(|entry| entry.id);
        (was != Some(at + 1)).then_some(AlbumDrop::Place { parent, before: next, above: false })
    }
}

/// The photos currently dragged from the grid for an album row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlbumPhotoDrag {
    pub ids: Vec<u64>,
    pub library_count: usize,
    pub local_only: bool,
}

/// What releasing the dragged photos on an album would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlbumPhotoAction {
    /// All dragged photos are Local photos.
    RefuseLocalOnly,
    /// Nothing new can be added; `skipped` Local photos stay out.
    RefuseLocal { skipped: usize },
    /// Every library photo in the drag is already in the album.
    AlreadyIn,
    /// Add `fresh` photos; `already` were there already.
    Add { fresh: usize, already: usize },
}

/// Classify a photo drop on an album from its current members.
pub fn album_photo_action(album_photos: &[u64], drag: &AlbumPhotoDrag) -> AlbumPhotoAction {
    if drag.local_only {
        return AlbumPhotoAction::RefuseLocalOnly;
    }
    let library = drag.library_count.min(drag.ids.len());
    let local = drag.ids.len().saturating_sub(library);
    let there = album_photos.iter().filter(|id| drag.ids.contains(id)).count().min(library);
    let fresh = library.saturating_sub(there);
    if fresh == 0 {
        if local > 0 { AlbumPhotoAction::RefuseLocal { skipped: local } } else { AlbumPhotoAction::AlreadyIn }
    } else {
        AlbumPhotoAction::Add { fresh, already: there }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewAlbumKind {
    Album,
    SmartAlbum,
    SmartAlbumFromFilter,
    Folder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlbumImportKind {
    Photos,
    Folder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumDevice {
    pub name: String,
    pub path: String,
}

/// What an Albums context-menu choice asks the host to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlbumMenuAction {
    New { parent: u64, kind: NewAlbumKind },
    SortContents { parent: u64 },
    AddSelectedPhotos { id: u64 },
    SetTarget { id: Option<u64> },
    ClearQuick { id: u64 },
    EditSmart { id: u64 },
    UpdateRulesFromFilter { id: u64 },
    Export { id: u64 },
    ExportWithPreset { id: u64, preset: String },
    Import { id: u64, kind: AlbumImportKind },
    ImportDevice { id: u64, path: String },
    Move { id: u64, parent: Option<u64> },
    Rename { id: u64, name: String },
    Delete { id: u64 },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64, parent: Option<u64>, folder: bool, children: Vec<u64>) -> AlbumEntry {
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
    fn album_drop_placement_is_bounded_by_folders_and_the_top_level() {
        let snapshot = AlbumSnapshot {
            library: 1,
            top: vec![1, 3, 4],
            entries: vec![
                entry(1, None, true, vec![2]),
                entry(2, Some(1), false, Vec::new()),
                entry(3, None, false, Vec::new()),
                entry(4, None, false, Vec::new()),
            ],
            ..Default::default()
        };
        assert!(is_within(&snapshot, 2, 1));
        assert!(!can_drop_album(&snapshot, 1, Some(2)));
        assert_eq!(album_drop_at(&snapshot, 3, 1, 0.5, false), Some(AlbumDrop::Into(1)));
        assert_eq!(album_drop_at(&snapshot, 4, 3, 0.25, false), Some(AlbumDrop::Place { parent: None, before: Some(3), above: true }));
        assert_eq!(album_drop_at(&snapshot, 3, 4, 0.25, false), None, "already directly above the target");
        assert_eq!(album_drop_at(&snapshot, 3, 4, 0.75, false), Some(AlbumDrop::Place { parent: None, before: None, above: false }));
        assert_eq!(album_drop_at(&snapshot, 1, 4, 0.75, false), None, "folders are not placed among albums");
        assert!(!can_drop_album(&snapshot, 3, None), "a top-level album has nowhere to go");
    }

    #[test]
    fn photo_drop_counts_only_new_library_photos() {
        let drag = AlbumPhotoDrag { ids: vec![1, 2, 3, 4], library_count: 3, local_only: false };
        assert_eq!(album_photo_action(&[1], &drag), AlbumPhotoAction::Add { fresh: 2, already: 1 });
        let local = AlbumPhotoDrag { ids: vec![4], library_count: 0, local_only: true };
        assert_eq!(album_photo_action(&[], &local), AlbumPhotoAction::RefuseLocalOnly);
        let mixed = AlbumPhotoDrag { ids: vec![1, 4], library_count: 1, local_only: false };
        assert_eq!(album_photo_action(&[1], &mixed), AlbumPhotoAction::RefuseLocal { skipped: 1 });
    }

    #[test]
    fn auto_scroll_is_zero_in_the_middle_and_capped_at_the_edges() {
        let (top, bottom) = (100.0, 700.0);
        assert_eq!(auto_scroll_speed(400.0, top, bottom), 0.0);
        let down = auto_scroll_speed(bottom + 10.0, top, bottom);
        let up = auto_scroll_speed(top - 10.0, top, bottom);
        assert!(down > 0.0 && up < 0.0 && down <= SCROLL_MAX_SPEED && up >= -SCROLL_MAX_SPEED);
    }
}
