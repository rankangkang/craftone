//! Read-only library discovery and the single save/quit sequence used by every window.
use lightcraft_engine::Session;
use lightcraft_workspace_api::host::{Close, Launch, Notice, NoticeKind, Notices, Space, Unavailable};
use std::path::{Path, PathBuf};

pub fn launch(memory: bool, flag: Option<PathBuf>, env: Option<PathBuf>, ask: bool, last: Option<&str>, default: Option<PathBuf>) -> Launch {
    if memory {
        return Launch::Open { dir: None, alt_asks: false, remembered: false };
    }
    if let Some(dir) = flag.or(env) {
        return Launch::Open { dir: Some(dir), alt_asks: false, remembered: false };
    }
    if ask {
        return Launch::Ask;
    }
    let last = last.filter(|p| !p.is_empty()).map(PathBuf::from);
    // the default location is made when it's missing (first launch); a remembered library isn't
    let remembered = last.as_ref().is_some_and(|l| default.as_ref() != Some(l));
    Launch::Open { dir: last.or(default), alt_asks: true, remembered }
}

/// Why the library at `path` can't be opened (`None`: as far as can be told without opening it).
///
/// Read-only: the folder and its catalog file are looked at, never locked or written (the list
/// may name libraries on other drives, network shares or sleeping disks). A library another
/// program has open is therefore found when Open is pressed: the open fails and the window says
/// who has it. Runs on a worker: the reason is put into words on the UI thread.
pub fn unavailable(path: &str) -> Option<Unavailable> {
    let dir = Path::new(path);
    // only a definite answer marks it missing: a lookup that fails otherwise (a parent folder it may
    // not read, a share that timed out) is "couldn't check", and the library can still be opened
    match std::fs::metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Unavailable::NotFound),
        Err(e) => return Some(Unavailable::LookupFailed(e.to_string())),
        Ok(m) if !m.is_dir() => return Some(Unavailable::NotAFolder),
        Ok(_) => {}
    }
    match std::fs::read_dir(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Some(Unavailable::Unreadable(e.to_string())),
        Err(e) => return Some(Unavailable::LookupFailed(e.to_string())),
        Ok(_) => {}
    }
    // opening would make a new, empty library in it
    if !lightcraft_engine::library::is_library(dir) {
        return Some(Unavailable::NoLibrary);
    }
    // the catalog the open reads first: the snapshot, else the log alone (opened to read, not read)
    let snapshot = dir.join(lightcraft_engine::catalog::journal::SNAPSHOT);
    let catalog = if snapshot.is_file() { snapshot } else { dir.join(lightcraft_engine::catalog::journal::LOG) };
    if let Err(e) = std::fs::File::open(&catalog) {
        return Some(Unavailable::CatalogUnreadable(e.to_string()));
    }
    None
}

pub fn remembered(dir: &Path) -> Result<(), Unavailable> {
    match lightcraft_engine::library::library_state(dir) {
        Ok(true) => Ok(()),
        Ok(false) if dir.exists() => Err(Unavailable::NoLibrary),
        Ok(false) => Err(Unavailable::NotFound),
        Err(e) => Err(Unavailable::Unreadable(e.to_string())),
    }
}

/// Cancellable work always gets a prompt before a disk flush. A library can
/// have pending writes even when its memory queue has drained to the writer.
pub fn check_close(session: &mut Session, pending_import: bool) -> Close {
    let running = session.activity.running_cancellable();
    let include_import = pending_import && !running.iter().any(|r| r.kind == "import");
    if include_import || !running.is_empty() {
        let mut labels: Vec<_> = running.into_iter().map(|r| r.label).collect();
        if include_import {
            labels.push("Importing".to_owned());
        }
        return Close::Tasks(labels);
    }
    let flushed = session.flush_log();
    if flushed.is_ok() && session.unsaved().is_none() {
        return Close::Ready;
    }
    let _ = session.persist();
    let closed = if flushed.is_err() || session.unsaved().is_some() { session.close_library() } else { Ok(()) };
    match (session.unsaved(), flushed, closed) {
        (Some((count, error)), _, _) => Close::Unsaved { count, error: error.to_string() },
        (None, Err(_), Err(error)) if !session.snapshot_holds_everything() => Close::Unsaved { count: 1, error: error.to_string() },
        _ => Close::Ready,
    }
}

pub fn cancel_for_close(session: &mut Session) -> Result<(), String> {
    session.execute("activity.cancel", &serde_json::json!({"all":true})).map(|_| ()).map_err(|e| e.to_string())
}

pub fn notices(session: &mut Session, disk: bool, check_gpu: bool) -> Notices {
    use lightcraft_engine::gpu;
    let warnings = session
        .take_library_notices()
        .into_iter()
        .map(|w| {
            use lightcraft_engine::library::LibraryWarningKind as K;
            let kind = match w.kind {
                K::Upgraded => NoticeKind::Upgraded,
                K::Unlocked => NoticeKind::Unlocked,
                K::Settings => NoticeKind::Settings,
                K::MapSource => NoticeKind::MapSource,
                K::Sidecars => NoticeKind::Sidecars,
            };
            Notice { kind, text: w.text }
        })
        .collect();
    let mut poll = None;
    let mut space = None;
    if disk {
        session.check_disk_space(false);
        if !session.disk_space_alert_raised() {
            poll = Some(disk_check_wait(session.disk_space_read_running_for(), session.disk_space_next_check_in()));
        }
        space = session.take_disk_space_alert().map(|a| Space { available: a.space.available, total: a.space.total, cache: a.cache_bytes });
    }
    let gpu = (check_gpu && gpu::ready()).then(|| if gpu::available() { None } else { gpu::unavailable_reason() });
    Notices { library: session.library_generation(), warnings, disk: space, poll, gpu }
}
/// How soon the notice logic looks again for the free-space read: soon while a read runs, less often once it has
/// run for a while (a drive that hangs must not keep an idle window drawing four times a second for good), and
/// when the next check is due (`next_in`: sooner after a read that couldn't start) when none runs.
pub fn disk_check_wait(running_for: Option<std::time::Duration>, next_in: Option<std::time::Duration>) -> std::time::Duration {
    use std::time::Duration;
    match running_for {
        Some(d) if d < Duration::from_secs(5) => Duration::from_millis(250),
        Some(_) => Duration::from_secs(5),
        None => next_in.unwrap_or(lightcraft_engine::disk_space::CHECK_EVERY),
    }
}

/// A rejected check or close leaves the original window intact. Once
/// closed, even a rollback needs the host to discard renderer resources.
pub enum Switch {
    Opened { path: String, previous: Option<String>, photos: usize },
    Failed(String),
}

pub fn switch(s: &mut Session, path: &str) -> Result<Switch, String> {
    let dir = s.check_library(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
    let path = dir.to_string_lossy().into_owned();
    let previous_dir = s.library.as_ref().filter(|l| l.on_disk).map(|l| l.dir.clone());
    s.close_library().map_err(|e| e.to_string())?;
    if let Err(e) = s.open_library(&dir, false) {
        let mut error = format!("{path}: {e}");
        if let Some(prev) = previous_dir
            && let Err(e) = s.open_library(&prev, false)
        {
            error = format!("{error}; reopening the previous library {} failed too: {e}", prev.display());
        }
        return Ok(Switch::Failed(error));
    }
    let previous = previous_dir.map(|d| d.to_string_lossy().into_owned());
    Ok(Switch::Opened { path, previous, photos: s.catalog.len() })
}
