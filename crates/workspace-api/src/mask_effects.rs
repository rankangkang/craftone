//! Immutable mask-effect preset models and typed requests.
//!
//! The runtime converts these models into registered commands and the independent UI emits
//! only these actions. Nothing here knows engine settings, egui or the session.
use crate::PhotoRef;

/// A slider's label in the effect lists (the colour tint's hue and saturation are one "Color").
pub fn field_label(k: &str) -> &'static str {
    match k {
        "curves" => "Mask Curve",
        "lens_blur" => "Lens Blur",
        "zone_blacks" => "Blacks EV",
        "zone_shadows" => "Shadows EV",
        "zone_midtones" => "Midtones EV",
        "zone_highlights" => "Highlights EV",
        "zone_whites" => "Whites EV",
        "color_hue" | "color_sat" => "Color",
        _ => crate::masking::LOCAL.iter().find(|s| s.id == k).map_or("", |s| s.label),
    }
}

/// An effect's name as shown: runs of spaces collapsed.
pub fn display_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One already-shaped part of an effect summary: a translatable label and its formatted value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectSummaryPart {
    pub label: &'static str,
    pub value: String,
}

/// Join summary parts using a caller's label resolution (the host's translation catalog).
pub fn format_summary(parts: &[EffectSummaryPart], mut label: impl FnMut(&str) -> String) -> String {
    let text = parts
        .iter()
        .map(|part| {
            let name = label(part.label);
            if part.value.is_empty() { name } else { format!("{name} {}", part.value) }
        })
        .collect::<Vec<_>>()
        .join(" · ");
    text.replace('-', "−")
}

/// One preset as the Effect menu and manager show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectEntry {
    pub name: String,
    pub display_name: String,
    pub group: String,
    pub favorite: bool,
    pub summary_parts: Vec<EffectSummaryPart>,
    pub summary: String,
    pub extra_unmapped: Vec<String>,
}

/// One menu-order group of presets. The empty group name is the ungrouped section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectGroup {
    pub name: String,
    pub entries: Vec<EffectEntry>,
}

/// One visible row of the searchable Effect menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectMenuRow {
    pub section: String,
    pub widget: String,
    pub entry: EffectEntry,
    pub favorite_copy: bool,
}

/// Where an Effect menu application goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectApplyTarget {
    Mask,
    AllMasks,
    SelectedPhotos,
}

/// The selected mask's Effect menu snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectMenuModel {
    pub library: u64,
    pub photo: PhotoRef,
    pub mask: u32,
    pub active_mask_name: String,
    pub matching_effect: Option<String>,
    pub last_applied: Option<String>,
    pub groups: Vec<EffectGroup>,
    pub favorites: Vec<EffectEntry>,
    /// Non-empty groups in menu order, followed by `""` for None.
    pub move_groups: Vec<String>,
    pub mask_count: usize,
    pub selection_count: usize,
    pub multi_photo_selected: bool,
    pub has_effects: bool,
    pub can_import: bool,
    pub can_export: bool,
}

impl EffectMenuModel {
    /// The visible rows for `query`: favorites first when the query is empty, then menu-order groups.
    pub fn menu_rows(&self, query: &str) -> Vec<EffectMenuRow> {
        let q = query.trim().to_lowercase();
        let hit = |e: &EffectEntry| q.is_empty() || e.name.to_lowercase().contains(&q) || e.group.to_lowercase().contains(&q);
        let mut rows = Vec::new();
        if q.is_empty() {
            rows.extend(self.favorites.iter().cloned().map(|entry| EffectMenuRow {
                section: "★ Favorites".to_string(),
                widget: format!("maskEffectFav:{}", entry.name),
                entry,
                favorite_copy: true,
            }));
        }
        for group in &self.groups {
            for entry in group.entries.iter().filter(|entry| hit(entry)) {
                rows.push(EffectMenuRow {
                    section: group.name.clone(),
                    widget: format!("maskEffect:{}", entry.name),
                    entry: entry.clone(),
                    favorite_copy: false,
                });
            }
        }
        rows
    }

    pub fn entry(&self, name: &str) -> Option<&EffectEntry> {
        self.groups.iter().flat_map(|group| group.entries.iter()).find(|entry| entry.name == name)
    }
}

/// Typed requests from the Effect menu and its row context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectMenuAction {
    Apply { name: String, target: EffectApplyTarget },
    HoverPreview { name: String },
    ResetSliders,
    OpenSave,
    Update { name: String },
    OpenManage,
    Import,
    Export,
    RenamePrompt { name: String },
    Duplicate { name: String },
    SetFavorite { names: Vec<String>, favorite: bool },
    MoveToGroup { names: Vec<String>, group: String },
    NewGroupPrompt { names: Vec<String> },
    ConfirmDelete { names: Vec<String> },
}

/// The host's current brush preferences, in the app's existing units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectBrush {
    pub size: f32,
    pub feather: f32,
    pub flow: f32,
    pub density: f32,
    pub auto_mask: bool,
}

/// One checklist row of the New Effect Preset dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveFieldItem {
    pub field: String,
    pub label: &'static str,
    pub changed: bool,
}

/// The New Effect Preset dialog's data snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveEffectModel {
    pub library: u64,
    pub photo: Option<PhotoRef>,
    pub mask: Option<u32>,
    pub active_mask_name: Option<String>,
    /// Existing group names in `menu_order` order (`""` is ungrouped).
    pub groups: Vec<String>,
    pub checklist: Vec<SaveFieldItem>,
}

impl SaveEffectModel {
    pub fn all_fields(&self) -> Vec<String> {
        self.checklist.iter().map(|item| item.field.clone()).collect()
    }

    pub fn changed_fields(&self) -> Vec<String> {
        self.checklist.iter().filter(|item| item.changed).map(|item| item.field.clone()).collect()
    }

    pub fn validate(&self, request: &SaveEffectRequest) -> Result<(), SaveEffectError> {
        if request.name.trim().is_empty() {
            Err(SaveEffectError::MissingName)
        } else if request.fields.is_empty() {
            Err(SaveEffectError::NoFields)
        } else {
            Ok(())
        }
    }
}

/// The New Effect Preset draft submitted by the dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveEffectRequest {
    pub name: String,
    pub group: String,
    pub fields: Vec<String>,
    pub amount: bool,
    pub brush: Option<EffectBrush>,
}

/// Typed Save Effect submissions.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveEffectAction {
    Submit(SaveEffectRequest),
}

/// Validation failures the host localises before showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveEffectError {
    MissingName,
    NoFields,
    Stale,
}

impl SaveEffectError {
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::MissingName => "Name the preset",
            Self::NoFields => "Choose at least one setting to include",
            Self::Stale => "The editing target has changed",
        }
    }
}

/// The Manage Effect Presets window's data snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageEffectsModel {
    pub library: u64,
    pub photo: Option<PhotoRef>,
    pub active_mask: Option<u32>,
    pub active_mask_name: Option<String>,
    pub groups: Vec<EffectGroup>,
    /// Group names in menu order, including `""` when ungrouped presets exist.
    pub group_names: Vec<String>,
    pub total: usize,
    pub export_enabled: bool,
}

impl ManageEffectsModel {
    pub fn has_active_mask(&self) -> bool {
        self.active_mask.is_some()
    }

    pub fn all_entries(&self) -> impl Iterator<Item = &EffectEntry> {
        self.groups.iter().flat_map(|group| group.entries.iter())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.all_entries().any(|entry| entry.name == name)
    }

    pub fn entry(&self, name: &str) -> Option<&EffectEntry> {
        self.all_entries().find(|entry| entry.name == name)
    }

    pub fn all_favorites(&self, names: &[String]) -> bool {
        !names.is_empty() && names.iter().all(|name| self.entry(name).is_some_and(|entry| entry.favorite))
    }
}

/// Typed Manage Effect Presets actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManageEffectsAction {
    Select { names: Vec<String> },
    Rename { name: String, to: String },
    SetFavorite { names: Vec<String>, favorite: bool },
    Duplicate { name: String },
    Update { name: String, mask: u32 },
    Apply { name: String, mask: u32 },
    MoveToGroup { names: Vec<String>, group: String },
    NewGroup { names: Vec<String>, group: String },
    ConfirmDelete { names: Vec<String> },
    Export { names: Vec<String> },
}
