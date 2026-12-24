//! Narrow storage capabilities for desktop and browser hosts.
use lightcraft_engine::{Session, catalog::Source};
use lightcraft_workspace_api::host::BackupRequest;
pub fn backup_request(session: &Session) -> BackupRequest<'_> {
    BackupRequest {
        unsaved: session.unsaved(),
        photos: session.catalog.len(),
        originals: Box::new(session.catalog.photos().filter_map(|p| match &p.source {
            Source::File { path } => Some((path.as_str(), p.file_name.as_str())),
            _ => None,
        })),
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::Session;
    use lightcraft_engine::{
        activity::TaskHandle,
        library::archive::{Archive, ArchiveReport, restore},
    };
    use std::path::PathBuf;

    enum Copy {
        Archive(Box<Archive>),
        Backup(Box<Archive>),
        Restore(PathBuf),
    }
    pub struct CopyPlan {
        action: Copy,
        destination: PathBuf,
    }
    impl CopyPlan {
        pub fn prepare(session: &mut Session, cmd: &str, source: Option<String>, destination: String) -> Result<Self, String> {
            let action = match (cmd, source) {
                ("file.restoreLibrary", Some(dir)) => Copy::Restore(dir.into()),
                ("file.archiveLibrary" | "file.backupLibrary", None) => {
                    session.end_interaction().map_err(|e| e.to_string())?;
                    let plan = Box::new(Archive::capture(session).map_err(|e| e.to_string())?);
                    if cmd == "file.backupLibrary" { Copy::Backup(plan) } else { Copy::Archive(plan) }
                }
                _ => return Err("No library was selected".into()),
            };
            Ok(Self { action, destination: destination.into() })
        }
        pub fn run(self, task: TaskHandle) -> std::io::Result<ArchiveReport> {
            match self.action {
                Copy::Archive(plan) => plan.run(&self.destination, &task),
                Copy::Backup(plan) => plan.backup(&self.destination, &task),
                Copy::Restore(dir) => restore(&dir, &self.destination, &task),
            }
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub use native::CopyPlan;

/// Only the exit sequence can release the lock. Keep close and release
/// separate: the desktop stops workers after the last save, under the lock.
pub struct Storage<'a>(&'a mut Session);
impl<'a> Storage<'a> {
    pub fn new(s: &'a mut Session) -> Self {
        Self(s)
    }
    pub fn save_view(self) {
        self.0.save_view();
    }
    pub fn close(self) -> Result<(), String> {
        self.0.close_library().map_err(|e| e.to_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn release_lock_at_exit(self) {
        self.0.release_library_lock();
    }
}

pub fn library_dir(s: &Session) -> Option<&std::path::Path> {
    s.library.as_ref().filter(|library| library.on_disk).map(|library| library.dir.as_path())
}

pub fn active_original(s: &Session) -> Option<&str> {
    match &s.catalog.photo(s.selection.active?)?.source {
        Source::File { path } => Some(path),
        _ => None,
    }
}

pub fn first_visible(s: &mut Session) -> Option<lightcraft_workspace_api::PhotoRef> {
    let id = s.visible_shared().1.first().copied()?;
    Some(crate::photos::key(s, id))
}
