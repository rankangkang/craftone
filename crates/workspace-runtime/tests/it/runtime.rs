//! Unified workspace runtime ownership, host adaptation and lifecycle behavior.
use std::path::PathBuf;
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    activity::Cancel as EngineCancel,
    catalog::{MemStore, Op, Photo, PhotoId, Source},
    library::LibraryStores,
};
use lightcraft_workspace_api::{
    DisplayMode, PhotoRef, PrecisionRequest, QuickFilter,
    activity::Cancel,
    host::{Close, NoticeKind},
};
use lightcraft_workspace_runtime::{HostProfile, WorkspaceRuntime};
use serde_json::json;

#[test]
fn constructors_apply_profiles_browser_preview_limit_and_background_segmentation() {
    let mut desktop_session = Session::new();
    desktop_session.segmenter.background = false;
    desktop_session.media.preview_capacity = 5;
    let desktop = WorkspaceRuntime::new(desktop_session);
    assert_eq!(desktop.profile(), HostProfile::Desktop);
    assert!(desktop.session().segmenter.background);
    assert_eq!(desktop.session().media.preview_capacity, 5, "desktop keeps the session's preview capacity");

    let mut browser_session = Session::new();
    browser_session.segmenter.background = false;
    let browser = WorkspaceRuntime::for_host(browser_session, HostProfile::Browser);
    assert_eq!(browser.profile(), HostProfile::Browser);
    assert!(browser.session().segmenter.background);
    assert_eq!(browser.session().media.preview_capacity, 3);

    let mut snapshot_session = Session::new();
    snapshot_session.segmenter.background = false;
    snapshot_session.media.preview_capacity = 7;
    let snapshot = WorkspaceRuntime::for_host(snapshot_session, HostProfile::Snapshot);
    assert_eq!(snapshot.profile(), HostProfile::Snapshot);
    assert!(snapshot.session().segmenter.background);
    assert_eq!(snapshot.session().media.preview_capacity, 7, "snapshot keeps the session's preview capacity");

    let mut runtime = WorkspaceRuntime::new(Session::with_demo());
    let generation = runtime.library_generation();
    runtime.session_mut().auto_sync = true;
    assert!(runtime.session().auto_sync);
    let session = runtime.into_session();
    assert!(session.auto_sync);
    assert_eq!(session.library_generation(), generation);
}

#[test]
fn execute_supports_undo_redo_and_rejects_cross_generation_cancellation() {
    let mut runtime = WorkspaceRuntime::new(Session::with_demo());
    assert!(!runtime.can_undo() && !runtime.can_redo());
    let id = runtime.active_photo_id().unwrap();
    let before = runtime.session().develop_of(id).unwrap().light.exposure;
    let changed = if before < 2.0 { before + 0.5 } else { before - 0.5 };

    runtime.execute("develop.set", &json!({"control": "light.exposure", "value": changed})).unwrap();
    assert_eq!(runtime.session().develop_of(id).unwrap().light.exposure, changed);
    assert!(runtime.can_undo() && !runtime.can_redo());
    runtime.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(runtime.session().develop_of(id).unwrap().light.exposure, before);
    assert!(!runtime.can_undo() && runtime.can_redo());
    runtime.execute("edit.redo", &json!({})).unwrap();
    assert_eq!(runtime.session().develop_of(id).unwrap().light.exposure, changed);
    assert!(runtime.can_undo() && !runtime.can_redo());
    assert!(runtime.execute("no.such.command", &json!({})).is_err());

    let mut other = WorkspaceRuntime::new(Session::with_demo());
    let guard = other.session_mut().activity.start("export", "Exporting", EngineCancel::Yes);
    let stale = Cancel { library: runtime.library_generation(), id: guard.id() };
    assert_ne!(stale.library, other.library_generation());
    assert!(other.cancel_task(stale).is_err());
    assert!(!guard.is_cancelled());

    let current = Cancel { library: other.library_generation(), id: guard.id() };
    other.cancel_task(current).unwrap();
    assert!(guard.is_cancelled());
}

#[test]
fn lightweight_queries_reflect_session_state() {
    let mut runtime = WorkspaceRuntime::new(Session::with_demo());
    assert!(!runtime.auto_sync());
    assert!(!runtime.filters_off());
    assert_eq!(runtime.interaction_serial(), None);

    runtime.execute("develop.autoSync", &json!({"on": true})).unwrap();
    assert!(runtime.auto_sync());
    runtime.execute("library.filter", &json!({"rating": 4})).unwrap();
    runtime.execute("library.toggleFilters", &json!({})).unwrap();
    assert!(runtime.filters_off());
    runtime.execute("library.toggleFilters", &json!({})).unwrap();
    assert!(!runtime.filters_off());

    runtime.execute("develop.beginInteraction", &json!({"label": "Exposure"})).unwrap();
    let serial = runtime.interaction_serial();
    assert!(serial.is_some());
    runtime.execute("develop.endInteraction", &json!({})).unwrap();
    assert_eq!(runtime.interaction_serial(), None);
}

#[test]
fn queries_status_filters_cache_and_backup_reflect_the_owned_session() {
    let mut session = Session::with_demo();
    let id = PhotoId(session.catalog.photos().map(|photo| photo.id.0).max().unwrap_or(0) + 1);
    let path = "/synthetic/runtime-original.jpg";
    let name = "runtime-original.jpg";
    session
        .commit(
            "Add file photo",
            Op::AddPhoto { photo: Box::new(Photo::new(id, Source::File { path: path.into() }, name, "JPEG", 640, 480, "2026-12-21T00:00:00")) },
        )
        .unwrap();
    let mut runtime = WorkspaceRuntime::new(session);

    runtime.execute("library.select", &json!({"ids": [id.0]})).unwrap();
    assert_eq!(runtime.active_photo_id(), Some(id));
    let active = runtime.active_photo_ref().unwrap();
    assert_eq!(active, runtime.photo_ref(id));
    assert_eq!(active.library, runtime.library_generation());
    assert!(runtime.photo_exists(id));
    assert!(!runtime.photo_exists(PhotoId(id.0 + 10_000)));
    assert_eq!(runtime.photo_file_name(id), Some(name));
    assert_eq!(runtime.active_original(), Some(path));
    assert_eq!(runtime.open_library_id(), None);
    assert_eq!(runtime.library_dir(), None);
    assert!(!runtime.has_unsaved_changes());

    let expected_first = runtime.session_mut().visible_shared().1.first().copied().unwrap();
    assert_eq!(runtime.first_visible(), Some(PhotoRef { library: runtime.library_generation(), id: expected_first.0 }));

    let initial_budget = runtime.cache_budget();
    assert!(initial_budget > 0);
    assert_eq!(initial_budget, runtime.session().cache_bytes());
    runtime.execute("library.preferences", &json!({"cacheMb": 128})).unwrap();
    assert_eq!(runtime.cache_budget(), 128 << 20);
    let cache = runtime.preview_cache();
    assert!(Arc::ptr_eq(&cache, &runtime.session().media.rendered));

    let keys = runtime.quick_filters();
    assert_eq!(keys.iter().map(|key| key.filter).collect::<Vec<_>>(), vec![QuickFilter::Picks, QuickFilter::FourOrMore, QuickFilter::Unrated]);
    runtime.execute("library.filter", &json!({"flag": "pick", "flags": [], "rating": 4, "ratingOp": "atLeast"})).unwrap();
    let keys = runtime.quick_filters();
    assert!(keys[0].selected && keys[1].selected && !keys[2].selected);
    runtime.execute("library.clearFilter", &json!({})).unwrap();

    let visible: Vec<u64> = runtime.session_mut().visible_shared().1.iter().take(2).map(|id| id.0).collect();
    runtime.execute("library.select", &json!({"ids": visible})).unwrap();
    runtime.execute("develop.autoSync", &json!({"on": true})).unwrap();
    let guard = runtime.session_mut().activity.start("export", "Exporting", EngineCancel::Yes);
    let visible_count = runtime.session_mut().visible_shared().1.len();
    let (status, tasks) = runtime.status();
    assert_eq!(status.selected, 2);
    assert_eq!(status.visible, visible_count);
    assert!(status.dimensions.is_some());
    assert!(status.syncing && status.has_tasks);
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, guard.id());
    assert_eq!(tasks[0].label, "Exporting");
    drop(guard);
    let (status, tasks) = runtime.status();
    assert!(!status.has_tasks && tasks.is_empty());

    let backup = runtime.backup_request();
    assert_eq!(backup.photos, runtime.session().catalog.len());
    assert_eq!(backup.unsaved, runtime.session().unsaved());
    let originals: Vec<_> = backup.originals.collect();
    assert!(originals.contains(&(path, name)));
}

#[test]
fn storage_and_lifecycle_host_capabilities_follow_the_workspace_contract() {
    let catalog = MemStore::new();
    let files = MemStore::new();
    let mut session = Session::new();
    let stores = LibraryStores { dir: "runtime-memory".into(), catalog: Box::new(catalog.clone()), files: Box::new(files.clone()), on_disk: false };
    session.open_library_in(stores, true).unwrap();
    let mut runtime = WorkspaceRuntime::new(session);
    let generation = runtime.library_generation();
    assert_eq!(runtime.open_library_id(), Some(generation));
    assert_eq!(runtime.library_dir(), None);

    let visible = runtime.session_mut().visible_shared().1;
    let active = runtime.session().selection.active;
    let chosen = visible.iter().copied().find(|id| Some(*id) != active).unwrap();
    runtime.execute("library.select", &json!({"ids": [chosen.0]})).unwrap();
    runtime.storage().save_view();
    assert!(files.get("view.json").is_some(), "save_view persists the selected view");
    let notices = runtime.take_notices(false, false);
    assert_eq!(notices.library, generation);
    assert!(notices.warnings.is_empty());
    assert!(notices.disk.is_none() && notices.poll.is_none() && notices.gpu.is_none());

    assert_eq!(runtime.check_close(false), Close::Ready);
    runtime.storage().close().unwrap();
    assert!(catalog.get("catalog.snap").is_some(), "close writes the closing snapshot");
    assert_eq!(runtime.open_library_id(), Some(generation));
    assert!(!runtime.has_unsaved_changes());
    assert_eq!(runtime.library_generation(), generation);
}

#[test]
fn close_checks_include_unlisted_imports_and_cancel_for_close_stops_tasks() {
    let mut runtime = WorkspaceRuntime::new(Session::with_demo());
    assert_eq!(runtime.check_close(false), Close::Ready);
    assert!(matches!(runtime.check_close(true), Close::Tasks(labels) if labels == ["Importing"]));

    let guard = runtime.session_mut().activity.start("export", "Exporting", EngineCancel::Yes);
    assert!(matches!(runtime.check_close(false), Close::Tasks(labels) if labels.iter().any(|label| label == "Exporting")));
    runtime.cancel_for_close().unwrap();
    assert!(guard.is_cancelled());
    assert_eq!(runtime.check_close(false), Close::Ready);
}

#[test]
fn opened_library_exposes_upgrade_notices_and_upgrade_files() {
    let scratch = Scratch::new("upgrade");
    let library = scratch.0.join("library");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(library.join("catalog.snap"), include_str!("../../../catalog/src/fixtures/v6-catalog.snap.json")).unwrap();
    std::fs::write(library.join("catalog.log"), include_str!("../../../catalog/src/fixtures/v6-catalog.log.jsonl")).unwrap();

    let mut session = Session::new();
    session.open_library(&library, false).unwrap();
    let mut runtime = WorkspaceRuntime::new(session);
    let generation = runtime.library_generation();
    assert_eq!(runtime.open_library_id(), Some(generation));
    assert_eq!(runtime.library_dir(), Some(library.as_path()));
    assert_eq!(runtime.has_unsaved_changes(), runtime.session().unsaved().is_some());

    let notices = runtime.take_notices(false, false);
    assert_eq!(notices.library, generation);
    let upgrade = notices.warnings.iter().find(|notice| notice.kind == NoticeKind::Upgraded).unwrap();
    let kept = runtime.upgrade_files(&upgrade.text).unwrap();
    assert!(kept.iter().any(|name| name.contains("catalog.snap.v6-8")));
    assert!(runtime.upgrade_files("not a library warning").is_none());

    runtime.storage().close().unwrap();
}

#[test]
fn begin_and_accept_precision_only_publish_the_current_frame() {
    let mut runtime = WorkspaceRuntime::new(Session::with_demo());
    let request =
        PrecisionRequest { photo: runtime.active_photo_ref().unwrap(), mode: DisplayMode::P3, size: [300, 200], origin: [15, 20], extent: [80, 60] };
    let stale_job = runtime.begin_precision(request).unwrap();
    let stale_key = stale_job.key();
    let stale_frame = stale_job.render(super::pack).unwrap();
    let current = runtime.session().develop_of(PhotoId(request.photo.id)).unwrap().light.exposure;
    let changed = if current < 2.0 { current + 0.5 } else { current - 0.5 };
    runtime.execute("develop.set", &json!({"control": "light.exposure", "value": changed})).unwrap();

    let current_job = runtime.begin_precision(request).unwrap();
    let current_key = current_job.key();
    assert_ne!(stale_key, current_key);
    assert!(runtime.accept_precision(stale_frame, current_key).is_none());
    let current_frame = current_job.render(super::pack).unwrap();
    let expected: usize = request.extent.iter().product();
    assert_eq!(runtime.accept_precision(current_frame, current_key), Some(expected));
    assert!(runtime.begin_precision(PrecisionRequest { mode: DisplayMode::Standard, ..request }).is_err());
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("lc-workspace-runtime-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
