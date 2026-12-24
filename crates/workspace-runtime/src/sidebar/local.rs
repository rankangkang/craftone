//! Local browser snapshots, hidden-path classification and UI-command plans.
use lightcraft_engine::Session;
use lightcraft_workspace_api::sidebar::{HiddenPlace, LocalMenuAction, LocalPlaces, LocalSnapshot, local_snapshot};
use serde_json::json;

use super::{Command, check_library_generation};

pub use lightcraft_workspace_api::sidebar::folders::{folder_key, folder_within, same_folder};
pub use lightcraft_workspace_api::sidebar::local::{
    LOCAL_BROWSE, LOCAL_RESTORE, LocalFolder, LocalPlace, SyncTarget, builtin_place_in, default_places, folder_label, local_places,
    local_places_with_unlisted,
};

/// Folders above `path` that the platform hides (dot-prefixed on Unix, hidden attribute on
/// Windows/macOS): browsing through one must not reveal it inside an outer Local tree.
pub fn unlisted_ancestors(path: &str) -> Vec<String> {
    std::path::Path::new(path).ancestors().filter(|p| lightcraft_engine::walk::is_hidden_path(p)).map(|p| p.to_string_lossy().to_string()).collect()
}

/// The Local tree for one library generation.
pub fn snapshot(
    session: &Session,
    places: &LocalPlaces,
    current: Option<&str>,
    hidden: Vec<(String, String)>,
    browse_available: bool,
    injected: Option<&[(String, String)]>,
    home: &str,
) -> LocalSnapshot {
    local_snapshot(session.library_generation(), places, current, hidden, browse_available, injected, home)
}

/// The registered command for browsing a Local row.
pub fn browse_command(session: &Session, snapshot: &LocalSnapshot, path: &str) -> Result<Command, String> {
    check_library_generation(session, snapshot.library)?;
    if path.is_empty() {
        return Err("no folder to browse".into());
    }
    Ok(("library.browse", json!({"path": path})))
}

/// The registered command that keeps `path` in Local (after Browse Folder… or Keep in Local).
pub fn add_root_command(session: &Session, snapshot: &LocalSnapshot, path: &str) -> Result<Command, String> {
    check_library_generation(session, snapshot.library)?;
    if path.is_empty() {
        return Err("no folder to keep in Local".into());
    }
    Ok(("local.addRoot", json!({"path": path})))
}

/// What a Local context-menu choice asks the host to do.
#[derive(Clone, Debug, PartialEq)]
pub enum LocalPlan {
    Commands(Vec<Command>),
    Rename { path: String, name: String },
    MoveFolder { path: String },
    Reveal { path: String },
    Synchronize { path: String, name: String, disk: bool },
}

/// Validate and map a Local context-menu action.
pub fn menu_plan(session: &Session, snapshot: &LocalSnapshot, action: &LocalMenuAction) -> Result<LocalPlan, String> {
    check_library_generation(session, snapshot.library)?;
    match action {
        LocalMenuAction::AddToLocal { path } => Ok(LocalPlan::Commands(vec![("local.addRoot", json!({"path": path}))])),
        LocalMenuAction::RemoveFromLocal { path } => Ok(LocalPlan::Commands(vec![("local.hide", json!({"path": path}))])),
        LocalMenuAction::Rename { path, name } => Ok(LocalPlan::Rename { path: path.clone(), name: name.clone() }),
        LocalMenuAction::MoveFolder { path } => Ok(LocalPlan::MoveFolder { path: path.clone() }),
        LocalMenuAction::Reveal { path } => Ok(LocalPlan::Reveal { path: path.clone() }),
        LocalMenuAction::Synchronize { path, name, disk } => Ok(LocalPlan::Synchronize { path: path.clone(), name: name.clone(), disk: *disk }),
        LocalMenuAction::RestoreHidden { path } => {
            let params = path.as_ref().map_or_else(|| json!({}), |path| json!({"path": path}));
            Ok(LocalPlan::Commands(vec![("local.restoreHidden", params)]))
        }
    }
}

/// Hidden places for the Show hidden locations menu.
pub fn hidden_places(hidden: &[(String, String)]) -> Vec<HiddenPlace> {
    hidden.iter().map(|(name, path)| HiddenPlace { name: name.clone(), path: path.clone() }).collect()
}
