//! Notices and close/quit planning on top of the shared lifecycle.

use lightcraft_engine::library::LibraryWarningKind;
use lightcraft_workspace_api::host::{Close, NoticeKind, Notices};
use lightcraft_workspace_api::notices as model;

use crate::WorkspaceRuntime;

pub fn take(runtime: &mut WorkspaceRuntime, disk: bool, check_gpu: bool) -> Notices {
    runtime.take_notices(disk, check_gpu)
}

pub fn check_close(runtime: &mut WorkspaceRuntime, unlisted_import: bool) -> Close {
    runtime.check_close(unlisted_import)
}

pub fn cancel_for_close(runtime: &mut WorkspaceRuntime) -> Result<(), String> {
    runtime.cancel_for_close()
}

pub fn notice_heading(kind: NoticeKind) -> &'static str {
    model::heading(kind)
}

pub fn warning_heading(kind: LibraryWarningKind) -> &'static str {
    match kind {
        LibraryWarningKind::Upgraded => model::LIBRARY_UPGRADED,
        LibraryWarningKind::Unlocked => model::LIBRARY_NOT_LOCKED,
        LibraryWarningKind::Settings => model::SETTINGS_FILE_PROBLEM,
        LibraryWarningKind::MapSource => model::MAP_SOURCE_UNAVAILABLE,
        LibraryWarningKind::Sidecars => model::XMP_SIDECARS_NOT_WRITTEN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notice_and_warning_headings_are_shared_constants() {
        assert_eq!(notice_heading(NoticeKind::MapSource), model::MAP_SOURCE_UNAVAILABLE);
        assert_eq!(warning_heading(LibraryWarningKind::Sidecars), model::XMP_SIDECARS_NOT_WRITTEN);
    }
}
