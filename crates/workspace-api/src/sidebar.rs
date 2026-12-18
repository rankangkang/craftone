//! Shared data for the left sidebar: rows, section placement, library sources, Albums, Folders,
//! Local, By Date and Keywords. Everything here is independent of the engine, catalog and UI
//! toolkit.
use std::borrow::Cow;
use std::sync::Arc;

pub use crate::keyword_list::KeywordNode;

pub mod albums;
pub mod folders;
pub mod local;

pub use albums::{
    ALBUM_LEVEL, ALBUM_LISTS, AlbumDevice, AlbumDrop, AlbumEntry, AlbumImportKind, AlbumMenuAction, AlbumPhotoAction, AlbumPhotoDrag, AlbumSnapshot,
    HOVER_OPEN_SECS, NewAlbumKind, SCROLL_EDGE, SCROLL_MAX_SPEED, SIDEBAR_ALBUMS, album_drop_at, album_photo_action, auto_scroll_speed,
    can_drop_album, is_within, reveal_folders,
};
pub use folders::{
    CreatedFolder, DragPhoto, FolderDropRefusal, FolderMenuAction, FolderNode, FolderPhotoDrag, FolderPhotoDrop, FolderSelection, FolderSnapshot,
    LABELS, LIBFOLDER_REVEALED, MovedMessage, SPRING_OPEN_SECONDS, can_move_folder, created_folder, folder_file_name, folder_key,
    folder_label as path_label, folder_photo_drop, folder_row_of, folder_selection, folder_within, key_within, label_param as label_id,
    library_node_for, moved_message, reveal_folder_keys, same_folder, selected_folder_key,
};
pub use local::{
    HiddenPlace, LOCAL_BROWSE, LOCAL_RESTORE, LocalFolder, LocalMenuAction, LocalPlace, LocalPlaces, LocalSnapshot, SyncTarget, builtin_place_in,
    default_places, folder_label, local_places, local_places_with_unlisted, local_snapshot,
};

/// Keep the Library's pre-port 29 pt row rhythm.
pub const ROW_HEIGHT: f32 = 29.0;

/// The deepest a tree is followed: a catalog or disk that loops must not run away.
pub const MAX_DEPTH: usize = 64;

/// How far one level of a tree steps in while the panel has room.
pub const INDENT_STEP: f32 = 16.0;

/// The narrowest a level is drawn; past it the sidebar scrolls sideways instead.
pub const MIN_INDENT_STEP: f32 = 12.0;

/// Space above a section's header.
pub const SECTION_GAP: f32 = 10.0;

/// Height of a section's header.
pub const SECTION_HEADER: f32 = 34.0;

/// Height of the My Photos title.
pub const TITLE_HEIGHT: f32 = 44.0;

/// Temp-data key of the row the sidebar scrolls to this frame.
pub const SCROLL_TO_ROW: &str = "left-scroll-to-row";

/// Temp-data key of the exact laid-out row rectangle the outer scroll area reveals.
pub const REVEAL_RECT: &str = "left-reveal-rect";

const STEPS: [f32; 4] = [16.0, 14.0, 12.0, 10.0];
const MIN_NAME_ROOM: f32 = 80.0;

/// The template for a closed disclosure triangle's accessible name.
pub const EXPAND_NAME: &str = "Expand {name}";

/// The template for an open disclosure triangle's accessible name.
pub const COLLAPSE_NAME: &str = "Collapse {name}";

/// What a disclosure triangle is called: "Expand Travel" / "Collapse Travel".
pub fn disclosure_name(open: bool, name: &str, expand: &str, collapse: &str) -> String {
    let template = if open { collapse } else { expand };
    template.replace("{name}", name)
}

/// `text` on one line: line breaks become spaces.
pub fn one_line(text: &str) -> Cow<'_, str> {
    if text.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
        Cow::Owned(text.split(['\r', '\n', '\u{2028}', '\u{2029}']).map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" "))
    } else {
        Cow::Borrowed(text)
    }
}

/// A keyword row's hover text, on one line like the row's name.
pub fn keyword_tip(path: &str, has_children: bool) -> String {
    let path = one_line(path);
    if has_children { format!("{path} (includes the keywords below it)") } else { path.into_owned() }
}

/// The widest indent step at which a tree `steps` levels deep keeps room for its name and count.
/// When even the narrowest step does not fit, the sidebar scrolls sideways instead.
pub fn step_for(panel_w: f32, steps: usize, lead: f32, count_room: f32) -> f32 {
    if steps < 2 {
        return INDENT_STEP;
    }
    let room = panel_w - lead - MIN_NAME_ROOM - count_room;
    STEPS.into_iter().find(|step| *step >= MIN_INDENT_STEP && steps as f32 * *step <= room).unwrap_or(MIN_INDENT_STEP)
}

/// What was last said of a tree row (or of all the rows inside one), and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said {
    pub open: bool,
    pub at: u64,
}

/// The later of two sayings.
pub fn newest(a: Option<Said>, b: Option<Said>) -> Option<Said> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if b.at > a.at { b } else { a }),
        (a, b) => a.or(b),
    }
}

/// The typographic role of a sidebar row's label.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum SideRole {
    Body,
    BodyStrong,
    Title,
}

/// One row of a sidebar list.
#[derive(Clone, Debug, Hash)]
pub struct SideRow {
    /// The collection's key: unique in its list.
    pub key: String,
    /// What the control channel calls the row: `source:<id>`, `label:<id>`, `count:<id>`.
    pub id: String,
    pub label: String,
    /// What a screen reader says when it is not the label.
    pub spoken: Option<String>,
    pub icon: Option<&'static str>,
    pub count: Option<usize>,
    pub depth: usize,
    pub group: bool,
    pub open: bool,
    /// The label in the strong weight (a section's title).
    pub strong: bool,
    /// The type role of the label, when it is not the list's own.
    pub role: Option<SideRole>,
    /// Text for the count column that is not a count of photos.
    pub note: Option<String>,
    /// A second, smaller line under the label.
    pub detail: Option<String>,
    /// A colour label's premultiplied RGBA dot, before the count.
    pub mark: Option<[u8; 4]>,
    /// What resting on the row says.
    pub tip: Option<String>,
    /// The control-channel name of the row's disclosure triangle.
    pub toggle: Option<String>,
    /// Publish the row under the usual `source:`, `label:`, `count:` names.
    pub register: bool,
}

impl SideRow {
    pub fn new(id: impl Into<String>, icon: &'static str, label: impl Into<String>) -> Self {
        let id = id.into();
        SideRow {
            key: id.clone(),
            id,
            label: one_line(&label.into()).into_owned(),
            spoken: None,
            icon: Some(icon),
            count: None,
            depth: 0,
            group: false,
            open: false,
            strong: false,
            role: None,
            note: None,
            detail: None,
            mark: None,
            tip: None,
            toggle: None,
            register: true,
        }
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    pub fn spoken(mut self, spoken: impl Into<String>) -> Self {
        self.spoken = Some(spoken.into());
        self
    }

    pub fn no_icon(mut self) -> Self {
        self.icon = None;
        self
    }

    pub fn count(mut self, count: Option<usize>) -> Self {
        self.count = count;
        self
    }

    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    /// The row has rows inside it, `open` or not, and a triangle that says so.
    pub fn group(mut self, open: bool, toggle: impl Into<String>) -> Self {
        self.group = true;
        self.open = open;
        self.toggle = Some(toggle.into());
        self
    }

    pub fn strong(mut self) -> Self {
        self.strong = true;
        self
    }

    pub fn role(mut self, role: SideRole) -> Self {
        self.role = Some(role);
        self
    }

    pub fn note(mut self, note: Option<String>) -> Self {
        self.note = note;
        self
    }

    pub fn detail(mut self, detail: Option<String>) -> Self {
        self.detail = detail;
        self
    }

    pub fn mark(mut self, mark: Option<[u8; 4]>) -> Self {
        self.mark = mark;
        self
    }

    pub fn tip(mut self, tip: impl Into<String>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    pub fn unregistered(mut self) -> Self {
        self.register = false;
        self
    }

    pub fn label_role(&self) -> SideRole {
        if self.strong { self.role.unwrap_or(SideRole::BodyStrong) } else { SideRole::Body }
    }
}

/// What dragging a section's header carries through the framework's drag session.
#[derive(Clone, Copy, Debug)]
pub struct SectionDrag {
    pub section: &'static str,
    /// The drag began on the header pinned at the top of the sidebar.
    pub pinned: bool,
}

/// What dragging an album's (or folder's) row carries: its id.
#[derive(Clone, Copy, Debug)]
pub struct AlbumDrag(pub u64);

/// How a sidebar list is shown.
pub struct SideSpec<'a> {
    /// Keeps the list's id apart from the others.
    pub salt: &'a str,
    /// The list's accessible name.
    pub name: &'a str,
    /// The key of the row to show as the chosen one.
    pub selected: Option<&'a str>,
    pub show_counts: bool,
    /// The rows nest: indented by depth, with triangles for the groups.
    pub tree: bool,
    /// Build every row, whatever is in view.
    pub build_all: bool,
    /// A press on a row puts the keyboard focus on the list.
    pub focus_on_press: bool,
    /// Dragging a row drags this section (and says whether it began on the pinned header).
    pub section_drag: Option<SectionDrag>,
    /// Dragging a row drags the album or folder whose id ends its key.
    pub album_drag: bool,
}

impl<'a> SideSpec<'a> {
    pub fn new(salt: &'a str, name: &'a str, show_counts: bool) -> Self {
        SideSpec {
            salt,
            name,
            selected: None,
            show_counts,
            tree: true,
            build_all: false,
            focus_on_press: true,
            section_drag: None,
            album_drag: false,
        }
    }

    pub fn selected(mut self, key: Option<&'a str>) -> Self {
        self.selected = key;
        self
    }

    /// The row drags `section`: the drag is the framework's, so Escape and a lost press end it.
    pub fn section_drag(mut self, section: &'static str, pinned: bool) -> Self {
        self.section_drag = Some(SectionDrag { section, pinned });
        self
    }

    /// The rows drag albums and folders.
    pub fn album_drag(mut self) -> Self {
        self.album_drag = true;
        self
    }

    /// A press on a row leaves the keyboard focus where it was.
    pub fn keep_focus(mut self) -> Self {
        self.focus_on_press = false;
        self
    }

    pub fn flat(mut self) -> Self {
        self.tree = false;
        self
    }
}

/// A logical sidebar action, independent of the UI toolkit.
#[derive(Clone, Debug, PartialEq)]
pub enum SideEvent {
    /// A click or Enter on a row.
    Activate(String),
    /// A triangle (or a key) opened or closed a group.
    Open { key: String, open: bool },
    /// The row asked for its menu, at the pointer.
    Menu { key: String, at: [f32; 2] },
}

/// The logical events one sidebar pass reports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SideOutput {
    pub events: Vec<SideEvent>,
}

/// One sidebar section placed in the scroll content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedSection<S = &'static str> {
    pub section: S,
    pub top: f32,
    pub bottom: f32,
    /// Not folded: its rows (or its note that there are none) are drawn.
    pub open: bool,
    /// How many rows it lists at its top level.
    pub rows: usize,
}

/// Where a section dragged to `y` would go among the sections drawn: above the first one whose
/// middle is below `y` (`Some`), or after them all (`None`).
pub fn section_drop_before<S: Copy + PartialEq>(placed: &[PlacedSection<S>], y: f32) -> Option<S> {
    placed.iter().find(|p| y < (p.top + p.bottom) / 2.0).map(|p| p.section)
}

/// A section in the visibility / arrangement menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionMenuEntry<'a> {
    pub id: &'a str,
    /// Already translated for display.
    pub title: &'a str,
    pub hidden: bool,
    pub available: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
}

/// What a section menu item asks the host to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionMenuAction {
    Hide(String),
    Move { section: String, up: bool },
    Show { section: String, show: bool },
    Reset,
}

/// Where a section header was dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionDrop {
    pub section: String,
    pub before: Option<String>,
}

/// One of the fixed rows at the top of the left sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceKind {
    All,
    RecentlyAdded,
    Picks,
    Missing,
    RecentlyDeleted,
}

impl SourceKind {
    pub const ALL: [SourceKind; 5] =
        [SourceKind::All, SourceKind::RecentlyAdded, SourceKind::Picks, SourceKind::Missing, SourceKind::RecentlyDeleted];

    pub const fn id(self) -> &'static str {
        match self {
            SourceKind::All => "all",
            SourceKind::RecentlyAdded => "recentlyAdded",
            SourceKind::Picks => "picks",
            SourceKind::Missing => "missing",
            SourceKind::RecentlyDeleted => "recentlyDeleted",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            SourceKind::All => "All Photos",
            SourceKind::RecentlyAdded => "Recently Added",
            SourceKind::Picks => "Picks",
            SourceKind::Missing => "Missing Photos",
            SourceKind::RecentlyDeleted => "Recently Deleted",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            SourceKind::All => "image",
            SourceKind::RecentlyAdded => "clock",
            SourceKind::Picks => "flag",
            SourceKind::Missing => "folder",
            SourceKind::RecentlyDeleted => "trash",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }
}

/// A source row in the sidebar snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceRow {
    pub kind: SourceKind,
    pub count: Option<usize>,
}

/// Counts used by the Library sources.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SourceCounts {
    pub total: usize,
    pub picks: usize,
    pub deleted: usize,
    pub missing: usize,
}

/// The Library sources for one library generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSnapshot {
    pub library: u64,
    pub rows: Vec<SourceRow>,
    pub selected: Option<SourceKind>,
    /// A file in the missing set is on a temporary KDE runtime mount.
    pub kde_mount: bool,
}

impl SourceSnapshot {
    pub fn count(&self, kind: SourceKind) -> Option<usize> {
        self.rows.iter().find(|row| row.kind == kind).and_then(|row| row.count)
    }

    /// Show the KDE recovery note only while Missing Photos is open and has missing files.
    pub fn shows_kde_note(&self) -> bool {
        self.selected == Some(SourceKind::Missing) && self.kde_mount && self.count(SourceKind::Missing).is_some_and(|n| n > 0)
    }
}

/// One year of photos in the By Date tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateGroup {
    pub year: String,
    pub count: usize,
    /// `YYYY-MM` and counts, newest first.
    pub months: Vec<(String, usize)>,
    /// `YYYY-MM-DD` and counts, newest first.
    pub days: Vec<(String, usize)>,
}

/// The By Date tree for one library generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateSnapshot {
    pub library: u64,
    pub groups: Arc<[DateGroup]>,
    pub selected: Option<String>,
}

/// The date row a click asks to select or clear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateSelection {
    pub key: String,
    pub select: bool,
    /// Choosing a date row selects it from All Photos; clearing one leaves the source alone.
    pub browse_all: bool,
}

impl DateSnapshot {
    pub fn contains(&self, key: &str) -> bool {
        self.groups
            .iter()
            .any(|group| group.year == key || group.months.iter().any(|(month, _)| month == key) || group.days.iter().any(|(day, _)| day == key))
    }
}

/// Whether activating `key` selects or clears the date filter.
pub fn date_selection(selected: Option<&str>, key: &str) -> DateSelection {
    let select = selected != Some(key);
    DateSelection { key: key.to_owned(), select, browse_all: select }
}

/// The sidebar Keywords tree for one library generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeywordSnapshot {
    pub library: u64,
    pub nodes: Arc<[KeywordNode]>,
    pub selected: Option<String>,
}

impl KeywordSnapshot {
    /// The canonical path of a keyword matching `path`, whatever its case.
    pub fn find(&self, path: &str) -> Option<&str> {
        fn inside<'a>(nodes: &'a [KeywordNode], path: &str) -> Option<&'a str> {
            for node in nodes {
                if crate::keywords::same(&node.path, path) {
                    return Some(&node.path);
                }
                if let Some(found) = inside(&node.children, path) {
                    return Some(found);
                }
            }
            None
        }
        inside(&self.nodes, path)
    }
}

/// A keyword context-menu action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeywordMenuAction {
    AddToSelected(String),
    RemoveFromSelected(String),
    Rename(String),
    Merge(String),
    Delete(String),
}

/// What the sidebar Keywords view asks the host to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeywordEvent {
    Activate { path: String, selected: bool },
    Menu(KeywordMenuAction),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_tips_flatten_line_breaks() {
        let path = "Wedding|Bride\r\nGroom\u{2028}Guests\u{2029}Cake";
        for children in [false, true] {
            let tip = keyword_tip(path, children);
            assert!(!tip.contains(['\r', '\n', '\u{2028}', '\u{2029}']), "{tip:?}");
        }
    }

    #[test]
    fn date_selection_only_resets_the_source_when_selecting() {
        let on = date_selection(None, "2026");
        assert_eq!(on, DateSelection { key: "2026".into(), select: true, browse_all: true });
        let off = date_selection(Some("2026"), "2026");
        assert_eq!(off, DateSelection { key: "2026".into(), select: false, browse_all: false });
    }
}
