//! Lightroom destination decision context, request parsing and command payloads.

use std::path::{Path, PathBuf};

use lightcraft_engine::Session;
use lightcraft_workspace_api::dialogs::lightroom_destination::{self as api, Destination, ImportSetting, Plan, Request};
use serde_json::{Value, json};

/// The photos in the open library (not those in Recently Deleted or browsed under Local).
pub fn library_photos(session: &Session) -> usize {
    session.catalog.photos().filter(|photo| photo.in_library()).count()
}

/// The open library's folder, when it is saved on disk.
pub fn library_dir(session: &Session) -> Option<PathBuf> {
    session.library.as_ref().filter(|library| library.on_disk).map(|library| library.dir.clone())
}

pub fn on_disk(session: &Session) -> bool {
    library_dir(session).is_some()
}

/// Where a new library goes by default: next to the open one (its parent folder).
pub fn default_location(session: &Session) -> Option<PathBuf> {
    library_dir(session).and_then(|dir| dir.parent().map(Path::to_path_buf))
}

pub fn decide(setting: ImportSetting, session: &Session, into: Option<Destination>) -> Plan {
    api::decide(setting, on_disk(session), library_photos(session), into)
}

/// Read `{into?, name?, location?}` from `file.importLightroom`'s params. A wrong type or an
/// unknown `into` is an error, before any file dialog opens.
pub fn parse_request(p: &Value) -> Result<Request, String> {
    let into = match p.get("into") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s == "open" => Some(Destination::Open),
        Some(Value::String(s)) if s == "new" => Some(Destination::New),
        Some(v) => return Err(format!("file.importLightroom: `into` must be \"open\" or \"new\", not {v}")),
    };
    let text = |key: &str| match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(v) => Err(format!("file.importLightroom: `{key}` must be a string, not {v}")),
    };
    Ok(Request { into, name: text("name")?, location: text("location")? })
}

/// Resolve an explicit or default new-library location and require a full folder path.
pub fn resolve_location(given: Option<&str>, default: Option<PathBuf>) -> Result<PathBuf, String> {
    let location = match given.map(str::trim) {
        Some("") => return Err("file.importLightroom: choose where to put the new library (`location`)".into()),
        Some(location) => PathBuf::from(location),
        None => default.ok_or("file.importLightroom: no library is open on disk to put the new one next to; give `location`")?,
    };
    if !location.is_absolute() {
        return Err(format!("file.importLightroom: {}: the location must be a full folder path", location.display()));
    }
    Ok(location)
}

/// The new library's default name: the catalog's file name without `.lrcat`, or the next free
/// name when the location already has something by that name (probing stays in the host callback).
pub fn default_name(catalog: &str, location: Option<&Path>, free: impl FnOnce(&Path, &str) -> PathBuf) -> String {
    let stem = api::catalog_stem(catalog);
    match location {
        Some(location) => free(location, &stem).file_name().map_or(stem.clone(), |name| name.to_string_lossy().into_owned()),
        None => stem,
    }
}

/// The window's choice as `file.importLightroom` params.
pub fn confirm_params(catalog: &str, new_library: bool, name: &str, location: &str, then: &[String]) -> Value {
    let mut params = if new_library {
        json!({"path": catalog, "into": "new", "name": name, "location": location})
    } else {
        json!({"path": catalog, "into": "open"})
    };
    if !then.is_empty() {
        params["paths"] = json!(std::iter::once(catalog.to_owned()).chain(then.iter().cloned()).collect::<Vec<_>>());
    }
    params
}

pub fn merge_params(catalog: &str) -> Value {
    json!({"path": catalog})
}

pub fn new_library_params(location: &Path, name: &str) -> Value {
    json!({"path": location.to_string_lossy(), "name": name})
}

/// Refuse a stale destination window: another library was opened since it appeared.
pub fn check_generation(current: u64, window: u64) -> Result<(), &'static str> {
    if current != window { Err(api::STALE_ERROR) } else { Ok(()) }
}
