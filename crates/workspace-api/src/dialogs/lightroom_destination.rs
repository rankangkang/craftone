//! Lightroom catalog destination decisions, request validation and dialog draft.

use std::path::Path;

/// Where `file.importLightroom {into}` puts the catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    /// `"open"`: merge into the library open now.
    Open,
    /// `"new"`: a new library, opened before the import.
    New,
}

impl Destination {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "open" => Some(Destination::Open),
            "new" => Some(Destination::New),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Destination::Open => "open",
            Destination::New => "new",
        }
    }
}

/// The Settings ▸ General choice for importing a Lightroom catalog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportSetting {
    #[default]
    Ask,
    AlwaysMerge,
}

/// The destination params of `file.importLightroom`, checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// `into`; `None`: ask (or merge, as the setting says).
    pub into: Option<Destination>,
    /// `name`: the new library's name (default: the catalog file's name without `.lrcat`).
    pub name: Option<String>,
    /// `location`: the folder the new library goes in (default: the open library's parent folder).
    pub location: Option<String>,
}

/// What `file.importLightroom` does with a catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Import into the library open now.
    Merge,
    /// Make a new library, open it, import into it.
    NewLibrary,
    /// Show the window; `new_library`: "Create a new library" is the choice it opens with.
    Ask { new_library: bool },
}

/// The decision, from the setting, the open library (`on_disk`: saved in a folder, not in memory;
/// `photos`: how many it holds) and the command's `into`. `into` always wins; without it a library
/// in memory, or the setting "Always merge", merges; otherwise the window asks, opening on "Merge"
/// when the library is empty and on "Create a new library" when it holds photos.
pub fn decide(setting: ImportSetting, on_disk: bool, photos: usize, into: Option<Destination>) -> Plan {
    match into {
        Some(Destination::Open) => Plan::Merge,
        Some(Destination::New) => Plan::NewLibrary,
        None if !on_disk || setting == ImportSetting::AlwaysMerge => Plan::Merge,
        None => Plan::Ask { new_library: photos > 0 },
    }
}

/// The draft the destination dialog edits. `new_library` toggles the two choices; `dont_ask` is
/// remembered while a new library is chosen (displayed unchecked and disabled) so switching back
/// to merging restores it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    pub new_library: bool,
    pub name: String,
    pub location: String,
    pub dont_ask: bool,
}

impl Draft {
    pub fn displayed_dont_ask(&self) -> bool {
        self.dont_ask && !self.new_library
    }

    pub fn set_displayed_dont_ask(&mut self, ticked: bool) {
        if !self.new_library {
            self.dont_ask = ticked;
        }
    }
}

/// Actions returned by the destination form to its host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    ChooseFolder,
}

pub const STALE_ERROR: &str = "Another library was opened since this window appeared: nothing was imported";

/// The confirm button's label.
pub fn ok_label_key(new_library: bool) -> &'static str {
    if new_library { "Create Library and Import" } else { "Import" }
}

/// The catalog's file name without `.lrcat` (or the backup's `.zip`), or `Lightroom Catalog`.
pub fn catalog_stem(catalog: &str) -> String {
    let stem = Path::new(catalog).file_stem().map(|s| s.to_string_lossy().trim().to_string()).filter(|s| !s.is_empty());
    stem.unwrap_or_else(|| "Lightroom Catalog".to_string())
}
