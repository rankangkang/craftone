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
