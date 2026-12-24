//! Launch chooser snapshots, launch decisions and library-window command planning.

use std::path::{Path, PathBuf};

use lightcraft_workspace_api::{
    host::{Launch, Unavailable},
    library_problem::{Availability, Chooser, ChooserSnapshot, ErrorSnapshot, Intent, RecentLibrary, RowSnapshot, WindowSnapshot},
};
use serde_json::{Value, json};

use crate::WorkspaceRuntime;

pub type Command = (&'static str, Value);

pub fn launch_plan(memory: bool, flag: Option<PathBuf>, env: Option<PathBuf>, ask: bool, last: Option<&str>, default: Option<PathBuf>) -> Launch {
    lightcraft_workspace_api::library_problem::launch_plan(memory, flag, env, ask, last, default)
}

pub fn initial_selection(libraries: &[RecentLibrary], last: &str) -> Option<usize> {
    lightcraft_workspace_api::library_problem::initial_selection(libraries, last)
}

pub fn choose_later(recent: &[(String, Option<String>)], last: &str) -> Chooser {
    lightcraft_workspace_api::library_problem::choose_later(recent, last)
}

/// Put an unavailable recent library into words through the host's translation function.
pub fn unavailable_text(unavailable: &Unavailable, translate: impl Fn(&str) -> String) -> String {
    match unavailable {
        Unavailable::NotFound => translate("Not found: moved, renamed or on a disconnected drive"),
        Unavailable::NotAFolder => translate("This is a file, not a library folder"),
        Unavailable::Unreadable(error) => format!("{} {error}", translate("This folder can't be read:")),
        Unavailable::NoLibrary => translate("There is no Craftone library in this folder any more"),
        Unavailable::CatalogUnreadable(error) => format!("{} {error}", translate("The library's catalog can't be read:")),
        Unavailable::CheckFailed(error) => error.clone(),
        Unavailable::LookupFailed(error) => format!("{} {error}", translate("This library couldn't be checked:")),
    }
}

/// Why the remembered library at `dir` cannot be opened again when it must already exist.
pub fn missing_library_reason(dir: &Path, translate: impl Fn(&str) -> String) -> Option<String> {
    match crate::lifecycle::remembered(dir) {
        Ok(()) => None,
        Err(Unavailable::NoLibrary) => Some(translate("There is no Craftone library in this folder any more.")),
        Err(Unavailable::NotFound) => {
            Some(translate("The library isn't there: it was moved or renamed, or its drive or network share isn't connected."))
        }
        Err(error) => Some(unavailable_text(&error, &translate)),
    }
}

pub fn error_snapshot(path: &str, error: &str, can_retry: bool, can_pick: bool) -> ErrorSnapshot {
    ErrorSnapshot { path: path.to_owned(), error: error.to_owned(), can_retry: can_retry && !path.is_empty(), can_pick }
}

fn row_status(library: &RecentLibrary) -> Availability {
    if let Some(reason) = &library.unavailable {
        Availability::Missing(reason.clone())
    } else if library.checking {
        Availability::Checking { slow: library.slow }
    } else {
        Availability::Available
    }
}

pub fn chooser_snapshot(chooser: &Chooser, error: &str, can_pick: bool, open_now: Option<&str>) -> ChooserSnapshot {
    let rows = chooser
        .libraries
        .iter()
        .enumerate()
        .map(|(index, library)| {
            let path = Path::new(&library.path);
            RowSnapshot {
                index,
                path: library.path.clone(),
                name: crate::settings::library_name(path),
                parent: path.parent().map(|parent| parent.display().to_string()).unwrap_or_default(),
                last_opened: library.opened.as_deref().and_then(|iso| iso.get(..10)).map(str::to_owned),
                status: row_status(library),
                open_now: open_now == Some(library.path.as_str()),
            }
        })
        .collect();
    ChooserSnapshot { rows, selected: chooser.selected, error: error.to_owned(), can_pick, over: chooser.over }
}

pub fn window_snapshot(
    chooser: Option<&Chooser>,
    path: &str,
    error: &str,
    can_retry: bool,
    can_pick: bool,
    open_now: Option<&str>,
) -> WindowSnapshot {
    match chooser {
        Some(chooser) => WindowSnapshot::Chooser(chooser_snapshot(chooser, error, can_pick, open_now)),
        None => WindowSnapshot::Error(error_snapshot(path, error, can_retry, can_pick)),
    }
}

pub fn open_command(path: Option<&str>) -> Command {
    match path {
        Some(path) => ("app.openLibrary", json!({"path": path})),
        None => ("app.openLibrary", json!({})),
    }
}

pub fn retry_command(path: &str) -> Command {
    open_command(Some(path))
}

pub fn choose_command() -> Command {
    open_command(None)
}

pub fn new_command() -> Command {
    ("app.newLibrary", json!({}))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemporarySessionPlan {
    pub dismiss_window: bool,
    pub move_pending_import_to_waiting: bool,
}

pub fn temporary_session_plan() -> TemporarySessionPlan {
    TemporarySessionPlan { dismiss_window: true, move_pending_import_to_waiting: true }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenPlan {
    pub command: Option<Command>,
    pub keep_open_library: bool,
}

/// Plan opening row `index`, respecting the generation the chooser was opened over.
pub fn open_selected(runtime: &WorkspaceRuntime, snapshot: &ChooserSnapshot, index: usize) -> Result<OpenPlan, String> {
    let row = snapshot.rows.get(index).ok_or("The selected library is no longer listed")?;
    if !row.can_open() {
        return Err("The selected library cannot be opened".into());
    }
    if snapshot.over == Some(runtime.library_generation()) && row.open_now {
        return Ok(OpenPlan { command: None, keep_open_library: true });
    }
    Ok(OpenPlan { command: Some(open_command(Some(&row.path))), keep_open_library: false })
}

/// Map one chooser/window intent that has a registered command.
pub fn command(runtime: &WorkspaceRuntime, snapshot: &WindowSnapshot, intent: &Intent) -> Result<Option<Command>, String> {
    match intent {
        Intent::Choose => Ok(Some(choose_command())),
        Intent::New => Ok(Some(new_command())),
        Intent::Open(index) => match snapshot {
            WindowSnapshot::Chooser(chooser) => Ok(open_selected(runtime, chooser, *index)?.command),
            WindowSnapshot::Error(_) => Err("No recent-library row is shown".into()),
        },
        Intent::Select(_) | Intent::Retry | Intent::Temporary | Intent::Quit | Intent::Forget(_) | Intent::Keep | Intent::Reopen => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceRuntime;
    use lightcraft_engine::Session;
    use lightcraft_workspace_api::library_problem::WindowSnapshot;
    use serde_json::json;

    #[test]
    fn chooser_snapshot_marks_states_and_respects_the_open_generation() {
        let chooser = Chooser {
            libraries: vec![
                RecentLibrary { path: "/photos/A".into(), opened: Some("2026-10-20T08:30:00".into()), checking: false, ..Default::default() },
                RecentLibrary { path: "/photos/B".into(), unavailable: Some("gone".into()), checking: false, ..Default::default() },
            ],
            selected: Some(0),
            over: None,
            ..Default::default()
        };
        let snapshot = chooser_snapshot(&chooser, "error", true, Some("/photos/A"));
        assert_eq!(snapshot.rows[0].status, Availability::Available);
        assert!(snapshot.rows[0].open_now);
        assert_eq!(snapshot.rows[1].status, Availability::Missing("gone".into()));
        assert_eq!(snapshot.rows[0].last_opened.as_deref(), Some("2026-10-20"));

        let session = Session::with_demo();
        let generation = session.library_generation();
        let runtime = WorkspaceRuntime::new(session);
        let mut over_snapshot = snapshot.clone();
        over_snapshot.over = Some(generation);
        let plan = open_selected(&runtime, &over_snapshot, 0).unwrap();
        assert!(plan.keep_open_library);
        assert!(plan.command.is_none());
        let window = WindowSnapshot::Chooser(over_snapshot);
        assert_eq!(command(&runtime, &window, &Intent::New).unwrap(), Some(("app.newLibrary", json!({}))));
        assert_eq!(open_command(Some("/photos/A")), ("app.openLibrary", json!({"path": "/photos/A"})));
    }

    #[test]
    fn unavailable_text_keeps_translation_and_host_error_details() {
        let translated = |key: &str| format!("translated:{key}");
        assert_eq!(unavailable_text(&Unavailable::Unreadable("denied".into()), translated), "translated:This folder can't be read: denied");
        assert_eq!(unavailable_text(&Unavailable::CheckFailed("kept".into()), translated), "kept");
    }
}
