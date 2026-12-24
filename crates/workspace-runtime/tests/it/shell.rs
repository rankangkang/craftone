//! Shell/filter/prompt snapshots and command adaptation against real sessions.

use lightcraft_engine::{LibrarySource, Session, activity::Cancel as ActivityCancel, library::LibraryWarningKind};
use lightcraft_workspace_api::{
    chips::Intent as ChipIntent,
    empty_library::{ActionKind, Hint},
    filterbar::{
        ColorLabel, FilterField, FilterPatch, FilterValue, Flag, Intent as FilterIntent, KindChoice, MediaKind, NARROW_W, Page, Presentation,
        RatingOp,
    },
    host::{Close, Launch, NoticeKind},
    library_problem::{self as problem_api, Availability, Chooser, ChooserKey, Intent as ProblemIntent, RecentLibrary, WindowSnapshot},
    notices as notices_api,
};
use lightcraft_workspace_runtime::{WorkspaceRuntime, chips, empty_library, filterbar, library_problem, notices};
use serde_json::json;

#[test]
fn empty_library_predicates_and_snapshots_exclude_local_and_recently_deleted() {
    let session = Session::new();
    assert!(empty_library::is_empty(&session));
    assert!(empty_library::shown(&session));

    let desktop = empty_library::snapshot(true, Some(Hint::desktop(Some("Ctrl+I".into()))), true);
    assert_eq!(desktop.actions, vec![ActionKind::ImportPhotos, ActionKind::ImportLightroom]);
    assert!(desktop.workspace);
    assert_eq!(desktop.hint.as_ref().and_then(|hint| hint.shortcut.as_deref()), Some("Ctrl+I"));

    let browser = empty_library::snapshot(false, None, false);
    assert_eq!(browser.actions, vec![ActionKind::ImportPhotos]);
    assert!(browser.hint.is_none());
    assert!(!browser.workspace);

    let mut demo = Session::with_demo();
    assert!(!empty_library::is_empty(&demo));
    assert!(!empty_library::shown(&demo));
    let ids: Vec<u64> = demo.catalog.photos().map(|photo| photo.id.0).collect();
    demo.execute("library.select", &json!({"ids": ids})).unwrap();
    demo.execute("photo.delete", &json!({"ids": ids})).unwrap();
    assert!(empty_library::is_empty(&demo));
    assert!(empty_library::shown(&demo));
    demo.source = LibrarySource::RecentlyDeleted;
    assert!(!empty_library::shown(&demo));
    demo.source = LibrarySource::Folder;
    assert!(!empty_library::shown(&demo));
}

#[test]
fn chips_localize_remove_and_clear_against_the_current_generation() {
    let mut session = Session::with_demo();
    session.execute("library.filter", &json!({"text": "demo", "rating": 4})).unwrap();
    let model = chips::snapshot(&session);
    assert_eq!(model.library, session.library_generation());
    assert!(model.chips.len() >= 2);
    let text_chip = model.chips.iter().find(|chip| chip.clear_patch.clears_text()).expect("the search constraint has its own chip");
    let remove = ChipIntent::Remove { library: model.library, id: text_chip.id };
    assert!(chips::clears_text(&model, &remove));
    assert!(chips::clears_text(&model, &ChipIntent::ClearAll { library: model.library }));

    let localized = chips::snapshot_with(&session, |chip, _, _| format!("translated:{}", chip.label));
    assert!(localized.chips.iter().all(|chip| chip.label.starts_with("translated:")));

    let (command, params) = chips::command(&session, &model, &remove).unwrap();
    assert_eq!(command, "library.filter");
    session.execute(command, &params).unwrap();
    let after_remove = chips::snapshot(&session);
    assert_eq!(after_remove.chips.len(), model.chips.len() - 1);
    assert!(!after_remove.chips.iter().any(|chip| chip.clear_patch.clears_text()));

    let clear = ChipIntent::ClearAll { library: after_remove.library };
    let (command, params) = chips::command(&session, &after_remove, &clear).unwrap();
    assert_eq!((command, params.clone()), ("library.clearFilter", json!({})));
    session.execute(command, &params).unwrap();
    assert!(chips::snapshot(&session).chips.is_empty());

    let stale = ChipIntent::Remove { library: after_remove.library.wrapping_add(1), id: text_chip.id };
    assert!(chips::command(&session, &after_remove, &stale).is_err());
    let missing = ChipIntent::Remove { library: after_remove.library, id: usize::MAX };
    assert!(chips::command(&session, &after_remove, &missing).is_err());
}

fn filterbar_fixture() -> (Session, lightcraft_workspace_api::filterbar::Snapshot, filterbar::FilterValues, Vec<String>) {
    let mut session = Session::with_demo();
    session
        .execute(
            "library.filter",
            &json!({
                "rating": 4,
                "ratingOp": "exactly",
                "flags": ["pick"],
                "labels": ["red"],
                "unlabeled": true,
                "kind": "raw",
                "edited": true,
                "virtualCopy": false,
                "camera": "Alpha",
                "lens": "Beta",
                "keyword": "Gamma"
            }),
        )
        .unwrap();
    let values = filterbar::FilterValues {
        cameras: vec!["Alpha".into(), "Zulu".into()],
        lenses: vec!["Beta".into()],
        keywords: vec!["Gamma".into(), "Sunset".into()],
    };
    let label_names = vec!["Crimson".into(), "Gold".into(), "Leaf".into(), "Sky".into(), "Violet".into()];
    let model = filterbar::snapshot(
        &session,
        filterbar::State { presentation: Some(Presentation::Workspace(Some(Page::Properties))), label_names: label_names.clone() },
        &values,
    );
    (session, model, values, label_names)
}

#[test]
fn filterbar_snapshot_reads_filter_state_and_layout() {
    let (session, model, values, label_names) = filterbar_fixture();
    assert_eq!(model.library, session.library_generation());
    assert_eq!(model.rating, 4);
    assert_eq!(model.rating_op, RatingOp::Exactly);
    assert!(model.flags.contains(&Flag::Pick));
    assert!(model.labels.contains(&ColorLabel::Red));
    assert!(model.unlabeled);
    assert_eq!(model.kind, Some(MediaKind::Raw));
    assert_eq!(model.edited, Some(true));
    assert_eq!(model.virtual_copy, Some(false));
    assert_eq!(model.camera.as_deref(), Some("Alpha"));
    assert_eq!(model.lens.as_deref(), Some("Beta"));
    assert_eq!(model.keyword.as_deref(), Some("Gamma"));
    assert_eq!(model.cameras, values.cameras);
    assert_eq!(model.lenses, values.lenses);
    assert_eq!(model.keywords, values.keywords);
    assert_eq!(model.label_names, label_names);
    assert!(model.filtering);
    assert_eq!(model.presentation, Presentation::Workspace(Some(Page::Properties)));
    assert!(model.bar_layout(NARROW_W - 1.0).narrow);
    assert!(!model.bar_layout(NARROW_W).two_rows);
}

#[test]
fn filterbar_maps_commands_generation_targets_and_typed_roundtrip() {
    let (mut session, model, _, _) = filterbar_fixture();
    let patch = FilterPatch::kind(Some(MediaKind::Video));
    assert_eq!(
        filterbar::command(&session, &model, &FilterIntent::Filter(patch)).unwrap(),
        ("library.filter", json!({"kind": "video", "merged": null}))
    );
    assert_eq!(filterbar::command(&session, &model, &FilterIntent::SaveSmartAlbum).unwrap(), ("dialog.newSmartAlbum", json!({})));
    assert_eq!(filterbar::command(&session, &model, &FilterIntent::Clear).unwrap(), ("library.clearFilter", json!({})));
    assert_eq!(
        filterbar::command(&session, &model, &FilterIntent::ApplyPreset("Daylight".into())).unwrap(),
        ("filter.applyPreset", json!({"name": "Daylight"}))
    );
    assert_eq!(
        filterbar::command(&session, &model, &FilterIntent::DeletePreset("Daylight".into())).unwrap(),
        ("filter.deletePreset", json!({"name": "Daylight"}))
    );
    assert_eq!(filterbar::command(&session, &model, &FilterIntent::SavePreset).unwrap(), ("filter.savePreset", json!({})));
    assert!(filterbar::command(&session, &model, &FilterIntent::Filter(FilterPatch::new())).is_err());

    let mut stale = model.clone();
    stale.library = stale.library.wrapping_add(1);
    assert!(filterbar::command(&session, &stale, &FilterIntent::Clear).is_err());

    let roundtrip = FilterPatch::default()
        .set(FilterField::Flag, FilterValue::Null)
        .set(FilterField::Flags, FilterValue::Flags(vec![Flag::Pick, Flag::Reject]))
        .set(FilterField::Labels, FilterValue::Labels(vec![ColorLabel::Blue]))
        .set(FilterField::RatingOp, FilterValue::RatingOp(RatingOp::AtMost));
    let json = filterbar::patch_to_json(&roundtrip);
    assert_eq!(filterbar::patch_from_json(&json), roundtrip);
    assert_eq!(filterbar::kind_patch(KindChoice::HdrPanorama), KindChoice::HdrPanorama.patch());

    session.execute("photo.setMeta", &json!({"addKeywords": ["Zeta", "alpha"]})).unwrap();
    let current = filterbar::filter_values(&session.catalog);
    assert!(current.keywords.iter().any(|keyword| keyword == "Zeta"));
    assert!(current.keywords.iter().any(|keyword| keyword == "alpha"));
}

#[test]
fn notices_share_headings_and_close_follows_cancellable_work() {
    for (kind, expected) in [
        (NoticeKind::Upgraded, notices_api::LIBRARY_UPGRADED),
        (NoticeKind::Unlocked, notices_api::LIBRARY_NOT_LOCKED),
        (NoticeKind::Settings, notices_api::SETTINGS_FILE_PROBLEM),
        (NoticeKind::MapSource, notices_api::MAP_SOURCE_UNAVAILABLE),
        (NoticeKind::Sidecars, notices_api::XMP_SIDECARS_NOT_WRITTEN),
    ] {
        assert_eq!(notices::notice_heading(kind), expected);
    }
    for (kind, expected) in [
        (LibraryWarningKind::Upgraded, notices_api::LIBRARY_UPGRADED),
        (LibraryWarningKind::Unlocked, notices_api::LIBRARY_NOT_LOCKED),
        (LibraryWarningKind::Settings, notices_api::SETTINGS_FILE_PROBLEM),
        (LibraryWarningKind::MapSource, notices_api::MAP_SOURCE_UNAVAILABLE),
        (LibraryWarningKind::Sidecars, notices_api::XMP_SIDECARS_NOT_WRITTEN),
    ] {
        assert_eq!(notices::warning_heading(kind), expected);
    }

    let mut runtime = WorkspaceRuntime::new(Session::with_demo());
    let taken = notices::take(&mut runtime, false, false);
    assert_eq!(taken.library, runtime.library_generation());
    assert!(taken.warnings.is_empty());
    assert_eq!(notices::check_close(&mut runtime, false), Close::Ready);

    let task = runtime.session().activity.start("export", "Exporting", ActivityCancel::Yes);
    match notices::check_close(&mut runtime, false) {
        Close::Tasks(names) => assert!(names.iter().any(|name| name == "Exporting"), "{names:?}"),
        other => panic!("running cancellable work must prompt: {other:?}"),
    }
    assert!(notices::cancel_for_close(&mut runtime).is_ok());
    assert!(task.is_cancelled(), "closing cancels the task it asked about");
    drop(task);
    assert_eq!(notices::check_close(&mut runtime, false), Close::Ready);
    match notices::check_close(&mut runtime, true) {
        Close::Tasks(names) => assert!(names.iter().any(|name| name == "Importing"), "{names:?}"),
        other => panic!("pending imports must prompt: {other:?}"),
    }
}

fn recent_library_fixture() -> Vec<RecentLibrary> {
    vec![
        RecentLibrary {
            path: "/photos/missing".into(),
            opened: Some("2026-10-19T08:30:00".into()),
            unavailable: Some("gone".into()),
            ..Default::default()
        },
        RecentLibrary { path: "/photos/ready".into(), opened: Some("2026-10-20T08:30:00".into()), ..Default::default() },
        RecentLibrary { path: "/photos/checking".into(), checking: true, slow: true, ..Default::default() },
    ]
}

fn chooser_fixture() -> (Chooser, problem_api::ChooserSnapshot) {
    let chooser = Chooser { libraries: recent_library_fixture(), selected: Some(1), over: Some(7), ..Default::default() };
    let snapshot = library_problem::chooser_snapshot(&chooser, "last open failed", true, Some("/photos/ready"));
    (chooser, snapshot)
}

#[test]
fn launch_plan_prioritizes_memory_flag_env_and_ask() {
    let default = std::path::PathBuf::from("/libraries/default");
    assert_eq!(
        library_problem::launch_plan(true, Some("/flag".into()), Some("/env".into()), true, Some("/last"), Some(default.clone())),
        Launch::Open { dir: None, alt_asks: false, remembered: false }
    );
    assert_eq!(
        library_problem::launch_plan(false, Some("/flag".into()), Some("/env".into()), false, Some("/last"), Some(default.clone())),
        Launch::Open { dir: Some("/flag".into()), alt_asks: false, remembered: false }
    );
    assert_eq!(
        library_problem::launch_plan(false, None, Some("/env".into()), false, None, Some(default.clone())),
        Launch::Open { dir: Some("/env".into()), alt_asks: false, remembered: false }
    );
    assert_eq!(library_problem::launch_plan(false, None, None, true, Some("/last"), None), Launch::Ask);
    assert_eq!(
        library_problem::launch_plan(false, None, None, false, Some("/last"), Some(default.clone())),
        Launch::Open { dir: Some("/last".into()), alt_asks: true, remembered: true }
    );
    assert_eq!(
        library_problem::launch_plan(false, None, None, false, Some(""), Some(default.clone())),
        Launch::Open { dir: Some(default), alt_asks: true, remembered: false }
    );
}

#[test]
fn library_problem_snapshot_marks_checking_missing_and_open_now() {
    let recent = recent_library_fixture();
    assert_eq!(library_problem::initial_selection(&recent, "/photos/missing"), Some(1));
    assert_eq!(library_problem::initial_selection(&recent, "/photos/checking"), Some(2));
    assert_eq!(library_problem::initial_selection(&[], "/photos/any"), None);

    let (_, snapshot) = chooser_fixture();
    assert_eq!(snapshot.rows.len(), 3);
    assert_eq!(snapshot.rows[0].status, Availability::Missing("gone".into()));
    assert_eq!(snapshot.rows[1].status, Availability::Available);
    assert_eq!(snapshot.rows[1].last_opened.as_deref(), Some("2026-10-20"));
    assert!(snapshot.rows[1].open_now);
    assert_eq!(snapshot.rows[2].status, Availability::Checking { slow: true });
    assert_eq!(snapshot.over, Some(7));
    assert!(snapshot.selected_can_open());

    let later = library_problem::choose_later(&[(" /photos/a ".trim().into(), None), ("/photos/b".into(), Some("2026-01-02".into()))], "/photos/b");
    assert_eq!(later.selected, Some(1));
    assert!(later.libraries.iter().all(|library| library.checking && library.unavailable.is_none()));
    assert!(!later.asked && !later.touched);

    let error = library_problem::window_snapshot(None, "", "no home", true, true, None);
    assert_eq!(error.dialog_id(), problem_api::ERROR_WINDOW_ID);
    let WindowSnapshot::Error(error) = error else { panic!("expected the error window") };
    assert!(!error.can_retry, "an empty path has nothing to retry");
}

#[test]
fn library_problem_open_plans_and_commands_respect_generation() {
    let (_, snapshot) = chooser_fixture();
    let runtime = WorkspaceRuntime::new(Session::with_demo());
    let mut open_now = snapshot.clone();
    open_now.over = Some(runtime.library_generation());
    let plan = library_problem::open_selected(&runtime, &open_now, 1).unwrap();
    assert!(plan.keep_open_library);
    assert!(plan.command.is_none());
    let plan = library_problem::open_selected(&runtime, &snapshot, 1).unwrap();
    assert!(!plan.keep_open_library);
    assert_eq!(plan.command, Some(("app.openLibrary", json!({"path": "/photos/ready"}))));
    assert!(library_problem::open_selected(&runtime, &snapshot, 0).is_err());
    assert!(library_problem::open_selected(&runtime, &snapshot, 99).is_err());

    let window = WindowSnapshot::Chooser(snapshot.clone());
    assert_eq!(library_problem::command(&runtime, &window, &ProblemIntent::New).unwrap(), Some(("app.newLibrary", json!({}))));
    assert_eq!(library_problem::command(&runtime, &window, &ProblemIntent::Choose).unwrap(), Some(("app.openLibrary", json!({}))));
    assert_eq!(
        library_problem::command(&runtime, &window, &ProblemIntent::Open(1)).unwrap(),
        Some(("app.openLibrary", json!({"path": "/photos/ready"})))
    );
    assert!(library_problem::command(&runtime, &window, &ProblemIntent::Open(0)).is_err());
    for intent in [
        ProblemIntent::Select(1),
        ProblemIntent::Retry,
        ProblemIntent::Temporary,
        ProblemIntent::Quit,
        ProblemIntent::Forget(1),
        ProblemIntent::Keep,
        ProblemIntent::Reopen,
    ] {
        assert_eq!(library_problem::command(&runtime, &window, &intent).unwrap(), None, "{intent:?}");
    }

    assert_eq!(library_problem::retry_command("/photos/a"), ("app.openLibrary", json!({"path": "/photos/a"})));
    assert_eq!(library_problem::choose_command(), ("app.openLibrary", json!({})));
    let temporary = library_problem::temporary_session_plan();
    assert!(temporary.dismiss_window && temporary.move_pending_import_to_waiting);

    let up = problem_api::chooser_key(3, Some(2), None, ChooserKey::Up);
    assert_eq!(up.selected, Some(1));
    assert_eq!(problem_api::chooser_key(3, Some(2), Some(7), ChooserKey::Escape).intent, Some(ProblemIntent::Keep));
    assert_eq!(problem_api::chooser_key(3, Some(2), None, ChooserKey::Enter).intent, Some(ProblemIntent::Open(2)));
}
