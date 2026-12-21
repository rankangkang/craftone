//! Typed workspace-bar snapshots and registered-command adaptation against real sessions.

use lightcraft_engine::Session;
use lightcraft_workspace_api::{bottombar as bottom_api, strip as strip_api, topbar as top_api};
use lightcraft_workspace_runtime::{bottombar as bottom_runtime, strip as strip_runtime, topbar as top_runtime};
use serde_json::json;

fn demo_ids(session: &mut Session) -> Vec<u64> {
    session.visible_shared().1.iter().map(|id| id.0).collect()
}

#[test]
fn topbar_snapshot_reads_filters_and_maps_controls_to_registered_commands() {
    let mut session = Session::with_demo();
    let state = || top_runtime::State {
        search: "moss".into(),
        filter_bar: true,
        left_panel: true,
        appearance: top_api::AppearanceMode::Dark,
        favorite_themes: vec!["paper".into()],
        selected_theme: "charcoal".into(),
        workspace_controls: true,
        import_shortcut: Some("Ctrl+O".into()),
        ..Default::default()
    };

    let before = top_runtime::snapshot(&session, state());
    assert_eq!(before.search.library, session.library_generation());
    assert_eq!(before.search.text, "moss");
    assert!(before.filters.bar);
    assert!(!before.filters.active);
    assert_eq!(before.appearance, top_api::AppearanceMode::Dark);
    assert_eq!(before.import_shortcut.as_deref(), Some("Ctrl+O"));

    session.execute("library.filter", &json!({"rating": 4, "flag": "pick"})).unwrap();
    let snapshot = top_runtime::snapshot(&session, state());
    assert!(snapshot.filters.active);
    assert!(snapshot.filters.count > before.filters.count);
    assert!(snapshot.filters.filtering());

    for (action, expected) in [
        (top_api::Action::ToggleLeftPanel, ("view.leftPanel", json!({}))),
        (top_api::Action::Back, ("view.back", json!({}))),
        (top_api::Action::ToggleFilterBar, ("view.filterBar", json!({}))),
        (top_api::Action::CycleAppearance, ("view.appearance", json!({}))),
        (top_api::Action::OpenAppearanceSettings, ("app.settings", json!({"tab": "interface"}))),
        (top_api::Action::SelectTheme { id: "paper".into() }, ("view.theme", json!({"theme": "paper"}))),
        (top_api::Action::Discord, ("app.discord", json!({}))),
        (top_api::Action::KeyboardShortcuts, ("app.shortcuts", json!({}))),
        (top_api::Action::Export, ("dialog.export", json!({}))),
        (top_api::Action::ImportPhotos, ("file.addPhotos", json!({}))),
        (top_api::Action::Activity, ("panel.activity", json!({}))),
    ] {
        assert_eq!(top_runtime::command(&session, &snapshot, &action).unwrap(), expected, "{action:?}");
    }

    let current = top_api::Action::Search { library: snapshot.search.library, text: "fern".into() };
    assert_eq!(top_runtime::command(&session, &snapshot, &current).unwrap(), ("library.filter", json!({"text": "fern"})));
    let stale_search = top_api::Action::Search { library: snapshot.search.library.wrapping_add(1), text: "fern".into() };
    assert!(top_runtime::command(&session, &snapshot, &stale_search).is_err());

    let unknown_theme = top_api::Action::SelectTheme { id: "silver".into() };
    assert!(top_runtime::command(&session, &snapshot, &unknown_theme).is_err());

    let mut stale = snapshot.clone();
    stale.search.library = stale.search.library.wrapping_add(1);
    assert!(top_runtime::command(&session, &stale, &top_api::Action::ToggleLeftPanel).is_err());
    assert!(top_runtime::command(&session, &stale, &top_api::Action::Back).is_err());
    assert!(top_runtime::command(&session, &stale, &top_api::Action::OpenAppearanceSettings).is_err());
}

#[test]
fn topbar_search_actions_ignore_unchanged_text_and_track_layout_facts() {
    let session = Session::with_demo();
    let state = top_runtime::State { search: "moss".into(), ..Default::default() };
    let snapshot = top_runtime::snapshot(&session, state.clone());
    assert!(snapshot.unsaved.is_none());
    assert!(top_runtime::search_action(&snapshot, "moss".into()).is_none());
    assert_eq!(
        top_runtime::search_action(&snapshot, "fern".into()),
        Some(top_api::Action::Search { library: snapshot.search.library, text: "fern".into() })
    );
    assert!(snapshot.layout.workspace_controls == state.workspace_controls);
}

fn bottombar_fixture() -> (Session, Vec<u64>, bottom_runtime::State, bottom_api::Snapshot) {
    let mut session = Session::with_demo();
    let ids = demo_ids(&mut session);
    let active = ids[0];
    session.execute("library.select", &json!({"ids": [active]})).unwrap();
    session.execute("photo.rate", &json!({"rating": 4})).unwrap();
    session.execute("photo.flag", &json!({"flag": "pick"})).unwrap();
    session.execute("library.sort", &json!({"key": "fileName", "ascending": false, "group": "month"})).unwrap();

    let state = bottom_runtime::State {
        view: bottom_api::ViewMode::Detail,
        zoom: bottom_api::Zoom::Percent(200.0),
        click_zoom: 400,
        thumb_size: 150.0,
        auto_advance: true,
        filmstrip: true,
        before_after: true,
        face_boxes: true,
        active_target: false,
    };
    let snapshot = bottom_runtime::snapshot(&session, state);
    (session, ids, state, snapshot)
}

#[test]
fn bottombar_snapshot_reflects_marks_sort_clipboard_and_view_state() {
    let (mut session, _, state, snapshot) = bottombar_fixture();
    assert_eq!(snapshot.library, session.library_generation());
    assert_eq!(snapshot.active, Some(bottom_api::Marks { rating: 4, flag: bottom_api::Flag::Pick }));
    assert!(!snapshot.has_clipboard);
    assert_eq!(snapshot.sort.key, bottom_api::SortKey::FileName);
    assert!(!snapshot.sort.ascending);
    assert_eq!(snapshot.sort.group, bottom_api::GroupBy::Month);
    assert_eq!(snapshot.zoom, bottom_api::Zoom::Percent(200.0));
    assert_eq!(snapshot.click_zoom, 400);
    assert_eq!(snapshot.thumb_size, 150.0);
    assert!(snapshot.auto_advance && snapshot.filmstrip && snapshot.before_after && snapshot.face_boxes);
    session.execute("develop.copy", &json!({})).unwrap();
    assert!(bottom_runtime::snapshot(&session, state).has_clipboard);
}

#[test]
fn bottombar_view_sort_zoom_and_feature_actions_map_to_registered_commands() {
    let (session, _, _, snapshot) = bottombar_fixture();
    for (view, command) in [
        (bottom_api::ViewMode::PhotoGrid, "view.photoGrid"),
        (bottom_api::ViewMode::SquareGrid, "view.squareGrid"),
        (bottom_api::ViewMode::Detail, "view.detail"),
        (bottom_api::ViewMode::Compare, "view.compare"),
        (bottom_api::ViewMode::Survey, "view.survey"),
        (bottom_api::ViewMode::Reference, "view.reference"),
        (bottom_api::ViewMode::People, "view.people"),
        (bottom_api::ViewMode::Map, "view.map"),
    ] {
        assert_eq!(
            bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::View(view)).unwrap(),
            bottom_runtime::Effect::Command((command, json!({})))
        );
    }
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::SortKey(bottom_api::SortKey::Rating)).unwrap(),
        bottom_runtime::Effect::Command(("library.sort", json!({"key": "rating"})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::SortDirection(true)).unwrap(),
        bottom_runtime::Effect::Command(("library.sort", json!({"ascending": true})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::SortGroup(bottom_api::GroupBy::Year)).unwrap(),
        bottom_runtime::Effect::Command(("library.sort", json!({"group": "year"})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Zoom(bottom_api::Zoom::Fit)).unwrap(),
        bottom_runtime::Effect::Command(("view.navigate", json!({"zoom": "fit", "pan": [0.5, 0.5]})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Zoom(bottom_api::Zoom::Percent(100.0))).unwrap(),
        bottom_runtime::Effect::Command(("view.navigate", json!({"zoom": {"percent": 100.0}, "pan": [0.5, 0.5]})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::ClickZoom(400)).unwrap(),
        bottom_runtime::Effect::Command(("view.clickZoom", json!({"ratio": 4})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::ThumbSize(1000.0)).unwrap(),
        bottom_runtime::Effect::ThumbSize(bottom_api::THUMB_SIZE_MAX)
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::CopySettings).unwrap(),
        bottom_runtime::Effect::Command(("dialog.copySettings", json!({})))
    );
    for action in [bottom_api::Action::AutoAdvance, bottom_api::Action::Filmstrip, bottom_api::Action::BeforeAfter, bottom_api::Action::FaceBoxes] {
        let (id, _) = match bottom_runtime::effect(&session, &snapshot, &action).unwrap() {
            bottom_runtime::Effect::Command(command) => command,
            other => panic!("unexpected effect: {other:?}"),
        };
        assert!(id.starts_with("view."), "{action:?} maps to {id}");
    }

    assert!(bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Rate(6)).is_err());
    assert!(bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Zoom(bottom_api::Zoom::Percent(0.0))).is_err());
    assert!(bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Zoom(bottom_api::Zoom::Percent(2000.0))).is_err());
    assert!(bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::ClickZoom(500)).is_err());
    assert!(bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::ThumbSize(f32::NAN)).is_err());
    assert!(bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Reshuffle).is_err());
    assert!(bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Refresh).is_err());
}

#[test]
fn bottombar_marks_and_transfer_validate_context_and_random_sort_rules() {
    let (mut session, ids, state, snapshot) = bottombar_fixture();
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Rate(3)).unwrap(),
        bottom_runtime::Effect::Command(("photo.rate", json!({"rating": 3})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Flag(bottom_api::Flag::Reject)).unwrap(),
        bottom_runtime::Effect::Command(("photo.flag", json!({"flag": "reject"})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Transfer).unwrap(),
        bottom_runtime::Effect::Command(("develop.copy", json!({})))
    );
    session.execute("develop.copy", &json!({})).unwrap();
    let with_clipboard = bottom_runtime::snapshot(&session, state);
    assert!(with_clipboard.has_clipboard);
    assert_eq!(
        bottom_runtime::effect(&session, &with_clipboard, &bottom_api::Action::Transfer).unwrap(),
        bottom_runtime::Effect::Command(("develop.paste", json!({})))
    );

    session.execute("library.sort", &json!({"key": "random"})).unwrap();
    session.execute("library.holdView", &json!({"on": true})).unwrap();
    let random = bottom_runtime::snapshot(&session, state);
    assert!(random.sort.hold_view);
    assert!(!random.sort.direction_enabled());
    assert_eq!(
        bottom_runtime::effect(&session, &random, &bottom_api::Action::Reshuffle).unwrap(),
        bottom_runtime::Effect::Command(("library.shuffle", json!({})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &random, &bottom_api::Action::Refresh).unwrap(),
        bottom_runtime::Effect::Command(("library.refresh", json!({})))
    );
    assert!(bottom_runtime::effect(&session, &random, &bottom_api::Action::SortDirection(true)).is_err());

    // A stale snapshot cannot paste or rate after the photo context changes.
    session.execute("library.select", &json!({"ids": [ids[1]]})).unwrap();
    assert!(bottom_runtime::effect(&session, &with_clipboard, &bottom_api::Action::Transfer).is_err());
    assert!(bottom_runtime::effect(&session, &with_clipboard, &bottom_api::Action::CopySettings).is_err());
    assert!(bottom_runtime::effect(&session, &with_clipboard, &bottom_api::Action::Rate(2)).is_err());
    let mut stale = with_clipboard.clone();
    stale.library = session.library_generation().wrapping_add(1);
    assert!(bottom_runtime::effect(&session, &stale, &bottom_api::Action::View(bottom_api::ViewMode::Map)).is_err());
}

#[test]
fn bottombar_compare_targets_active_photo_for_marks_but_paste_stays_selection_wide() {
    let mut session = Session::with_demo();
    let ids = demo_ids(&mut session);
    session.execute("library.select", &json!({"ids": [ids[0], ids[1]], "active": ids[1]})).unwrap();
    session.execute("develop.copy", &json!({})).unwrap();
    let state = bottom_runtime::State { view: bottom_api::ViewMode::Compare, active_target: true, ..Default::default() };
    let snapshot = bottom_runtime::snapshot(&session, state);
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Rate(3)).unwrap(),
        bottom_runtime::Effect::Command(("photo.rate", json!({"rating": 3, "ids": [ids[1]]})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Flag(bottom_api::Flag::Pick)).unwrap(),
        bottom_runtime::Effect::Command(("photo.flag", json!({"flag": "pick", "ids": [ids[1]]})))
    );
    assert_eq!(
        bottom_runtime::effect(&session, &snapshot, &bottom_api::Action::Transfer).unwrap(),
        bottom_runtime::Effect::Command(("develop.paste", json!({})))
    );

    session.execute("library.select", &json!({"ids": []})).unwrap();
    let empty = bottom_runtime::snapshot(&session, state);
    assert!(empty.active.is_none());
    assert_eq!(
        bottom_runtime::effect(&session, &empty, &bottom_api::Action::Rate(3)).unwrap(),
        bottom_runtime::Effect::Command(("photo.rate", json!({"rating": 3})))
    );
}

#[test]
fn strip_snapshot_and_commands_respect_photo_panel_lock_and_library_generation() {
    let empty_session = Session::new();
    let empty = strip_runtime::snapshot(&empty_session, strip_runtime::State::default());
    assert!(!empty.has_photo);
    assert!(strip_runtime::command(&empty_session, &empty, &strip_api::Action::Open(strip_api::Target::Crop)).is_err());
    assert_eq!(
        strip_runtime::command(&empty_session, &empty, &strip_api::Action::Open(strip_api::Target::Activity)).unwrap(),
        ("panel.activity", json!({}))
    );
    assert_eq!(strip_runtime::command(&empty_session, &empty, &strip_api::Action::About).unwrap(), ("app.about", json!({})));

    let session = Session::with_demo();
    let state = strip_runtime::State { right: strip_api::RightPanel::Crop, presets: true, locked: false };
    let snapshot = strip_runtime::snapshot(&session, state);
    assert!(snapshot.has_photo);
    let top = snapshot.top_buttons();
    assert!(top.iter().any(|button| button.id == "crop" && button.active));
    assert!(top.iter().any(|button| button.id == "presets" && button.active));

    for (target, command) in [
        (strip_api::Target::Presets, "panel.presets"),
        (strip_api::Target::Edit, "panel.edit"),
        (strip_api::Target::Crop, "panel.crop"),
        (strip_api::Target::Remove, "panel.remove"),
        (strip_api::Target::Masking, "panel.masking"),
        (strip_api::Target::RedEye, "panel.redeye"),
        (strip_api::Target::Versions, "panel.versions"),
        (strip_api::Target::Activity, "panel.activity"),
        (strip_api::Target::Keywords, "panel.keywords"),
        (strip_api::Target::Info, "panel.info"),
    ] {
        assert_eq!(strip_runtime::command(&session, &snapshot, &strip_api::Action::Open(target)).unwrap(), (command, json!({})), "{target:?}");
    }

    let dock = |panel, operation, target| strip_api::Action::Dock(strip_api::DockAction { panel, operation, target });
    assert_eq!(
        strip_runtime::command(&session, &snapshot, &dock(strip_api::DockPanel::Presets, strip_api::DockOperation::Close, None)).unwrap(),
        ("ui.dock", json!({"operation": "close", "panel": "presets"}))
    );
    assert_eq!(
        strip_runtime::command(&session, &snapshot, &dock(strip_api::DockPanel::Tools, strip_api::DockOperation::Close, None)).unwrap(),
        ("ui.dock", json!({"operation": "close", "panel": "tools"}))
    );
    assert_eq!(
        strip_runtime::command(
            &session,
            &snapshot,
            &dock(strip_api::DockPanel::Presets, strip_api::DockOperation::Move, Some(strip_api::DockPanel::Tools))
        )
        .unwrap(),
        ("ui.dock", json!({"operation": "move", "panel": "presets", "target": "tools", "zone": "center"}))
    );
    assert_eq!(
        strip_runtime::command(
            &session,
            &snapshot,
            &dock(strip_api::DockPanel::Tools, strip_api::DockOperation::Move, Some(strip_api::DockPanel::Presets))
        )
        .unwrap(),
        ("ui.dock", json!({"operation": "move", "panel": "tools", "target": "presets", "zone": "center"}))
    );
    assert!(
        strip_runtime::command(
            &session,
            &snapshot,
            &dock(strip_api::DockPanel::Tools, strip_api::DockOperation::Move, Some(strip_api::DockPanel::Tools))
        )
        .is_err()
    );

    let closed_tools = strip_runtime::snapshot(&session, strip_runtime::State { right: strip_api::RightPanel::None, presets: true, locked: false });
    assert!(strip_runtime::command(&session, &closed_tools, &dock(strip_api::DockPanel::Tools, strip_api::DockOperation::Close, None)).is_err());
    assert!(
        strip_runtime::command(
            &session,
            &closed_tools,
            &dock(strip_api::DockPanel::Presets, strip_api::DockOperation::Move, Some(strip_api::DockPanel::Tools))
        )
        .is_err()
    );

    let locked = strip_runtime::snapshot(&session, strip_runtime::State { right: strip_api::RightPanel::Edit, presets: true, locked: true });
    assert!(strip_runtime::command(&session, &locked, &dock(strip_api::DockPanel::Presets, strip_api::DockOperation::Close, None)).is_err());
    assert!(
        strip_runtime::command(
            &session,
            &locked,
            &dock(strip_api::DockPanel::Presets, strip_api::DockOperation::Move, Some(strip_api::DockPanel::Tools))
        )
        .is_err()
    );

    let mut stale = snapshot;
    stale.library = stale.library.wrapping_add(1);
    assert!(strip_runtime::command(&session, &stale, &strip_api::Action::About).is_err());
    assert!(strip_runtime::command(&session, &stale, &strip_api::Action::Open(strip_api::Target::Crop)).is_err());
}
