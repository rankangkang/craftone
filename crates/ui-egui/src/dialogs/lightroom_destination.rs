//! File ▸ Import Lightroom Catalog…: where the catalog goes (issue #2672).
//!
//! The destination decision, request parsing, default-name policy and command payloads live in
//! the workspace runtime; the engine-free dialog body lives in the workspace UI. This host file
//! keeps the session command boundary, the native folder picker and the existing public API.

use std::path::{Path, PathBuf};

use lightcraft_workspace_api::dialogs::lightroom_destination as api;
use lightcraft_workspace_runtime::dialogs::lightroom_destination as runtime;
use serde_json::{Value, json};

use super::text::HostText;
use crate::LightcraftApp;
use crate::state::{Dialog, LightroomImport};

pub use lightcraft_workspace_api::dialogs::lightroom_destination::{Destination, Plan};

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

impl Request {
    /// Read `{into?, name?, location?}` from `file.importLightroom`'s params. A wrong type or an
    /// unknown `into` is an error, before any file dialog opens.
    pub fn parse(p: &Value) -> Result<Request, String> {
        let parsed = runtime::parse_request(p)?;
        Ok(Request { into: parsed.into, name: parsed.name, location: parsed.location })
    }
}

fn import_setting(setting: LightroomImport) -> api::ImportSetting {
    match setting {
        LightroomImport::Ask => api::ImportSetting::Ask,
        LightroomImport::AlwaysMerge => api::ImportSetting::AlwaysMerge,
    }
}

/// The decision, from the setting, the open library and the command's `into`.
pub fn decide(setting: LightroomImport, on_disk: bool, photos: usize, into: Option<Destination>) -> Plan {
    api::decide(import_setting(setting), on_disk, photos, into)
}

/// Where a new library goes by default: next to the open one (its parent folder).
pub fn default_location(app: &LightcraftApp) -> Option<PathBuf> {
    runtime::default_location(app.runtime().session())
}

fn free_name(location: &Path, stem: &str) -> PathBuf {
    crate::panels::settings::free_name(location, stem)
}

/// The new library's default name: the catalog's file name without `.lrcat` (or the backup's
/// `.zip`), or the next free name when `location` already has something by that name.
pub fn default_name(catalog: &Path, location: Option<&Path>) -> String {
    runtime::default_name(&catalog.to_string_lossy(), location, free_name)
}

/// Refuse while a Lightroom catalog task or another import runs, before a window asks a question
/// whose answer couldn't be carried out.
fn busy(app: &LightcraftApp) -> Result<(), String> {
    if crate::lightroom_import::is_running(app) {
        return Err("a Lightroom catalog task is already running; wait for it to finish".into());
    }
    if app.import.is_some() || app.scan.is_some() {
        return Err("an import is running; wait for it to finish before importing a Lightroom catalog".into());
    }
    Ok(())
}

/// `file.importLightroom` once the catalog `path` is known: merge, make a new library first, or
/// ask, as the shared decision says.
pub fn import(app: &mut LightcraftApp, path: &str, req: &Request) -> Result<Value, String> {
    // the browser build can't import a catalog at all: the import says so (and no library is made)
    if cfg!(target_arch = "wasm32") {
        return app.run("library.importLightroom", runtime::merge_params(path));
    }
    let setting = import_setting(app.ui.settings.lightroom_import);
    match runtime::decide(setting, app.runtime().session(), req.into) {
        Plan::Merge => app.run("library.importLightroom", runtime::merge_params(path)),
        Plan::NewLibrary => into_new_library(app, path, req),
        Plan::Ask { new_library } => {
            busy(app)?;
            if !Path::new(path).is_file() {
                return Err(format!("{path}: there is no Lightroom catalog file here"));
            }
            let location = req.location.clone().or_else(|| default_location(app).map(|dir| dir.to_string_lossy().into_owned())).unwrap_or_default();
            let name =
                req.name.clone().unwrap_or_else(|| runtime::default_name(path, (!location.is_empty()).then_some(Path::new(&location)), free_name));
            app.ui.dialog = Some(Dialog::LightroomDestination {
                catalog: path.to_string(),
                library: crate::panels::settings::open_library_name(app).unwrap_or_default(),
                photos: runtime::library_photos(app.runtime().session()),
                new_library,
                name,
                location,
                dont_ask: false,
                generation: app.runtime().library_generation(),
                then: Vec::new(),
            });
            Ok(json!({"asking": true, "path": path, "into": if new_library { "new" } else { "open" }}))
        }
    }
}

/// Make the new library, open it and import the catalog there. The catalog is checked first, so
/// a mistyped path doesn't leave an empty library behind.
fn into_new_library(app: &mut LightcraftApp, path: &str, req: &Request) -> Result<Value, String> {
    busy(app)?;
    if !Path::new(path).is_file() {
        return Err(format!("{path}: there is no Lightroom catalog file here"));
    }
    let location = runtime::resolve_location(req.location.as_deref(), default_location(app))?;
    let name = req.name.clone().unwrap_or_else(|| runtime::default_name(path, Some(&location), free_name));
    let library = app.run("app.newLibrary", runtime::new_library_params(&location, &name))?;
    let mut started = app.run("library.importLightroom", runtime::merge_params(path))?;
    if let Some(object) = started.as_object_mut() {
        object.insert("library".into(), library);
    }
    Ok(started)
}

/// The window's confirm button: import as chosen. "Don't ask again" is kept once a merge has
/// started (it only applies to merging). Another library opened while the window was up makes
/// the window stale for both choices.
pub fn confirm(app: &mut LightcraftApp, dialog: &Dialog) -> Result<Value, String> {
    let Dialog::LightroomDestination { catalog, new_library, name, location, dont_ask, generation, then, .. } = dialog else {
        return Err("not the Lightroom catalog destination window".into());
    };
    runtime::check_generation(app.runtime().library_generation(), *generation).map_err(|error| crate::i18n::tr(error).to_owned())?;
    let params = runtime::confirm_params(catalog, *new_library, name, location, then);
    let result = app.run("file.importLightroom", params)?;
    if !*new_library && *dont_ask {
        app.ui.settings.lightroom_import = LightroomImport::AlwaysMerge;
    }
    Ok(result)
}

/// After a failed confirm the window stays open to be corrected, unless the library it named has
/// gone.
pub fn keeps_open_on_error(app: &LightcraftApp, dialog: &Dialog) -> bool {
    matches!(dialog, Dialog::LightroomDestination { generation, .. } if runtime::check_generation(app.runtime().library_generation(), *generation).is_ok())
}

/// The confirm button's label.
pub fn ok_label(dialog: &Dialog) -> &'static str {
    match dialog {
        Dialog::LightroomDestination { new_library, .. } => api::ok_label_key(*new_library),
        _ => api::ok_label_key(false),
    }
}

/// The window's body: the two choices, the new library's name and location, and "Don't ask again".
pub fn body(app: &mut LightcraftApp, ui: &mut egui::Ui, dialog: &mut Dialog) {
    let Dialog::LightroomDestination { catalog, library, photos, new_library, name, location, dont_ask, .. } = dialog else { return };
    let mut draft = api::Draft { new_library: *new_library, name: name.clone(), location: location.clone(), dont_ask: *dont_ask };
    let view = lightcraft_workspace_ui::dialogs::lightroom_destination::View {
        catalog,
        library,
        photos: *photos,
        can_pick_folder: app.services.pick_folder.is_some(),
    };
    let intent = lightcraft_workspace_ui::dialogs::lightroom_destination::body(ui, &mut draft, view, &HostText);
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        return;
    }
    *new_library = draft.new_library;
    *name = draft.name;
    *location = draft.location;
    *dont_ask = draft.dont_ask;
    if intent == Some(api::Intent::ChooseFolder)
        && let Some(pick) = app.services.pick_folder.as_mut()
        && let Some(picked) = pick()
    {
        *location = picked;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every combination of the setting, an empty or full library on disk or in memory, and `into`.
    #[test]
    fn the_setting_the_library_and_into_decide() {
        use Destination::{New, Open};
        use LightroomImport::{AlwaysMerge, Ask};
        for setting in [Ask, AlwaysMerge] {
            for on_disk in [true, false] {
                for photos in [0, 5] {
                    // `into` always wins: the control channel acts without asking
                    assert_eq!(decide(setting, on_disk, photos, Some(Open)), Plan::Merge);
                    assert_eq!(decide(setting, on_disk, photos, Some(New)), Plan::NewLibrary);
                }
            }
        }
        // without it: ask, opening on Merge for an empty library and on a new library for a full one
        assert_eq!(decide(Ask, true, 0, None), Plan::Ask { new_library: false });
        assert_eq!(decide(Ask, true, 5, None), Plan::Ask { new_library: true });
        // "Always merge" doesn't ask
        assert_eq!(decide(AlwaysMerge, true, 0, None), Plan::Merge);
        assert_eq!(decide(AlwaysMerge, true, 5, None), Plan::Merge);
        // a library in memory has no folder to put a new one next to: it merges, as before
        assert_eq!(decide(Ask, false, 0, None), Plan::Merge);
        assert_eq!(decide(Ask, false, 5, None), Plan::Merge);
    }

    /// `into`, `name` and `location` are read, and a wrong one is an error naming the command.
    #[test]
    fn params_are_checked_before_anything_happens() {
        assert_eq!(Request::parse(&json!({})).unwrap(), Request::default());
        assert_eq!(Request::parse(&json!({"into": null})).unwrap(), Request::default());
        let r = Request::parse(&json!({"into": "new", "name": "Travel", "location": "/photos"})).unwrap();
        assert_eq!(r, Request { into: Some(Destination::New), name: Some("Travel".into()), location: Some("/photos".into()) });
        assert_eq!(Request::parse(&json!({"into": "open"})).unwrap().into, Some(Destination::Open));
        for bad in [json!({"into": "elsewhere"}), json!({"into": 1}), json!({"name": 3}), json!({"location": ["a"]})] {
            let err = Request::parse(&bad).unwrap_err();
            assert!(err.starts_with("file.importLightroom:"), "{err}");
        }
    }

    /// The catalog's file name, or the next free one in the location.
    #[test]
    fn the_new_library_is_named_after_the_catalog() {
        assert_eq!(default_name(Path::new("/x/Travel.lrcat"), None), "Travel");
        assert_eq!(default_name(Path::new("/x/Lightroom Catalog-v13-3.lrcat"), None), "Lightroom Catalog-v13-3");
        assert_eq!(default_name(Path::new("/x/Backups/2026-10-22 1200/Travel.zip"), None), "Travel");
        // nothing to name it after
        assert_eq!(default_name(Path::new(""), None), "Lightroom Catalog");
        // a name taken in the location: the next free one
        let dir = std::env::temp_dir().join(format!("lc-ui-lrdest-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Travel")).unwrap();
        assert_eq!(default_name(Path::new("/x/Travel.lrcat"), Some(&dir)), "Travel 2");
        assert_eq!(default_name(Path::new("/x/Family.lrcat"), Some(&dir)), "Family");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[path = "lightroom_destination_wave110_tests.rs"]
mod lightroom_destination_wave110_tests;
