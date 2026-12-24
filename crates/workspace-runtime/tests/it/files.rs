use lightcraft_engine::{Session, activity::Cancel, catalog::PhotoId, export::write_file_new};
use lightcraft_workspace_runtime::{
    cancel,
    delivery::{Images, Output, Variants},
    host::CopyPlan,
    intake::{ImportState, ImportTask},
    jobs::{End, Search, TransferStart, transfer},
    render::{Pack, Schedule, Slot},
    worker::{Update, Work},
};
use serde_json::json;
use std::{path::PathBuf, time::Duration};

struct Library(PathBuf);
impl Library {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("craftone-{name}-{}", std::process::id()));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn session(&self) -> Session {
        let mut s = Session::new().with_fs();
        s.open_library(self.0.join("demo"), true).unwrap();
        s
    }
}
impl Drop for Library {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn failed_delivery_reopens_and_resumes_once_without_overwriting() {
    let root = Library::new("retry");
    let mut s = root.session();
    let dir = root.0.join("out");
    let plan = Images::prepare(&mut s, &json!({"dir":dir,"longEdge":72,"ids":[1]}), String::new(), false).unwrap();
    let mut calls = 0;
    let result = plan.deliver(
        &mut s,
        Output::Inline(&mut |_, _| {
            calls += 1;
            Err("disk full".into())
        }),
    );
    assert!(result.is_err());
    assert_eq!(calls, 1);
    let job = s.execute("export.history", &json!({})).unwrap()["jobs"][0]["id"].clone();
    assert!(job.is_string());
    s.close_library().unwrap();
    drop(s);
    let mut reopened = root.session();
    let params = json!({"resume":job,"dir":dir});
    let retry = Variants::prepare(&mut reopened, &params).unwrap().inline(&mut write_file_new).unwrap();
    assert_eq!(retry["written"], 1);
    let path = retry["files"][0]["path"].as_str().unwrap();
    let before = std::fs::read(path).unwrap();
    let verified = Variants::prepare(&mut reopened, &params).unwrap().inline(&mut |_, _| panic!("verified output written again")).unwrap();
    assert_eq!(verified["verified"], 1);
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn backup_restores_to_a_new_library_without_replacing_the_open_one() {
    let root = Library::new("restore");
    let mut s = root.session();
    let generation = s.library_generation();
    let total = s.catalog.len();
    s.execute("photo.rate", &json!({"ids":[1],"rating":4})).unwrap();
    let out = root.0.to_string_lossy().into_owned();
    let guard = s.activity.start("archive", "Backup", Cancel::Yes);
    let copy = CopyPlan::prepare(&mut s, "file.backupLibrary", None, out.clone()).unwrap().run(guard.handle()).unwrap();
    s.execute("photo.rate", &json!({"ids":[1],"rating":2})).unwrap();
    let restored =
        CopyPlan::prepare(&mut s, "file.restoreLibrary", Some(copy.path.to_string_lossy().into_owned()), out).unwrap().run(guard.handle()).unwrap();
    assert_eq!(s.library_generation(), generation);
    let mut check = Session::new();
    check.open_library(restored.path, false).unwrap();
    assert_eq!(check.catalog.len(), total);
    assert_ne!(s.catalog.photo(PhotoId(1)).unwrap().rating, check.catalog.photo(PhotoId(1)).unwrap().rating);
    check.close_library().unwrap();
}

#[test]
fn old_work_cannot_target_reused_ids_after_a_switch() {
    let mut s = Session::with_demo();
    let mut next = Session::with_demo();
    let guard = next.activity.start("export", "Exporting", Cancel::Yes);
    let stale = lightcraft_workspace_api::activity::Cancel { library: s.library_generation(), id: guard.id() };
    assert!(cancel(&mut next, stale).is_err() && !guard.is_cancelled());
    let plan = Images::prepare(&mut s, &json!({"path":"unused.jpg"}), String::new(), false).unwrap();
    assert!(plan.deliver(&mut next, Output::Inline(&mut |_, _| panic!("stale export"))).is_err());
    let mut import = ImportTask::new(&s, vec!["never-opened.png".into()], json!({}), 0, false);
    assert!(matches!(import.advance(&mut next, std::task::Waker::noop()), Ok(ImportState::Obsolete)));
    let search = Search::prepare(&mut s, &json!({"id":1})).unwrap();
    search.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    let activity = s.activity.start("search", "Search", Cancel::Yes);
    assert!(matches!(search.run(activity.handle()).finish(&mut next), End::Dropped(_)));
    assert!(next.signatures.is_empty());
    assert!(next.activity.list().len() == 1);
}

#[test]
fn inline_transfer_matches_registered_command_and_undo() {
    let mut s = Session::with_demo();
    let mut direct = Session::with_demo();
    for session in [&mut s, &mut direct] {
        session.execute("library.select", &json!({"ids":[1],"active":1})).unwrap();
        session.execute("develop.set", &json!({"control":"light.exposure","value":1.25})).unwrap();
        session.execute("library.select", &json!({"ids":[1,2],"active":1})).unwrap();
    }
    let before = s.develop_of(PhotoId(2)).unwrap();
    let params = json!({"groups":["light","spots"]});
    let id = "develop.sync";
    let count = s.commits();
    let expected = direct.execute(id, &params).unwrap();
    let start = transfer(&mut s, id, &params, false, "Sync").unwrap().unwrap();
    let TransferStart::Applied(reply) = start else { panic!("cheap settings transfer ran on a worker") };
    assert_eq!(reply, expected);
    assert_eq!(s.journal, direct.journal);
    assert_eq!(s.commits(), count + 1);
    assert_eq!(s.develop_of(PhotoId(2)), direct.develop_of(PhotoId(2)));
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.develop_of(PhotoId(2)).unwrap(), before);
}

#[test]
fn cancellation_after_analysis_before_owner_poll_discards_the_transfer() {
    use std::sync::{Arc, mpsc};
    struct Wake(mpsc::Sender<()>);
    impl std::task::Wake for Wake {
        fn wake(self: Arc<Self>) {
            self.0.send(()).unwrap()
        }
    }
    let mut s = Session::with_demo();
    s.execute("library.select", &json!({"ids":[1]})).unwrap();
    s.execute("mask.add", &json!({"kind":"linear"})).unwrap();
    s.execute("library.select", &json!({"ids":[1,2,3,4,5,6,7,8,9,10],"active":1})).unwrap();
    let start = transfer(&mut s, "develop.sync", &json!({"groups":["masks"]}), false, "Sync").unwrap().unwrap();
    let TransferStart::Worker(job) = start else { panic!("large transfer must be deferred") };
    let (tx, rx) = mpsc::channel();
    let mut job = Work::Transfer(job).start(&s, "Sync", Some(Arc::new(Wake(tx)).into())).unwrap();
    let count = s.commits();
    rx.recv_timeout(Duration::from_secs(60)).unwrap();
    let id = s.activity.list()[0].id;
    s.execute("activity.cancel", &json!({"id":id})).unwrap();
    assert!(matches!(job.poll(&mut s), Ok(Update::Transfer(None))));
    assert_eq!(s.commits(), count);
    assert!(s.activity.list().is_empty());
    assert!(job.poll(&mut s).is_err());
}

struct NoTexture;
impl Pack for NoTexture {
    type Image = ();
    fn pack(_: &lightcraft_engine::media::RenderResult) -> Option<()> {
        None
    }
}
#[test]
fn queued_pixels_belong_to_one_library_and_one_cache_generation() {
    let mut s = Session::with_demo();
    let mut next = Session::with_demo();
    let mut scheduler = Schedule::<NoTexture>::new(0);
    scheduler.bind(&s);
    scheduler.request(Slot::Main, s.loupe_job(PhotoId(1), 64, 64, true).unwrap(), 100, None);
    scheduler.run_inline(1);
    let (slot, done, _) = scheduler.next_native().unwrap();
    let before = next.media.source_usage();
    assert!(scheduler.accept(&mut next, slot, &done.result, None).is_none());
    assert_eq!(next.media.source_usage(), before);
    s.media.rendered.clear();
    assert!(scheduler.accept(&mut s, slot, &done.result, None).is_none());
    scheduler.bind(&s);
    assert!(scheduler.pending.is_empty());
}

#[test]
fn a_stopped_scan_does_not_return_probes_to_a_replacement_library() {
    use lightcraft_workspace_runtime::scan::{ScanEnd, StoppingScans};
    let s = Session::new();
    let mut next = Session::new();
    let mut stopping = StoppingScans::default();
    let (tx, rx) = std::sync::mpsc::channel();
    stopping.stop(s.library_generation(), rx);
    let probes = std::collections::HashMap::from([("old.png".into(), Default::default())]);
    tx.send(ScanEnd::Stopped { probes, failed: false }).unwrap();
    assert!(!stopping.collect(&mut next));
    assert!(next.import_probes.is_empty());
}

#[test]
fn relink_and_watched_folder_results_do_not_cross_an_open_library() {
    use lightcraft_workspace_runtime::{
        maintenance::{Check, Report},
        worker::Running,
    };
    let root = Library::new("queued-folders");
    let mut first = root.session();
    let shared = root.0.to_string_lossy().into_owned();
    first.import_defaults.auto_folder = Some(shared.clone());
    let mut watch = Running::watch(&first, "Auto Import", shared.clone(), None).unwrap();
    assert!(first.activity.list().is_empty());
    let mut find = Check::find(&first, shared.clone(), None).start(&first, "Find Missing Photos", None).unwrap();
    let mut next = Session::with_demo();
    next.import_defaults.auto_folder = Some(shared);
    let mut drain = |job: &mut Running| {
        let start = std::time::Instant::now();
        loop {
            match job.poll(&mut next) {
                Ok(result) => break result,
                Err(std::sync::mpsc::TryRecvError::Empty) if start.elapsed() < Duration::from_secs(30) => std::thread::yield_now(),
                Err(e) => panic!("{e}"),
            }
        }
    };
    assert!(matches!(drain(&mut watch), Update::Obsolete));
    assert!(matches!(drain(&mut find), Update::Check(Report::Find(Err(message))) if message.contains("another library")));
    assert!(first.activity.list().is_empty());
}

#[test]
fn album_choices_reuse_rows_and_invalidate_on_commands_and_library_replacement() {
    use lightcraft_workspace_runtime::intake::AlbumChoices;
    let mut s = Session::with_demo();
    let mut cache = AlbumChoices::default();
    let before = cache.read(&s);
    assert!(std::sync::Arc::ptr_eq(&before, &cache.read(&s)));
    let r = s.execute("album.create", &json!({"name":"P7 synthetic destination"})).unwrap();
    let made = r["id"].as_u64().unwrap();
    let after = cache.read(&s);
    assert!(!std::sync::Arc::ptr_eq(&before, &after));
    assert!(after.iter().any(|a| a.id == made && a.name == "P7 synthetic destination" && !a.folder && !a.smart));
    let next = Session::with_demo();
    let replaced = cache.read(&next);
    assert!(!std::sync::Arc::ptr_eq(&after, &replaced));
    assert!(!replaced.iter().any(|a| a.name == "P7 synthetic destination"));
}
#[test]
fn import_recipe_and_browser_requests_cannot_commit_to_a_replacement_library() {
    use lightcraft_workspace_api::{
        files::SaveImportRecipe,
        printing::{TemplateIntent, TemplateRequest},
    };
    use lightcraft_workspace_runtime::{intake, printing};
    let mut first = Session::with_demo();
    let next = Session::with_demo();
    let recipe = std::collections::BTreeMap::from([("light.exposure".into(), 0.4)]);
    let request = SaveImportRecipe { library: first.library_generation(), name: " P7 synthetic recipe ", recipe: &recipe };
    assert!(intake::recipe_command(&next, request).is_err());
    let request = SaveImportRecipe { library: first.library_generation(), name: " P7 synthetic recipe ", recipe: &recipe };
    let (cmd, p) = intake::recipe_command(&first, request).unwrap();
    let saved = first.execute(cmd, &p).unwrap();
    let preset = first.presets.iter().find(|p| Some(p.id.as_str()) == saved["id"].as_str()).unwrap();
    assert_eq!(preset.name, "P7 synthetic recipe");
    assert!(!next.presets.iter().any(|p| p.name == "P7 synthetic recipe"));
    let request = TemplateRequest { library: first.library_generation(), action: TemplateIntent::CreateFolder("P7 synthetic folder".into()) };
    assert!(printing::browser_command(&next, &request, None).is_err());
    let (cmd, p) = printing::browser_command(&first, &request, None).unwrap();
    let reply = first.execute(cmd, &p).unwrap();
    let result = printing::browser_result(&reply);
    assert_eq!(result.name.as_deref(), Some("P7 synthetic folder"));
    assert!(next.print_template_folders.iter().all(|f| f != "P7 synthetic folder"));
}
