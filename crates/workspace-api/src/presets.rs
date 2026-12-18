//! Presets panel display model, pure ordering/search and typed requests.
use std::collections::BTreeMap;
use std::sync::Arc;

/// Long edge of preset thumbnails (px).
pub const THUMB_EDGE: usize = 128;
pub const AMOUNT_MIN: f64 = 0.0;
pub const AMOUNT_MAX: f64 = 200.0;
pub const AMOUNT_DEFAULT: f64 = 100.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetEntry {
    pub id: String,
    pub name: String,
    pub group: String,
    pub builtin: bool,
    pub favorite: bool,
}

/// One preset group as the panel lists it: indices into the panel's presets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetGroup {
    pub name: String,
    /// Holds a stock preset, even when user presets share its name.
    pub builtin: bool,
    /// Holds a user preset or was made by name (a Move to Group target).
    pub user: bool,
    /// The synthetic Favorites section on top.
    pub favorites: bool,
    /// Starred as a group: listed right after Favorites, before the other groups.
    pub pinned: bool,
    pub items: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetPanel {
    pub library: u64,
    pub generation: u64,
    pub entries: Arc<[PresetEntry]>,
    pub groups: Arc<[PresetGroup]>,
}

impl PresetPanel {
    pub fn entry(&self, index: usize) -> Option<&PresetEntry> {
        self.entries.get(index)
    }

    pub fn find(&self, id: &str) -> Option<&PresetEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn index(&self, id: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }

    pub fn has_user(&self) -> bool {
        self.entries.iter().any(|entry| !entry.builtin)
    }
}

/// The presets as the rows of a picker, in list order with a header wherever the group changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerRow {
    Header { group: String, builtin: bool },
    Preset(usize),
}

pub fn picker_rows(entries: &[PresetEntry]) -> Vec<PickerRow> {
    let mut rows = Vec::with_capacity(entries.len() + 16);
    let mut group: Option<&str> = None;
    for (index, entry) in entries.iter().enumerate() {
        if group != Some(entry.group.as_str()) {
            group = Some(&entry.group);
            rows.push(PickerRow::Header { group: entry.group.clone(), builtin: entry.builtin });
        }
        rows.push(PickerRow::Preset(index));
    }
    rows
}

/// The presets by group, with Favorites first and starred groups next, all other groups sorted
/// by name. Preset indices keep their original list order inside each group.
pub fn grouped(entries: &[PresetEntry], created_groups: &[String], favorite_groups: &[String]) -> Vec<PresetGroup> {
    let mut by_name: BTreeMap<&str, PresetGroup> = BTreeMap::new();
    for (index, preset) in entries.iter().enumerate() {
        let group = by_name.entry(&preset.group).or_insert_with(|| PresetGroup {
            name: preset.group.clone(),
            builtin: false,
            user: false,
            favorites: false,
            pinned: favorite_groups.iter().any(|name| name == &preset.group),
            items: Vec::new(),
        });
        group.builtin |= preset.builtin;
        group.user |= !preset.builtin;
        group.items.push(index);
    }
    for name in created_groups {
        let group = by_name.entry(name).or_insert_with(|| PresetGroup {
            name: name.clone(),
            builtin: false,
            user: true,
            favorites: false,
            pinned: favorite_groups.iter().any(|favorite| favorite == name),
            items: Vec::new(),
        });
        group.user = true;
    }
    let starred: Vec<usize> = entries.iter().enumerate().filter(|(_, preset)| preset.favorite).map(|(index, _)| index).collect();
    let favorites = (!starred.is_empty()).then(|| PresetGroup {
        name: "Favorites".into(),
        builtin: true,
        user: false,
        favorites: true,
        pinned: false,
        items: starred,
    });
    let (pinned, others): (Vec<_>, Vec<_>) = by_name.into_values().partition(|group| group.pinned);
    favorites.into_iter().chain(pinned).chain(others).collect()
}

/// Filter the grouped presets. The display callback resolves built-in names in the UI language.
pub fn search_groups(
    groups: &[PresetGroup],
    entries: &[PresetEntry],
    needle: &str,
    starred: bool,
    display: impl Fn(&str, bool) -> String,
) -> Vec<PresetGroup> {
    let needle = needle.trim().to_lowercase();
    let matches =
        |label: &str, builtin: bool| label.to_lowercase().contains(&needle) || (builtin && display(label, true).to_lowercase().contains(&needle));
    let mut results = Vec::new();
    for group in groups.iter().filter(|group| group.favorites == starred) {
        let mut found = group.clone();
        if !matches(&group.name, group.builtin) {
            found.items.retain(|&index| {
                entries.get(index).is_some_and(|preset| matches(&preset.name, preset.builtin) || (starred && matches(&preset.group, preset.builtin)))
            });
        }
        if !found.items.is_empty() {
            results.push(found);
        }
    }
    results
}

/// The rows `first..end` of a block of `n` rows `row_h` high starting at `top` that meet
/// the vertical viewport range.
pub fn rows_in_view(top: f32, row_h: f32, n: usize, visible_top: f32, visible_bottom: f32) -> (usize, usize) {
    if row_h <= 0.0 || !top.is_finite() || !visible_top.is_finite() || !visible_bottom.is_finite() {
        return (0, n);
    }
    let first = (((visible_top - top) / row_h).floor() as usize).min(n);
    let end = (((visible_bottom - top) / row_h).ceil() as usize).clamp(first, n);
    (first, end)
}

/// Centre-crop texture coordinates for an image of `texture` size in a rectangle of `area` size.
pub fn cover_uv(area: [f32; 2], texture: [f32; 2]) -> [f32; 4] {
    let image_aspect = texture[0].max(0.0) / texture[1].max(1.0);
    let area_aspect = area[0].max(0.0) / area[1].max(1.0);
    if image_aspect > area_aspect {
        let factor = area_aspect / image_aspect.max(f32::EPSILON);
        [(1.0 - factor) / 2.0, 0.0, (1.0 + factor) / 2.0, 1.0]
    } else {
        let factor = image_aspect / area_aspect.max(f32::EPSILON);
        [0.0, (1.0 - factor) / 2.0, 1.0, (1.0 + factor) / 2.0]
    }
}

/// The photo-and-selection state a preset command was drawn for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub library: u64,
    pub active: Option<u64>,
    pub selected: Arc<[u64]>,
    pub commits: u64,
}

impl Scope {
    pub fn new(library: u64, active: Option<u64>, selected: &[u64], commits: u64) -> Self {
        Self { library, active, selected: selected.into(), commits }
    }
}

/// The last preset applied to the current selection, shown beside the Amount slider.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    pub id: String,
    pub amount: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operation {
    Apply { id: String, amount: f64 },
    Amount { id: String, amount: f64 },
    Favorite { id: String, favorite: bool },
    Update { id: String },
    Rename { id: String, name: String },
    Move { id: String, group: String },
    Delete { id: String },
    CreateGroup { name: String },
    RenameGroup { name: String, to: String },
    FavoriteGroup { name: String, favorite: bool },
    DeleteGroup { name: String, expect: Option<Vec<String>> },
    Import,
    ExportUsers,
    ExportGroup { group: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub library: u64,
    pub generation: u64,
    pub scope: Scope,
    pub operation: Operation,
}

impl Request {
    pub fn new(library: u64, generation: u64, scope: Scope, operation: Operation) -> Self {
        Self { library, generation, scope, operation }
    }
}

/// Typed intents emitted by one Presets panel pass.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Apply { id: String, name: String },
    SetAmount { id: String, amount: f64 },
    Favorite { id: String, favorite: bool },
    Update { id: String, name: String },
    PromptRename { id: String, name: String },
    Move { id: String, group: String },
    PromptMoveNewGroup { id: String },
    PromptNewGroup,
    Delete { id: String },
    FavoriteGroup { group: String, favorite: bool },
    PromptRenameGroup { group: String },
    DeleteGroup { group: String, ids: Vec<String>, library: u64 },
    ExportGroup { group: String },
    ToggleThumbnails,
    Import,
    ExportUsers,
    OpenCreate,
    TogglePanel,
}
