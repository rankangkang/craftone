//! Import Review session conversion, validation, preflight and option builders.

use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::{AlbumId, PhotoId},
    import::{ImportCandidate, ImportUprightMode, ImportWarning, ImportWarningCode},
};
use lightcraft_workspace_api::{
    dialogs::import as api,
    files::{AlbumEntry, ImportDraft, ImportReview, NamePreview, Number, TemplateHelp, Transfer},
    saved::PresetMenu,
};

use crate::intake::{self, AlbumChoices, ImportTask};
use crate::saved::PresetCache;

/// Another library opened while the review was waiting.
pub const STALE_LIBRARY: &str = "another library was opened since the photos were scanned: nothing was imported";

/// Borrow one engine candidate as the pure review model.
pub fn candidate(c: &ImportCandidate) -> api::Candidate<'_> {
    api::Candidate {
        path: &c.path,
        name: &c.name,
        format: &c.format,
        width: c.width,
        height: c.height,
        file_size: c.file_size,
        captured: c.captured.as_deref(),
        duplicate: c.duplicate.as_deref(),
        existing: c.existing,
        local: c.local,
        browsed_twin: c.browsed_twin.as_deref(),
        error: c.error.as_deref(),
        in_trash: false,
    }
}

/// Borrow one engine candidate with its Recently Deleted state.
pub fn candidate_with_trash(c: &ImportCandidate, in_trash: bool) -> api::Candidate<'_> {
    api::Candidate { in_trash, ..candidate(c) }
}

/// Borrow every engine candidate as a pure snapshot.
pub fn candidates<'a>(candidates: &'a [ImportCandidate], trashed: &[bool]) -> Vec<api::Candidate<'a>> {
    candidates.iter().enumerate().map(|(i, c)| candidate_with_trash(c, trashed.get(i).copied().unwrap_or(false))).collect()
}

/// Which candidates' existing library photos are in Recently Deleted.
pub fn trashed_flags(session: &Session, candidates: &[ImportCandidate]) -> Vec<bool> {
    candidates
        .iter()
        .map(|c| c.duplicate.is_some() && c.existing.is_some_and(|id| session.catalog.photo(PhotoId(id)).is_some_and(|photo| photo.deleted)))
        .collect()
}

/// The initial selection state of a finished scan.
pub struct ScanState {
    pub selection: api::Selection,
    pub album: Option<u64>,
}

/// Apply the review's initial policy to a scan result.
pub fn scan_state(session: &Session, candidates: &[ImportCandidate], copy: bool, album: Option<u64>) -> ScanState {
    let trashed = trashed_flags(session, candidates);
    let snap = self::candidates(candidates, &trashed);
    let mut selection = api::Selection::new(&snap);
    selection.set_trashed(&snap, trashed);
    selection.set_transfer(&snap, copy, false);
    // only an album the review offers (it may have been deleted while the scan ran)
    let album = album.filter(|id| session.catalog.album(AlbumId(*id)).is_some_and(|a| !a.folder && !a.is_smart()));
    ScanState { selection, album }
}

/// Whether the review still belongs to the open library.
pub fn in_library(session: &Session, library: Option<u64>) -> bool {
    library.is_none_or(|generation| generation == session.library_generation())
}

/// Refuse a stale review before any command creates an album or copies files.
pub fn check_library(session: &Session, library: Option<u64>) -> Result<(), String> {
    if in_library(session, library) { Ok(()) } else { Err(STALE_LIBRARY.to_owned()) }
}

/// Why an import, browse or scan request cannot start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocker {
    Synchronizing,
    LightroomImport,
    StaleLibrary,
    ImportRunning,
    BrowseImportRunning,
    ScanRunning,
    ReviewPending,
}

impl Blocker {
    pub const fn message(self) -> &'static str {
        match self {
            Blocker::Synchronizing => "A folder is being synchronized",
            Blocker::LightroomImport => "Finish Lightroom catalog import before adding photos",
            Blocker::StaleLibrary => STALE_LIBRARY,
            Blocker::ImportRunning => "An import is running",
            Blocker::BrowseImportRunning => "an import is running",
            Blocker::ScanRunning => "a scan is already running",
            Blocker::ReviewPending => "an import review is waiting for the open dialog to close",
        }
    }
}

pub fn sync_preflight(sync: bool) -> Result<(), Blocker> {
    if sync { Err(Blocker::Synchronizing) } else { Ok(()) }
}

pub fn open_preflight(scan_running: bool, review_pending: bool) -> Result<(), Blocker> {
    if scan_running {
        Err(Blocker::ScanRunning)
    } else if review_pending {
        Err(Blocker::ReviewPending)
    } else {
        Ok(())
    }
}

pub fn browse_preflight(blocking_scan: bool, blocking_import: bool) -> Result<(), Blocker> {
    if blocking_scan || blocking_import { Err(Blocker::BrowseImportRunning) } else { Ok(()) }
}

/// Refuse starting an import from a reviewed dialog before changing anything.
pub fn start_preflight(sync: bool, lightroom: bool, library_ok: bool, import_running: bool, scan_browsing: bool) -> Result<(), Blocker> {
    if sync {
        return Err(Blocker::Synchronizing);
    }
    if lightroom {
        return Err(Blocker::LightroomImport);
    }
    if !library_ok {
        return Err(Blocker::StaleLibrary);
    }
    if import_running || scan_browsing { Err(Blocker::ImportRunning) } else { Ok(()) }
}

/// Refuse a direct paths import while another import, scan or pending review owns the window.
pub fn start_paths_preflight(sync: bool, import_running: bool, scan_running: bool, review_pending: bool) -> Result<(), Blocker> {
    if sync {
        Err(Blocker::Synchronizing)
    } else if import_running || scan_running || review_pending {
        Err(Blocker::ImportRunning)
    } else {
        Ok(())
    }
}

/// Where the first selected photo would be copied to, for the review's example line.
pub fn example_destination(
    session: &Session,
    selected: Option<api::Candidate<'_>>,
    destination: &str,
    organize: &str,
    folder_template: &str,
    rename: &str,
) -> Option<String> {
    let root = intake::destination_root(session, destination);
    example_under(session, selected, root, organize, folder_template, rename)
}

/// Where the backup of the first selected photo would go.
pub fn example_backup(
    session: &Session,
    selected: Option<api::Candidate<'_>>,
    backup: &str,
    organize: &str,
    folder_template: &str,
    rename: &str,
) -> Option<String> {
    let root = backup.trim().trim_end_matches(['/', '\\']);
    if root.is_empty() {
        return None;
    }
    example_under(session, selected, root.to_string(), organize, folder_template, rename)
}

fn example_under(
    session: &Session,
    selected: Option<api::Candidate<'_>>,
    root: String,
    organize: &str,
    folder_template: &str,
    rename: &str,
) -> Option<String> {
    let c = selected?;
    intake::name_preview(
        session,
        NamePreview {
            library: session.library_generation(),
            path: c.path,
            name: c.name,
            format: c.format,
            captured: c.captured,
            destination: "",
            organize,
            folder_template,
            rename,
        },
        root,
    )
}

/// Validate and build the import worker task from a reviewed draft.
pub fn start_task(
    session: &mut Session,
    candidates: &[ImportCandidate],
    selection: &api::Selection,
    draft: &ImportDraft,
    library: Option<u64>,
) -> Result<ImportTask, String> {
    let snap = self::candidates(candidates, &selection.trashed);
    let queue = selection.selected_paths(&snap);
    let transfer = match (draft.copy, draft.move_files) {
        (false, _) => Transfer::Add,
        (true, false) => Transfer::Copy { dng: draft.dng },
        (true, true) => Transfer::Move,
    };
    ImportTask::from_review(
        session,
        queue,
        ImportReview {
            library,
            transfer,
            album: draft.album,
            keywords: &draft.keywords,
            recipe: &draft.recipe,
            on_deleted: &draft.on_deleted,
            new_album: &draft.new_album,
            preset: &draft.preset,
            metadata_preset: &draft.metadata_preset,
            destination: &draft.destination,
            organize: &draft.organize,
            folder_template: &draft.folder_template,
            rename: &draft.rename,
            backup: &draft.backup,
        },
    )
}

/// The album choices currently in the catalog, cached by library generation and revision.
pub fn albums(session: &Session, cache: &mut AlbumChoices) -> Arc<Vec<AlbumEntry>> {
    cache.read(session)
}

/// The preset menu currently in the library, cached by generation.
pub fn presets(cache: &mut PresetCache, session: &Session) -> Arc<PresetMenu> {
    cache.read(session)
}

/// The metadata preset names offered by the review.
pub fn metadata_presets(session: &Session) -> Vec<String> {
    session.metadata_presets.iter().map(|preset| preset.name.clone()).collect()
}

/// The batch-edit recipe controls offered by the review.
pub fn recipe_options() -> &'static [Number<'static>] {
    intake::recipe_controls()
}

/// The rename and folder template help offered by the review.
pub fn template_help() -> &'static TemplateHelp {
    intake::template_help()
}

/// Whether the draft sets anything that applies to new files only.
pub fn has_options(draft: &ImportDraft) -> bool {
    api::has_options(&draft.keywords, &draft.preset, &draft.metadata_preset)
}

/// Convert one engine XMP warning into the pure review model.
pub fn warning(warning: &ImportWarning) -> api::Warning {
    let code = match warning.code {
        ImportWarningCode::CameraProfile => api::WarningCode::CameraProfile,
        ImportWarningCode::UprightGeometry => api::WarningCode::UprightGeometry,
        ImportWarningCode::UnmappedXmp => api::WarningCode::UnmappedXmp,
    };
    let mode = warning.mode.map(|mode| match mode {
        ImportUprightMode::Off => api::UprightMode::Off,
        ImportUprightMode::Auto => api::UprightMode::Auto,
        ImportUprightMode::Level => api::UprightMode::Level,
        ImportUprightMode::Vertical => api::UprightMode::Vertical,
        ImportUprightMode::Full => api::UprightMode::Full,
        ImportUprightMode::Guided => api::UprightMode::Guided,
        ImportUprightMode::Unknown => api::UprightMode::Unknown,
    });
    api::Warning { path: warning.path.clone(), code, profile: warning.profile.clone(), mode, fields: warning.fields.clone() }
}

/// Group, cap and convert engine XMP warnings for the finish toast.
pub fn warning_summary(warnings: &[ImportWarning]) -> api::WarningSummary {
    let converted: Vec<api::Warning> = warnings.iter().map(warning).collect();
    let groups = api::grouped_warnings(&converted);
    let more = groups.len().saturating_sub(api::MAX_WARNING_LINES);
    let lines = groups.into_iter().take(api::MAX_WARNING_LINES).collect();
    api::WarningSummary { total: warnings.len(), lines, more }
}
