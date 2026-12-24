//! Indexes for versions and history are only valid in their original revision.
use crate::PhotoRef;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub photo: PhotoRef,
    pub revision: u64,
}
#[derive(Clone, Debug)]
pub struct Version {
    pub name: String,
    pub created: String,
    pub auto: bool,
    pub current: bool,
}
#[derive(Clone, Debug)]
pub struct Step {
    pub label: String,
}
#[derive(Clone, Debug)]
pub struct Timeline {
    pub stamp: Stamp,
    pub history: Vec<Step>,
    pub earlier_edits: Vec<Step>,
    pub cursor: Option<usize>,
    pub versions: Vec<Version>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action<'a> {
    Create(Option<&'a str>),
    RestoreVersion(usize),
    Update(usize),
    Delete(usize),
    Restore(usize),
    Earlier(usize),
    Clear,
    BeforeStep(usize),
    BeforeVersion(usize),
    Copy { index: usize, history: bool },
}

#[derive(Clone, Debug)]
pub struct Profiles {
    pub title: String,
    pub tag: &'static str,
    pub imported: bool,
    pub entries: Vec<(String, String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileAction<'a> {
    Favorite(&'a str),
    Apply(&'a str, Option<u8>),
}

/// Untranslated preset labels. The UI resolves built-in names per language.
pub struct PresetOption {
    pub id: String,
    pub name: String,
    pub group: String,
    pub builtin: bool,
}
pub struct PresetMenu {
    pub library: u64,
    pub generation: u64,
    pub entries: Vec<PresetOption>,
}

#[derive(Clone, Debug)]
pub struct ProfileBrowser {
    pub stamp: Stamp,
    pub groups: Vec<Profiles>,
    pub favorites: Vec<String>,
    pub recent: Vec<(String, String)>,
    pub applied: String,
    pub applied_name: Option<String>,
    pub style: Option<(String, String)>,
    pub shown_size: (f64, f64),
}
#[derive(Clone, Debug)]
pub enum ProfileOperation {
    /// Choose from the menu using the registered command's default amount policy.
    Choose(String),
    Favorite(String),
    Apply(String),
}
#[derive(Clone, Debug)]
pub struct ProfileRequest {
    pub stamp: Stamp,
    pub operation: ProfileOperation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineOperation {
    Create,
    RestoreVersion(usize),
    Update(usize),
    Delete(usize),
    Restore(usize),
    Earlier(usize),
    Clear,
    BeforeStep(usize),
    BeforeVersion(usize),
    CopyVersion(usize),
    CopyStep(usize),
    Rename(usize),
    CreateFromStep(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimelineRequest {
    pub stamp: Stamp,
    pub operation: TimelineOperation,
}
