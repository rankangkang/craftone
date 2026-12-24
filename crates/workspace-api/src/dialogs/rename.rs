//! Rename dialog display rows, presets, and pure person-plan contract.

pub const RENAME_PREVIEW_ROWS: usize = 6;

pub const PRESET_LABELS: [(&str, &str); 4] =
    [("Name", "{name}"), ("Date–Name", "{date}_{name}"), ("Title–Seq", "{title}-{seq:3}"), ("Custom–Seq", "Photo-{seq:3}")];

pub const BLOCK_EMPTY: &str = "Type a name";
pub const BLOCK_INVALID: &str = "A name is at most 200 characters, without control characters";
pub const BLOCK_MISSING: &str = "No person by that name";
pub const BLOCK_SAME: &str = "That is already their name";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamePreviewRow {
    pub id: u64,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersonRenamePlan {
    pub faces: usize,
    pub needs_merge: bool,
    pub block: Option<&'static str>,
}
