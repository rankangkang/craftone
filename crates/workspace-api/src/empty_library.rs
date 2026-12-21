//! Engine-free empty-library snapshot, actions and hint policy.

pub const TITLE_KEY: &str = "Your library is empty";
pub const BODY_KEY: &str = "Photos you import show up here. Nothing is copied or moved unless you choose to.";
pub const IMPORT_PHOTOS_LABEL: &str = "Import Photos…";
pub const IMPORT_LIGHTROOM_LABEL: &str = "Import Lightroom Catalog…";
pub const IMPORT_PHOTOS_WIDGET: &str = "button:emptyImportPhotos";
pub const IMPORT_LIGHTROOM_WIDGET: &str = "button:emptyImportLightroom";
pub const DROP_PHOTOS_KEY: &str = "or drop photos into this window";
pub const DROP_PHOTOS_AND_FOLDERS_KEY: &str = "or drop photos and folders into this window";
pub const NO_PHOTOS_BODY_KEY: &str = "Import photos with File → Import Photos…, or drop them here";
pub const NO_PHOTOS_BODY_SHORTCUT_KEY: &str = "Import photos with File → Import Photos… ({}), or drop them here";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionKind {
    ImportPhotos,
    ImportLightroom,
}

impl ActionKind {
    pub const fn command(self) -> &'static str {
        match self {
            Self::ImportPhotos => "file.addPhotos",
            Self::ImportLightroom => "file.importLightroom",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::ImportPhotos => IMPORT_PHOTOS_LABEL,
            Self::ImportLightroom => IMPORT_LIGHTROOM_LABEL,
        }
    }

    pub const fn widget_id(self) -> &'static str {
        match self {
            Self::ImportPhotos => IMPORT_PHOTOS_WIDGET,
            Self::ImportLightroom => IMPORT_LIGHTROOM_WIDGET,
        }
    }
}

/// The browser cannot read a Lightroom catalog from disk, so only the photo importer is offered there.
pub fn actions(allow_lightroom: bool) -> Vec<ActionKind> {
    let mut actions = vec![ActionKind::ImportPhotos];
    if allow_lightroom {
        actions.push(ActionKind::ImportLightroom);
    }
    actions
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub drop_key: &'static str,
    pub shortcut: Option<String>,
}

impl Hint {
    pub fn browser(shortcut: Option<String>) -> Self {
        Self { drop_key: DROP_PHOTOS_KEY, shortcut }
    }

    pub fn desktop(shortcut: Option<String>) -> Self {
        Self { drop_key: DROP_PHOTOS_AND_FOLDERS_KEY, shortcut }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub title_key: &'static str,
    pub body_key: &'static str,
    pub actions: Vec<ActionKind>,
    pub hint: Option<Hint>,
    pub workspace: bool,
}

impl Snapshot {
    pub fn new(allow_lightroom: bool, hint: Option<Hint>, workspace: bool) -> Self {
        Self { title_key: TITLE_KEY, body_key: BODY_KEY, actions: actions(allow_lightroom), hint, workspace }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Intent {
    Run(ActionKind),
}

pub fn assemble_hint(drop: &str, shortcut: Option<&str>) -> String {
    match shortcut {
        Some(shortcut) if !shortcut.is_empty() => format!("{drop} · {shortcut}"),
        _ => drop.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_actions_omit_lightroom_and_hint_keeps_the_separator() {
        assert_eq!(actions(false), vec![ActionKind::ImportPhotos]);
        assert_eq!(actions(true), vec![ActionKind::ImportPhotos, ActionKind::ImportLightroom]);
        assert_eq!(assemble_hint("drop", Some("Ctrl+I")), "drop · Ctrl+I");
        assert_eq!(assemble_hint("drop", None), "drop");
    }
}
