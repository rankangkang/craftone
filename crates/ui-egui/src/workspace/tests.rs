use super::*;
use crate::headless::Headless;
use std::time::Duration;

fn request(h: &mut Headless, method: &str, params: Value) {
    let r = h.request(method, params, Duration::from_secs(30));
    assert_eq!(r["ok"], true, "{r}");
}

#[test]
fn attach_runtime_preserves_the_desktop_profile_and_applies_window_options() {
    let mut session = Session::new();
    session.media.preview_capacity = 5;
    let runtime = WorkspaceRuntime::for_host(session, HostProfile::Desktop);
    let app = Host::Desktop { native_menu: true, precision: true, hdr_disabled: true }.attach_runtime(runtime, Services::default());

    assert_eq!(app.runtime().profile(), HostProfile::Desktop);
    assert_eq!(app.runtime().session().media.preview_capacity, 5);
    assert!(app.runtime().session().segmenter.background);
    assert!(app.native_menu);
    assert_eq!(app.integrated_titlebar, cfg!(target_os = "macos"));
    assert!(app.precision.available);
    assert!(app.precision.hdr_disabled);
    assert!(app.gpu_notice && app.disk_space_notice);
}

#[test]
fn attach_runtime_aligns_a_browser_runtime_to_browser_limits_and_font() {
    let mut runtime = WorkspaceRuntime::new(Session::new());
    runtime.session_mut().segmenter.background = false;
    runtime.session_mut().media.preview_capacity = 8;
    let app = Host::Browser { chinese_font: vec![1, 2, 3] }.attach_runtime(runtime, Services::default());

    assert_eq!(app.runtime().profile(), HostProfile::Browser);
    assert!(app.runtime().session().segmenter.background);
    assert_eq!(app.runtime().session().media.preview_capacity, 3);
    assert!(app.chinese_font.is_some());
}

#[test]
fn attach_runtime_aligns_snapshot_without_dropping_its_preview_budget() {
    let mut runtime = WorkspaceRuntime::new(Session::new());
    runtime.session_mut().segmenter.background = false;
    runtime.session_mut().media.preview_capacity = 7;
    let app = Host::Snapshot.attach_runtime(runtime, Services::default());

    assert_eq!(app.runtime().profile(), HostProfile::Snapshot);
    assert!(app.runtime().session().segmenter.background);
    assert_eq!(app.runtime().session().media.preview_capacity, 7);
    assert!(!app.ui.settings.gpu);
}

#[test]
fn the_navigator_follows_edits_without_a_grid_or_filmstrip() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    app.ui.left_panel = true;
    let id = app.session.active().unwrap();
    let mut h = Headless::new(app, [1440., 900.], 1.);
    assert!(h.settle(Duration::from_secs(10)));
    assert!(h.app.widgets.iter().any(|(name, _)| name == "workspace:navigator"));
    assert!(!h.app.widgets.iter().any(|(name, _)| name == "filmstrip"));
    let original = h.app.renderer.thumb(id).unwrap().key;
    h.app.run("develop.set", json!({"control":"light.exposure","value":1.25})).unwrap();
    assert!(h.settle(Duration::from_secs(10)));
    assert_ne!(h.app.renderer.thumb(id).unwrap().key, original);
    h.app.run("edit.undo", Value::Null).unwrap();
    assert!(h.settle(Duration::from_secs(10)));
    assert_eq!(h.app.renderer.thumb(id).unwrap().key, original);
}

#[test]
fn a_numeric_draft_owns_digits_and_cannot_move_to_the_next_photo() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    app.run("library.select", json!({"ids":[ids[0]]})).unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    app.ui.open_sections = vec!["light".into()];
    let mut h = Headless::new(app, [1280.0, 800.0], 1.0);
    for _ in 0..4 {
        h.step();
    }
    let value = |app: &LightcraftApp, photo| app.session.develop_of(photo).unwrap().light.exposure;
    let before = [value(&h.app, ids[0]), value(&h.app, ids[1])];
    let rating = h.app.session.catalog.photo(ids[0]).unwrap().rating;
    let field = "sliderField:light.exposure";
    let edit = json!({"id":"sliderValue:light.exposure"});
    request(&mut h, "ui.clickWidget", edit.clone());
    assert!(h.view.ctx.memory(|m| m.has_focus(crate::text_field::text_id(crate::text_field::id(field)))));
    request(&mut h, "ui.key", json!({"key":"4"}));
    request(&mut h, "ui.text", json!({"text":"4"}));
    request(&mut h, "ui.key", json!({"key":"Escape"}));
    assert_eq!(value(&h.app, ids[0]), before[0]);
    assert_eq!(h.app.session.catalog.photo(ids[0]).unwrap().rating, rating);
    request(&mut h, "ui.clickWidget", edit);
    request(&mut h, "ui.text", json!({"text":"2"}));
    h.app.run("library.select", json!({"ids":[ids[1]]})).unwrap();
    h.step();
    request(&mut h, "ui.key", json!({"key":"Enter"}));
    assert_eq!([value(&h.app, ids[0]), value(&h.app, ids[1])], before);
}

#[test]
fn returning_to_the_grid_restores_its_position_only_for_the_same_photo() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("view.squareGrid", Value::Null).unwrap();
    let first = app.session.active().unwrap();
    app.grid_scroll = Some(340.0);
    app.run("workspace.develop", Value::Null).unwrap();
    assert!(!app.ui.filmstrip);
    app.run("view.filmstrip", Value::Null).unwrap();
    app.run("workspace.library", Value::Null).unwrap();
    assert_eq!(app.ui.view, ViewMode::SquareGrid);
    assert_eq!(restore_grid_offset(&mut app), app.grid_scroll);
    app.run("workspace.develop", Value::Null).unwrap();
    assert!(app.ui.filmstrip);
    let next = app.session.visible().iter().copied().find(|id| *id != first).unwrap();
    app.run("library.select", json!({"ids":[next]})).unwrap();
    app.run("workspace.library", Value::Null).unwrap();
    assert_eq!(app.session.active(), Some(next));
    assert!(restore_grid_offset(&mut app).is_none());
}

#[test]
fn an_unreadable_secondary_arrangement_preserves_the_visible_one_and_preferences() {
    let mut state = serde_json::to_value(UiState::default()).unwrap();
    state["view"] = json!("squareGrid");
    state["leftPanel"] = json!(true);
    state["workflow"] = json!({"mode":"future","other":{}});
    let restored: UiState = serde_json::from_value(state).unwrap();
    let mut app = LightcraftApp::new_workspace(Session::new(), Services::default());
    app.restore_workspace(restored);
    assert_eq!(mode(&app.ui), Some(Mode::Library));
    assert_eq!(app.ui.view, ViewMode::SquareGrid);
    assert!(app.ui.left_panel);
}

#[test]
fn opening_and_dismissing_the_keyboard_strip_preserves_fit_and_restores_focus() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    let mut h = Headless::new(app, [1440.0, 900.0], 1.0);
    for _ in 0..4 {
        h.step();
    }
    let canvas = h.app.canvas_rect.unwrap();
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:workspace.filmstrip"}));
    for _ in 0..3 {
        h.step();
    }
    assert!(h.app.widgets.iter().any(|(id, _)| id == "filmstrip"));
    assert_eq!(h.app.canvas_rect, Some(canvas));
    let photo = h.app.session.active().unwrap();
    assert!(
        h.step_until(Duration::from_secs(4), |h| h.view.ctx.memory(|m| m.has_focus(egui::Id::unique(("film", photo.0))))),
        "active {photo:?}, focus {:?}",
        h.view.ctx.memory(|m| m.focused())
    );
    request(&mut h, "ui.key", json!({"key":"Right"}));
    for _ in 0..3 {
        h.step();
    }
    let next = h.app.session.active().unwrap();
    assert_ne!(photo, next);
    assert!(h.view.ctx.memory(|m| m.has_focus(egui::Id::unique(("film", next.0)))));
    request(&mut h, "ui.key", json!({"key":"Escape"}));
    for _ in 0..2 {
        h.step();
    }
    assert!(!h.app.widgets.iter().any(|(id, _)| id == "filmstrip"));
    let opener = h.app.widget_hits.iter().find(|(id, _)| id == "workspace:workspace.filmstrip").unwrap().1.id;
    assert!(h.view.ctx.memory(|m| m.has_focus(opener)));
    h.app.run("view.filmstrip", Value::Null).unwrap();
    h.step();
    assert!(h.app.canvas_rect.unwrap().height() < canvas.height());
}

#[test]
fn editing_from_compare_can_return_to_the_pair_or_to_library_loupe() {
    let app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let mut h = Headless::new(app, [1250., 800.], 1.);
    let ids = h.app.session.visible_cloned();
    h.app.run("library.select", json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    h.step();
    request(&mut h, "ui.key", json!({"key":"C"}));
    h.step();
    assert_eq!(h.app.ui.view, ViewMode::Compare);
    let active = h.app.session.active();
    request(&mut h, "ui.key", json!({"key":"D"}));
    h.step();
    assert_eq!(mode(&h.app.ui), Some(Mode::Develop));
    h.app.run("workspace.library", json!({})).unwrap();
    h.step();
    assert_eq!(h.app.ui.view, ViewMode::Compare);
    request(&mut h, "ui.key", json!({"key":"D"}));
    h.step();
    request(&mut h, "ui.key", json!({"key":"E"}));
    h.step();
    assert_eq!(mode(&h.app.ui), Some(Mode::Library));
    assert_eq!(h.app.ui.view, ViewMode::Detail);
    assert_eq!(h.app.session.active(), active);
}

#[test]
fn confirming_a_sync_after_selection_changes_never_edits_the_new_target() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    app.run("library.select", json!({"ids":[ids[0]]})).unwrap();
    app.run("develop.set", json!({"control":"light.exposure","value":1.25})).unwrap();
    let before = app.session.develop_of(ids[2]).unwrap().light.exposure;
    app.run("library.select", json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    app.run("workspace.syncSelection", json!({})).unwrap();
    let mut h = Headless::new(app, [1250., 800.], 1.);
    h.step();
    h.app.run("library.select", json!({"ids":[ids[0],ids[2]],"active":ids[0]})).unwrap();
    h.step();
    request(&mut h, "ui.clickWidget", json!({"id":"button:dialogOk"}));
    assert_eq!(h.app.session.develop_of(ids[2]).unwrap().light.exposure, before);
}

#[test]
fn closing_exposure_entry_restores_review_keys_even_after_redocking() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    app.ui.open_sections = vec!["light".into()];
    let mut h = Headless::new(app, [1440., 900.], 1.);
    h.step();
    h.step();
    request(&mut h, "ui.clickWidget", json!({"id":"sliderValue:light.exposure"}));
    request(&mut h, "ui.key", json!({"key":"4"}));
    request(&mut h, "ui.key", json!({"key":"Escape"}));
    h.app.run("ui.dock", json!({"operation":"float","panel":"tools","rect":[760,100,344,540]})).unwrap();
    h.step();
    h.step();
    h.app.run("ui.dock", json!({"operation":"move","panel":"tools","target":"canvas","zone":"right"})).unwrap();
    h.step();
    h.step();
    request(&mut h, "ui.key", json!({"key":"E"}));
    h.step();
    assert_eq!(mode(&h.app.ui), Some(Mode::Library));
}

#[test]
fn marking_the_candidate_does_not_grade_the_reference_or_skip_the_next_frame() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    app.run("library.select", json!({"ids":[ids[0]]})).unwrap();
    let previous = app.session.catalog.photo(ids[0]).unwrap().rating;
    app.run("view.compare", Value::Null).unwrap();
    mark(&mut app, "photo.rate", json!({"rating":4}), true).unwrap();
    assert_eq!(app.session.catalog.photo(ids[0]).unwrap().rating, previous);
    assert_eq!(app.session.catalog.photo(ids[1]).unwrap().rating, 4);
    assert_eq!(app.session.active(), Some(ids[2]));
    assert_eq!(app.ui.compare, Some((ids[0].0, ids[2].0)));
}

#[test]
fn a_continuous_exposure_drag_is_one_edit_in_both_layouts() {
    for width in [254., 332.] {
        let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
        app.run("workspace.develop", Value::Null).unwrap();
        app.ui.right_width = width;
        let photo = app.session.active().unwrap();
        let exposure = |a: &LightcraftApp| a.session.develop_of(photo).unwrap().light.exposure;
        let before = exposure(&app);
        let mut h = Headless::new(app, [1280., 800.], 1.);
        for _ in 0..4 {
            h.step();
        }
        request(&mut h, "ui.dragWidget", json!({"id":"slider:light.exposure","fx":0.5,"toX":0.73,"steps":8}));
        let changed = exposure(&h.app);
        assert_ne!(before, changed);
        h.app.run("edit.undo", Value::Null).unwrap();
        assert_eq!(before, exposure(&h.app));
        h.app.run("edit.redo", Value::Null).unwrap();
        assert_eq!(changed, exposure(&h.app));
    }
}

#[test]
fn an_empty_search_never_leaves_hidden_targets_for_rating_or_export() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("view.compare", Value::Null).unwrap();
    let old = app.session.active().unwrap();
    app.run("library.filter", json!({"text":"no-such-file-in-these-scenes"})).unwrap();
    assert!(app.session.selection.ids.is_empty());
    assert!(app.session.active().is_none());
    assert!(app.run("workspace.develop", Value::Null).is_err());
    assert!(app.ui.compare.is_none());
    app.run("library.clearFilter", Value::Null).unwrap();
    assert!(app.session.active().is_some());
    assert!(app.session.visible().contains(&old));
}

#[test]
fn sparse_auto_groups_pack_the_sheet_but_explicit_days_keep_their_headers() {
    let app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let mut h = Headless::new(app, [1280., 800.], 1.);
    for _ in 0..3 {
        h.step();
    }
    let photos = h.app.session.visible_cloned().len();
    let headers = |app: &LightcraftApp| app.caches.grid.header_count();
    let automatic = headers(&h.app);
    assert!(automatic > 0 && automatic < photos, "auto folds sparse days under fewer headers");
    assert!(h.app.widgets.iter().any(|(id, _)| id.starts_with("group:")));
    h.app.run("library.sort", json!({"group":"day"})).unwrap();
    for _ in 0..3 {
        h.step();
    }
    assert!(headers(&h.app) > automatic);
    h.app.run("library.sort", json!({"group":"auto"})).unwrap();
    for _ in 0..3 {
        h.step();
    }
    assert_eq!(headers(&h.app), automatic);
}

#[test]
fn instrument_ink_stays_legible_on_each_finish() {
    use crate::{
        button::contrast,
        theme::{ThemeKind, Tokens},
    };
    let ctx = egui::Context::default();
    for kind in ThemeKind::ALL {
        material::sync_style(&ctx, kind);
        let t = Tokens::get(&ctx);
        for (ink, bg) in [
            (t.text_dim, t.chrome),
            (t.text_label, t.button),
            (t.text, t.tool_active),
            (t.accent, t.inset),
            (t.text_label, t.field),
            (material::primary_ink(), material::primary_face()),
        ] {
            assert!(contrast(ink, bg) >= 4.5, "{kind:?} {ink:?} on {bg:?}");
        }
        assert!(contrast(t.ring_active, t.cell_selected) >= 3.);
    }
}

#[test]
fn settings_categories_stay_in_their_own_column_and_the_last_one_opens() {
    let mut app = LightcraftApp::new_workspace(Session::new(), Services::default());
    app.run("app.settings", Value::Null).unwrap();
    let mut h = Headless::new(app, [1000., 640.], 1.);
    for _ in 0..4 {
        h.step();
    }
    let mut rows = h.app.widgets.iter().filter(|(name, _)| name.starts_with("button:settingsTab-"));
    let (_, first) = rows.next().unwrap();
    let (last_id, last) = rows.next_back().unwrap();
    assert!(last.top() >= first.bottom() && last.left() < first.right() && last.width() > 0.);
    let id = last_id.clone();
    request(&mut h, "ui.clickWidget", json!({"id":id}));
    let Some(crate::state::Dialog::Settings { tab }) = &h.app.ui.dialog else { panic!("settings closed") };
    assert_eq!(format!("button:settingsTab-{tab}"), id);
}

#[test]
fn filter_tabs_remain_operable_when_nothing_matches() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let all = app.session.visible_cloned();
    app.run("library.filter", json!({"text":"no-such-file-in-these-scenes"})).unwrap();
    assert!(app.session.visible().is_empty());
    let mut h = Headless::new(app, [1280., 800.], 1.);
    assert!(h.settle(Duration::from_secs(10)));
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:workspace.filterOff"}));
    assert_eq!(h.app.session.visible(), all);
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:workspace.filterMetadata"}));
    assert!(h.app.session.visible().is_empty());
    assert_eq!(filter_page(&h.app.ui), Some(FilterPage::Metadata));
    h.app.run("library.filter", json!({"text":""})).unwrap();
    h.app.run("workspace.filterOff", Value::Null).unwrap();
    h.step();
    assert_eq!(filter_page(&h.app.ui), Some(FilterPage::Off));
    h.app.run("library.filter", json!({"rating":4})).unwrap();
    h.step();
    assert_ne!(filter_page(&h.app.ui), Some(FilterPage::Off));
    assert!(h.app.session.visible().len() < all.len());
}

/// Workspace filter drop-downs report an expanded state, and the menu they control while open.
#[test]
fn workspace_filter_combos_report_expanded_and_their_open_menu() {
    fn combo<'a>(tree: &'a egui::accesskit::TreeUpdate, label: &str) -> &'a egui::accesskit::Node {
        tree.nodes
            .iter()
            .find(|(_, node)| node.role() == egui::accesskit::Role::ComboBox && node.label() == Some(label))
            .map(|(_, node)| node)
            .unwrap_or_else(|| panic!("no combo box named {label}"))
    }
    let app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let mut h = Headless::new(app, [1440., 900.], 1.);
    assert!(h.settle(Duration::from_secs(10)));
    h.view.ctx.enable_accesskit();
    h.step();
    let tree = h.view.accesskit.as_ref().expect("an accessibility tree");
    let node = combo(tree, "All types");
    assert_eq!(node.is_expanded(), Some(false), "a closed drop-down reports it is not expanded");
    assert!(node.controls().is_empty(), "a closed drop-down controls no menu");
    request(&mut h, "ui.clickWidget", json!({"id": "dropdown:filter-kind"}));
    h.step();
    let tree = h.view.accesskit.as_ref().expect("an accessibility tree");
    let node = combo(tree, "All types");
    assert_eq!(node.is_expanded(), Some(true), "an open drop-down reports it is expanded");
    assert!(
        node.controls().iter().any(|controlled| tree.nodes.iter().any(|(id, n)| id == controlled && n.role() == egui::accesskit::Role::Menu)),
        "an open drop-down names the menu it controls"
    );
}

#[test]
fn develop_actions_flank_the_photo_and_return_to_the_same_selection() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let active = app.session.active().unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    app.run("develop.set", json!({"control":"light.exposure","value":1.25})).unwrap();
    let mut h = Headless::new(app, [1440., 900.], 1.);
    assert!(h.settle(Duration::from_secs(10)));
    let canvas = h.app.canvas_rect.unwrap();
    let rect = |key: &str| h.app.widgets.iter().find(|(name, _)| name == key).unwrap().1;
    assert!(rect("workspace:develop.copy").right() <= canvas.left());
    assert!(rect("workspace:edit.undo").left() >= canvas.right());
    let exposure = |h: &Headless| h.app.session.develop_of(active).unwrap().light.exposure;
    let edited = exposure(&h);
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:edit.undo"}));
    assert_ne!(exposure(&h), edited);
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:edit.redo"}));
    assert_eq!(exposure(&h), edited);
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:returnToLibrary"}));
    assert_eq!(mode(&h.app.ui), Some(Mode::Library));
    assert_eq!(h.app.session.active(), Some(active));
}

#[test]
fn resuming_an_edit_round_trips_the_active_photo_and_combined_filter_rows() {
    let dir = std::env::temp_dir().join(format!("lc-resume-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut session = Session::new().with_fs();
    session.open_library(&dir, true).unwrap();
    let mut app = LightcraftApp::new_workspace(session, Services::default());
    let ids = app.session.visible_cloned();
    let next = ids.iter().copied().find(|id| Some(*id) != app.session.active()).unwrap();
    app.run("library.select", json!({"ids":[next]})).unwrap();
    app.run("workspace.filterMetadata", json!({"extend":true,"toggle":true})).unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    let prefs = serde_json::to_vec(&app.ui).unwrap();
    app.session.close_library().unwrap();
    drop(app);
    let mut session = Session::new().with_fs();
    session.open_library(&dir, false).unwrap();
    let mut app = LightcraftApp::new_workspace(session, Services::default());
    app.restore_workspace(serde_json::from_slice::<UiState>(&prefs).unwrap().sanitized());
    assert_eq!(mode(&app.ui), Some(Mode::Develop));
    assert_eq!(app.session.active(), Some(next));
    app.run("workspace.library", Value::Null).unwrap();
    assert!(expanded(&app.ui, FilterPage::Properties) && expanded(&app.ui, FilterPage::Metadata));
    app.run("workspace.filterMetadata", json!({"extend":true,"toggle":true})).unwrap();
    assert!(expanded(&app.ui, FilterPage::Properties) && !expanded(&app.ui, FilterPage::Metadata));
    assert!(!app.session.filters_off());
    app.session.close_library().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn compare_borrows_only_the_space_of_an_open_inspector() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    app.run("library.select", json!({"ids":[ids[0],ids[1]]})).unwrap();
    let mut h = Headless::new(app, [1440., 900.], 1.);
    h.step();
    assert_eq!(h.app.ui.right, RightPanel::Info);
    for initial in [RightPanel::Info, RightPanel::None] {
        h.app.ui.right = initial;
        h.app.run("view.compare", Value::Null).unwrap();
        h.step();
        assert_eq!(h.app.ui.right, RightPanel::None);
        h.app.run("view.photoGrid", Value::Null).unwrap();
        h.step();
        assert_eq!(h.app.ui.right, initial);
    }
}

#[test]
fn narrow_compare_still_has_room_for_both_actions_after_develop() {
    let app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let mut h = Headless::new(app, [1000., 640.], 1.);
    let ids = h.app.session.visible_cloned();
    h.app.run("library.select", json!({"ids":[ids[0],ids[1]]})).unwrap();
    for command in ["workspace.develop", "workspace.library", "view.compare"] {
        h.step();
        h.app.run(command, Value::Null).unwrap();
    }
    h.step();
    assert_eq!(h.app.ui.right, RightPanel::None);
    assert!(!h.app.ui.left_panel);
    assert_eq!(h.app.ui.view, ViewMode::Compare);
    for key in ["workspace:compare.swap", "workspace:compare.makeSelect"] {
        assert!(h.app.widgets.iter().any(|(id, _)| id == key), "{key}");
    }
}

#[test]
fn retina_compare_and_filmstrip_finish_rendering_the_same_photos() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    app.run("library.select", json!({"ids":[ids[0],ids[1]]})).unwrap();
    app.run("view.compare", Value::Null).unwrap();
    app.ui.filmstrip = true;
    let mut h = Headless::new(app, [1200., 740.], 2.);
    assert!(h.settle(Duration::from_secs(30)));
    for id in &ids[..2] {
        assert!(h.app.renderer.thumb(*id).is_some());
    }
    h.step();
    assert!(!h.busy());
}

#[test]
fn presets_and_profiles_share_the_develop_workspace() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("panel.presets", json!({})).unwrap();
    assert_eq!(mode(&app.ui), Some(Mode::Develop));
    assert!(showing_presets(&app));
    assert!(!app.ui.presets);
    app.run("panel.presets", json!({})).unwrap();
    assert!(!showing_presets(&app));
    app.run("workspace.library", json!({})).unwrap();
    app.run("panel.profiles", json!({})).unwrap();
    assert_eq!(mode(&app.ui), Some(Mode::Develop));
    assert_eq!(app.ui.right, RightPanel::Profiles);
    assert!(!showing_presets(&app));
}

#[test]
fn reference_keeps_the_chosen_nonadjacent_pair() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let visible = app.session.visible_cloned();
    let ids = [visible[1], visible[5]];
    app.run("library.select", json!({"ids":ids})).unwrap();
    let first = app.session.active().unwrap();
    app.run("view.reference", json!({})).unwrap();
    assert_eq!(app.ui.reference, Some(first.0));
    let second = app.session.active().unwrap();
    assert!(ids.contains(&second) && second != first);
}

fn workspace_rect(h: &Headless, key: &str) -> egui::Rect {
    h.app.widgets.iter().find(|(name, _)| name == key).unwrap_or_else(|| panic!("missing {key}")).1
}

#[test]
fn folding_each_outer_edge_returns_space_and_keeps_the_handle_reachable() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    app.run("view.filmstrip", Value::Null).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    let original = h.app.canvas_rect.unwrap();
    let photo = h.app.session.active();
    for edge in ["left", "right", "top", "bottom"] {
        let id = format!("workspace:edge:{edge}");
        let hit = workspace_rect(&h, &id);
        assert!(!hit.intersects(original));
        request(&mut h, "ui.clickWidget", json!({"id":id}));
        h.step();
        h.step();
        let bigger = h.app.canvas_rect.unwrap();
        assert!(bigger.area() > original.area(), "{edge}: {bigger:?} vs {original:?}");
        assert!(workspace_rect(&h, &id).intersects(hit));
        if edge == "bottom" {
            assert!(!h.app.widgets.iter().any(|(name, _)| name == "filmstrip"));
        }
        request(&mut h, "ui.clickWidget", json!({"id":id}));
        h.step();
        h.step();
        assert_eq!(h.app.canvas_rect, Some(original), "{edge}");
        assert_eq!(h.app.session.active(), photo);
    }
}

#[test]
fn escape_restores_hidden_panels_while_the_photo_has_keyboard_focus() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    assert!(photo_has_focus(&h.app, &h.view.ctx));
    h.app.run("view.allPanels", json!({"hide":true})).unwrap();
    h.step();
    h.step();
    assert!(h.app.ui.all_panels_hidden());
    request(&mut h, "ui.key", json!({"key":"Escape"}));
    h.step();
    assert!(!edges::top_hidden(&h.app.ui) && !edges::bottom_hidden(&h.app.ui));
    assert!(h.app.ui.left_panel && h.app.ui.right == RightPanel::Edit);
}

#[test]
fn escape_restores_only_the_panels_that_were_visible_before_focus() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    app.run("workspace.bottomBar", Value::Null).unwrap();
    app.run("view.leftPanel", Value::Null).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    let original = h.app.canvas_rect.unwrap();
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:allPanels"}));
    h.step();
    h.step();
    assert!(h.app.ui.all_panels_hidden());
    assert!(h.app.canvas_rect.unwrap().width() > original.width());
    request(&mut h, "ui.key", json!({"key":"Escape"}));
    h.step();
    h.step();
    assert_eq!(h.app.canvas_rect, Some(original));
    assert!(h.app.widgets.iter().any(|(id, _)| id == "workspace:rightWidth"), "the standard inspector still uses its own resize seam");
    assert!(!h.app.ui.left_panel && edges::bottom_hidden(&h.app.ui));
    assert_eq!(h.app.ui.right, RightPanel::Edit);
    assert!(!edges::top_hidden(&h.app.ui));
}

#[test]
fn folding_bars_keeps_the_other_workspace_and_narrow_library_grid_intact() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.topBar", Value::Null).unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    assert!(!edges::top_hidden(&app.ui));
    app.run("workspace.bottomBar", Value::Null).unwrap();
    app.run("workspace.library", Value::Null).unwrap();
    let mut h = Headless::new(app, [950., 680.], 1.);
    h.step();
    h.step();
    assert!(edges::top_hidden(&h.app.ui) && !edges::bottom_hidden(&h.app.ui));
    assert_eq!(h.app.ui.right, RightPanel::None);
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:edge:right"}));
    h.step();
    assert_eq!(h.app.ui.right, RightPanel::Info);
    assert_eq!(h.app.ui.view, ViewMode::PhotoGrid);
    assert_eq!(mode(&h.app.ui), Some(Mode::Library));
}

#[test]
fn integrated_titlebar_keeps_window_controls_clear_when_folded() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.integrated_titlebar = true;
    app.native_menu = true;
    app.run("workspace.develop", Value::Null).unwrap();
    let mut h = Headless::new(app, [820., 600.], 1.);
    h.step();
    h.step();
    let bar = workspace_rect(&h, "region:titlebar");
    let edge = workspace_rect(&h, "workspace:edge:top");
    let menu = workspace_rect(&h, "workspace:more");
    assert!(bar.contains_rect(menu) && menu.right() < edge.left() && edge.right() < workspace_rect(&h, "workspace:allPanels").left());
    let file = workspace_rect(&h, "edit:camera");
    assert!(h.app.canvas_rect.unwrap().contains_rect(file) && !file.intersects(bar));
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:edge:top"}));
    h.step();
    let slim = workspace_rect(&h, "region:titlebar");
    assert!(slim.height() < bar.height() && slim.bottom() <= h.app.canvas_rect.unwrap().top());
    assert!(slim.contains_rect(workspace_rect(&h, "workspace:edge:top")));
    let moved = workspace_rect(&h, "edit:camera");
    assert!(h.app.canvas_rect.unwrap().contains_rect(moved) && moved.top() < file.top());
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:edge:top"}));
    h.step();
    assert_eq!(workspace_rect(&h, "edit:camera"), file);
    assert_eq!(workspace_rect(&h, "workspace:more"), menu);
}

#[test]
fn canvas_filename_opens_details_without_zooming_and_yields_to_unobstructed_views() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    let image = h.app.image_rect.unwrap();
    let file = workspace_rect(&h, "edit:camera");
    let capture = workspace_rect(&h, "canvas:capture");
    assert!(h.app.canvas_rect.unwrap().contains_rect(file));
    assert!(!file.intersects(image));
    assert!(file.bottom() <= image.top() && image.bottom() <= capture.top());
    assert!(h.app.canvas_rect.unwrap().contains_rect(capture));
    request(&mut h, "ui.clickWidget", json!({"id":"edit:camera"}));
    h.step();
    assert!(egui::Popup::is_any_open(&h.view.ctx));
    assert_eq!(h.app.image_rect, Some(image));
    request(&mut h, "ui.key", json!({"key":"Escape"}));
    h.step();
    assert!(!egui::Popup::is_any_open(&h.view.ctx));
    let has_title = |h: &Headless| h.app.widgets.iter().any(|(name, _)| name == "edit:camera");
    h.app.run("view.allPanels", json!({"hide":true})).unwrap();
    h.step();
    assert!(!has_title(&h));
    assert!(!h.app.widgets.iter().any(|(name, _)| name == "canvas:capture"));
    h.app.run("view.allPanels", json!({"hide":false})).unwrap();
    h.step();
    assert!(has_title(&h));
    h.app.ui.info_overlay = crate::state::InfoOverlay::Basic;
    h.step();
    assert!(!has_title(&h));
    h.app.ui.info_overlay = crate::state::InfoOverlay::Off;
    h.app.ui.fullscreen = true;
    h.step();
    assert!(!has_title(&h));
}

#[test]
fn mask_browser_keeps_flat_rows_beside_the_photo_and_a_stable_inspector() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("panel.masking", json!({})).unwrap();
    app.ui.left_panel = true;
    let mut h = Headless::new(app, [1280., 800.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    let canvas = h.app.canvas_rect.unwrap();
    let rail = workspace_rect(&h, "panel:mask_browser");
    let inspector = workspace_rect(&h, "panel:right_panel");
    assert!(canvas.right() <= rail.left() && rail.right() <= inspector.left());
    assert!(!h.app.ui.left_panel);
    request(&mut h, "ui.clickWidget", json!({"id":"maskNew:radial"}));
    h.app.run("mask.addComponent", json!({"kind":"linear","op":"subtract"})).unwrap();
    h.app.run("mask.add", json!({"kind":"radial"})).unwrap();
    assert!(h.settle(Duration::from_secs(15)));
    let second = workspace_rect(&h, "mask:2");
    assert!(rail.contains_rect(second));
    request(&mut h, "ui.clickWidget", json!({"id":"mask:1"}));
    assert!(h.settle(Duration::from_secs(15)));
    assert_eq!(workspace_rect(&h, "mask:2"), second);
    assert!(rail.contains_rect(workspace_rect(&h, "component:1")));
    assert!(inspector.contains_rect(workspace_rect(&h, "slider:exposure")));
    assert_eq!(canvas, h.app.canvas_rect.unwrap());
    request(&mut h, "ui.key", json!({"key":"Escape"}));
    assert!(h.settle(Duration::from_secs(15)));
    assert!(h.app.ui.left_panel);
    assert_eq!(h.app.ui.right, RightPanel::Edit);
    assert!(!h.app.widgets.iter().any(|(name, _)| name == "panel:mask_browser"));
}

#[test]
fn profile_browser_keeps_global_adjustments_live_and_returns_the_space() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", json!({})).unwrap();
    app.ui.left_panel = false;
    let mut h = Headless::new(app, [1440., 900.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    let before = h.app.canvas_rect.unwrap();
    request(&mut h, "ui.clickWidget", json!({"id":"icon:profileBrowser"}));
    assert!(h.settle(Duration::from_secs(15)));
    let rail = workspace_rect(&h, "panel:profile_browser");
    assert!(rail.contains_rect(workspace_rect(&h, "profileCell:lc.vivid")));
    assert!(rail.right() < workspace_rect(&h, "slider:light.exposure").left());
    assert!(h.app.canvas_rect.unwrap().width() < before.width());
    request(&mut h, "ui.clickWidget", json!({"id":"profileCell:lc.vivid"}));
    request(&mut h, "ui.dragWidget", json!({"id":"slider:light.exposure","fx":0.5,"dx":32.0,"steps":4}));
    request(&mut h, "ui.clickWidget", json!({"id":"button:profilesDone"}));
    assert!(h.settle(Duration::from_secs(15)));
    let d = h.app.session.develop_of(h.app.session.active().unwrap()).unwrap();
    assert_eq!(d.profile.id, "lc.vivid");
    assert!(d.light.exposure > 0.);
    assert_eq!(h.app.canvas_rect.unwrap(), before);
    assert!(!h.app.ui.left_panel);
}

#[test]
fn a_scoped_review_preserves_the_selection_but_judges_one_frame() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    let group = vec![ids[0], ids[2], ids[5], ids[9], ids[15]];
    app.run("library.select", json!({"ids":group,"active":group[0]})).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    h.step();
    let key = |h: &mut Headless, k: &str| request(h, "ui.key", json!({"key":k}));
    let ratings = |h: &Headless| group.iter().map(|id| h.app.session.catalog.photo(*id).unwrap().rating).collect::<Vec<_>>();
    key(&mut h, "4");
    assert_eq!(ratings(&h), vec![4; 5]);
    key(&mut h, "C");
    key(&mut h, "ArrowRight");
    assert_eq!(h.app.session.active(), Some(group[2]));
    key(&mut h, "ArrowUp");
    assert_eq!(h.app.ui.compare, Some((group[2].0, group[3].0)));
    key(&mut h, "D");
    key(&mut h, "1");
    assert_eq!(ratings(&h), vec![4, 4, 4, 1, 4]);
    key(&mut h, "ArrowRight");
    assert_eq!(h.app.session.active(), Some(group[4]));
    h.app.run("workspace.library", Value::Null).unwrap();
    h.step();
    assert_eq!(h.app.session.selection.ids, group);
    assert_eq!(h.app.ui.view, ViewMode::Compare);
    for _ in 0..2 {
        h.app.run("workspace.compareScope", Value::Null).unwrap();
    }
    assert_eq!(h.app.session.selection.ids, group);
    key(&mut h, "N");
    let current = h.app.session.active().unwrap();
    key(&mut h, "/");
    assert_eq!(h.app.session.selection.ids.len(), 4);
    assert!(!h.app.session.selection.ids.contains(&current));
    key(&mut h, "G");
    assert_eq!(ratings(&h), vec![4, 4, 4, 1, 4]);
}

#[test]
fn component_preview_is_transient_and_does_not_edit_the_mask() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let id = app.session.active().unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    app.run("panel.masking", Value::Null).unwrap();
    app.run("mask.add", json!({"kind":"radial"})).unwrap();
    app.run("mask.addComponent", json!({"kind":"linear","op":"subtract"})).unwrap();
    let before = app.session.develop_of(id).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    request(&mut h, "ui.hoverWidget", json!({"id":"component:1"}));
    assert!(h.settle(Duration::from_secs(15)));
    assert_eq!(h.app.ui.component_preview.as_ref().map(|v| v.2), Some(1));
    request(&mut h, "ui.move", json!({"x":103,"y":37}));
    h.step();
    assert!(h.app.ui.component_preview.is_none());
    let row = workspace_rect(&h, "component:1");
    request(&mut h, "ui.clickWidget", json!({"id":"component:1"}));
    h.step();
    let menu = workspace_rect(&h, "button:componentMenu1");
    assert!(menu.left() >= row.right() && row.contains(egui::pos2(row.center().x, menu.center().y)));
    assert_eq!(before, h.app.session.develop_of(id).unwrap());
}

#[test]
fn navigator_zoom_and_pan_leave_the_photo_and_tool_alone() {
    use crate::state::Zoom;
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    app.ui.left_panel = true;
    app.ui.navigator = true;
    let active = app.session.active().unwrap();
    let before = app.session.develop_of(active).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    assert!(h.settle(Duration::from_secs(20)));
    let map = workspace_rect(&h, "workspace:navigator");
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:navigator"}));
    h.step();
    assert_eq!(h.app.ui.zoom, Zoom::Percent(100.));
    assert!(!h.app.widgets.iter().any(|(id, _)| id == "canvas:navigator"));
    let centre = map.center();
    request(&mut h, "ui.drag", json!({"x":centre.x,"y":centre.y,"toX":centre.x+map.width()*0.2,"toY":centre.y-map.height()*0.2,"steps":6}));
    assert!(h.app.ui.pan.0 > 0.5 && h.app.ui.pan.1 < 0.5);
    request(&mut h, "ui.clickWidget", json!({"id":"shelf:Navigator"}));
    h.step();
    assert!(h.app.widgets.iter().any(|(id, _)| id == "canvas:navigator"));
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:navigatorZoom"}));
    assert_eq!(h.app.ui.zoom, Zoom::Fit);
    assert_eq!(mode(&h.app.ui), Some(Mode::Develop));
    assert_eq!(h.app.session.active(), Some(active));
    assert_eq!(h.app.session.develop_of(active).unwrap(), before);
}

#[test]
fn a_star_in_the_preset_shelf_never_applies_the_look() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    let active = app.session.active().unwrap();
    let before = app.session.develop_of(active).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    let preset = h.app.widgets.iter().find_map(|(key, _)| key.strip_prefix("presetStar:false:")).unwrap().to_string();
    let click = |h: &mut Headless, id: &str| request(h, "ui.clickWidget", json!({"id":id}));
    click(&mut h, &format!("presetStar:false:{preset}"));
    click(&mut h, "presets:starred");
    h.step();
    assert!(h.app.widgets.iter().any(|(key, _)| key == &format!("presetFavorite:{preset}")));
    assert!(!h.app.widgets.iter().any(|(key, _)| key.starts_with("preset:")));
    click(&mut h, &format!("presetStar:true:{preset}"));
    h.step();
    assert!(!h.app.widgets.iter().any(|(key, _)| key == &format!("presetFavorite:{preset}")));
    assert_eq!(before, h.app.session.develop_of(active).unwrap());
}

#[test]
fn preset_search_reveals_matches_inside_closed_groups_and_restores_disclosure() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    let visible = |h: &Headless, id: &str| h.app.widgets.iter().any(|(k, _)| k == id);
    let p = h.app.session.presets.iter().find(|p| visible(&h, &format!("preset:{}", p.id))).unwrap();
    let row = format!("preset:{}", p.id);
    let header = format!("presetGroup:{}", p.group);
    let query = crate::i18n::builtin_label(&p.name, p.builtin).to_string();
    request(&mut h, "ui.clickWidget", json!({"id":header}));
    h.step();
    assert!(!visible(&h, &row));
    request(&mut h, "ui.clickWidget", json!({"id":"field:filterPresets"}));
    request(&mut h, "ui.text", json!({"text":query}));
    h.step();
    assert!(visible(&h, &row));
    for _ in query.chars() {
        request(&mut h, "ui.key", json!({"key":"Backspace"}));
    }
    h.step();
    assert!(visible(&h, &header));
    assert!(!visible(&h, &row));
}

#[test]
fn invalid_readouts_cannot_clamp_a_batch_or_steal_focus_on_tab() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned()[..2].to_vec();
    app.run("library.select", json!({"ids":ids,"active":ids[0]})).unwrap();
    app.run("develop.autoSync", json!({"on":true})).unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    let values = |h: &Headless| ids.iter().map(|id| h.app.session.develop_of(*id).unwrap().light.exposure).collect::<Vec<_>>();
    let before = values(&h);
    let undo = h.app.session.undo.len();
    let field = crate::text_field::id("sliderField:light.exposure");
    h.step();
    for bad in ["99", "xx"] {
        request(&mut h, "ui.clickWidget", json!({"id":"sliderValue:light.exposure"}));
        request(&mut h, "ui.text", json!({"text":bad}));
        request(&mut h, "ui.key", json!({"key":"Enter"}));
        h.step();
        assert_eq!(values(&h), before);
        assert_eq!(h.app.session.undo.len(), undo);
        assert!(crate::text_field::has_focus_id(&h.view.ctx, field));
        assert!(h.app.widgets.iter().any(|(id, _)| id == "sliderError:light.exposure"));
        request(&mut h, "ui.key", json!({"key":if bad=="xx" {"Tab"} else {"Escape"}}));
        h.step();
        assert!(!crate::text_field::has_focus_id(&h.view.ctx, field), "focus stayed on {bad}");
        assert_eq!(values(&h), before);
    }
    request(&mut h, "ui.clickWidget", json!({"id":"sliderValue:light.exposure"}));
    request(&mut h, "ui.text", json!({"text":"-123"}));
    request(&mut h, "ui.key", json!({"key":"Enter"}));
    request(&mut h, "ui.key", json!({"key":"A","cmd":true}));
    request(&mut h, "ui.text", json!({"text":"1,25"}));
    request(&mut h, "ui.key", json!({"key":"Enter"}));
    assert!(values(&h).iter().all(|v| *v > 0.));
    h.app.run("edit.undo", json!({})).unwrap();
    assert_eq!(values(&h), before);
}

#[test]
fn histogram_corners_choose_independent_warnings_and_j_clears_them() {
    use lightcraft_pipeline::Overlay;
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    let d = app.session.develop_of(app.session.active().unwrap()).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    h.step();
    for (button, expected) in [("shadows", Overlay::ShadowWarning), ("highlights", Overlay::ClipWarnings), ("shadows", Overlay::HighlightWarning)] {
        request(&mut h, "ui.clickWidget", json!({"id":format!("histogram:{button}")}));
        assert_eq!(crate::panels::detail::view_overlay(&h.app, &d), expected);
    }
    for expected in [Overlay::None, Overlay::ClipWarnings] {
        request(&mut h, "ui.key", json!({"key":"J"}));
        assert_eq!(crate::panels::detail::view_overlay(&h.app, &d), expected);
    }
    assert!(h.app.run("view.clipping", json!({"side":"unknown"})).is_err());
    assert_eq!(crate::panels::detail::view_overlay(&h.app, &d), Overlay::ClipWarnings);
}

#[test]
fn compare_strip_and_range_clicks_never_widen_a_scoped_group() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    let group = [ids[0], ids[3], ids[6], ids[9]];
    app.run("library.select", json!({"ids":group,"active":group[0]})).unwrap();
    app.run("view.compare", Value::Null).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    let film = |id: lightcraft_catalog::PhotoId| format!("film:{}", id.0);
    let shows = |h: &Headless, id| h.app.widgets.iter().any(|(widget, _)| *widget == film(id));
    h.step();
    h.step();
    assert!(group.iter().all(|id| shows(&h, *id)));
    assert!(!shows(&h, ids[1]));
    request(&mut h, "ui.clickWidget", json!({"id":film(group[3]),"shift":true}));
    assert_eq!(h.app.session.selection.ids, group);
    request(&mut h, "ui.clickWidget", json!({"id":film(group[2])}));
    assert_eq!(h.app.session.active(), Some(group[2]));
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:workspace.compareScope"}));
    h.step();
    assert!(shows(&h, ids[1]));
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:workspace.compareScope"}));
    h.step();
    assert!(!shows(&h, ids[1]));
    assert_eq!(h.app.session.selection.ids, group);
}

#[test]
fn repeated_gradients_are_distinguishable_and_keep_their_places_on_selection() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    app.run("panel.masking", Value::Null).unwrap();
    app.run("mask.add", json!({"kind":"radial"})).unwrap();
    for _ in 0..3 {
        app.run("mask.addComponent", json!({"kind":"linear","op":"subtract"})).unwrap();
    }
    let mut h = Headless::new(app, [1000., 640.], 1.);
    h.step();
    h.step();
    let rects = |h: &Headless| (0..4).map(|i| workspace_rect(h, &format!("component:{i}"))).collect::<Vec<_>>();
    let positions = rects(&h);
    let browser = workspace_rect(&h, "panel:mask_browser");
    assert!(positions.iter().all(|r| browser.contains_rect(*r)));
    assert!(positions[1].right() < browser.right() && positions[1].bottom() < positions[2].top());
    let mut labels = std::collections::HashSet::new();
    for i in 1..4 {
        let key = json!({"id":format!("component:{i}")});
        request(&mut h, "ui.hoverWidget", key.clone());
        h.step();
        assert!(labels.insert(h.app.ui.component_preview.as_ref().unwrap().3.clone()));
        request(&mut h, "ui.clickWidget", key);
        h.step();
        assert_eq!(rects(&h), positions);
        assert!(browser.contains_rect(workspace_rect(&h, &format!("button:componentMenu{i}"))));
    }
}

#[test]
fn the_filter_bank_moves_real_focus_without_navigating_or_changing_criteria() {
    let mut h = Headless::new(LightcraftApp::new_workspace(Session::with_demo(), Services::default()), [1280., 800.], 1.);
    let all = h.app.session.visible_cloned();
    h.app.run("library.filter", json!({"rating":4})).unwrap();
    let matches = h.app.session.visible_cloned();
    assert!(!matches.is_empty() && matches.len() < all.len());
    h.step();
    h.step();
    let before = h.app.session.active();
    let groups = h.app.ui.workflow.as_ref().unwrap().filter_groups.clone();
    let id = super::readout::filter_id;
    h.view.ctx.memory_mut(|m| m.request_focus(id("workspace.filterProperties")));
    h.step();
    for (key, name) in [("ArrowRight", "workspace.filterMetadata"), ("Home", "workspace.filterText"), ("End", "workspace.filterOff")] {
        request(&mut h, "ui.key", json!({"key":key}));
        assert!(h.view.ctx.memory(|m| m.has_focus(id(name))));
        assert_eq!(h.app.session.active(), before);
        assert_eq!(h.app.ui.workflow.as_ref().unwrap().filter_groups, groups);
        assert_eq!(h.app.session.visible(), matches);
    }
    request(&mut h, "ui.key", json!({"key":"Space"}));
    assert!(h.app.session.filters_off());
    assert_eq!(h.app.session.visible(), all);
    request(&mut h, "ui.key", json!({"key":"Tab"}));
    assert!(!h.view.ctx.memory(|m| m.has_focus(id("workspace.filterOff"))));
}

#[test]
fn preset_search_does_not_duplicate_favorites_and_can_recover_from_no_results() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    let original = app.session.develop_of(app.session.active().unwrap()).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    h.step();
    h.step();
    let p = h.app.session.presets.iter().find(|p| h.app.widgets.iter().any(|(key, _)| key == &format!("preset:{}", p.id))).unwrap().clone();
    h.app.run("preset.favorite", json!({"id":p.id,"favorite":true})).unwrap();
    request(&mut h, "ui.clickWidget", json!({"id":"field:filterPresets"}));
    request(&mut h, "ui.text", json!({"text":p.name}));
    let has = |h: &Headless, id: &str| h.app.widgets.iter().any(|(key, _)| key == id);
    h.step();
    assert!(has(&h, &format!("preset:{}", p.id)));
    assert!(!has(&h, &format!("presetFavorite:{}", p.id)));
    request(&mut h, "ui.text", json!({"text":"-no-such-preset"}));
    request(&mut h, "ui.clickWidget", json!({"id":"presets:starred"}));
    h.step();
    assert!(!has(&h, &format!("preset:{}", p.id)));
    request(&mut h, "ui.clickWidget", json!({"id":"button:presetShowAll"}));
    h.step();
    assert!(has(&h, &format!("presetFavorite:{}", p.id)));
    assert!(!has(&h, "button:presetShowAll"));
    assert_eq!(original, h.app.session.develop_of(h.app.session.active().unwrap()).unwrap());
}

#[test]
fn switching_tools_keeps_photo_and_pending_error_clear_of_panel_feedback() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    let mut h = Headless::new(app, [1000., 640.], 1.);
    h.step();
    h.app.toast_error(&h.view.ctx, "Test file unavailable");
    let prior = h.app.ui.toast.clone();
    h.app.run("panel.masking", Value::Null).unwrap();
    h.step();
    assert_eq!(h.app.ui.toast, prior);
    let label = workspace_rect(&h, "workspace:toolStatus");
    assert!(label.top() >= h.app.canvas_rect.unwrap().bottom());
    assert!(!label.intersects(workspace_rect(&h, "workspace:selection")));
}

#[test]
fn short_compare_keeps_scope_and_link_controls_clear_of_the_photos() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned()[..3].to_vec();
    app.run("library.select", json!({"ids":ids,"active":ids[0]})).unwrap();
    app.run("view.compare", Value::Null).unwrap();
    let mut h = Headless::new(app, [640., 400.], 1.);
    h.step();
    h.step();
    let canvas = h.app.canvas_rect.unwrap();
    let scope = workspace_rect(&h, "workspace:workspace.compareScope");
    let link = workspace_rect(&h, "workspace:workspace.compareLink");
    assert!(scope.right() <= link.left() && scope.bottom() <= canvas.top() && link.bottom() <= canvas.top());
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:workspace.compareLink"}));
    assert!(h.app.ui.workflow.as_ref().unwrap().review.unlocked);
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:workspace.compareScope"}));
    assert!(!review::scoped(&h.app));
    assert_eq!(h.app.canvas_rect, Some(canvas));
}

#[test]
fn a_narrow_window_keeps_the_photo_and_mask_selection_when_the_browser_folds() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("panel.masking", Value::Null).unwrap();
    app.run("mask.add", json!({"kind":"radial"})).unwrap();
    let mask = app.session.active_mask.unwrap();
    let mut h = Headless::new(app, [1000., 640.], 1.);
    h.step();
    h.step();
    let row = format!("mask:{mask}");
    assert!(workspace_rect(&h, "panel:mask_browser").contains_rect(workspace_rect(&h, &row)));
    let width = h.app.canvas_rect.unwrap().width();
    h.size.x = 850.;
    h.step();
    h.step();
    assert!(!h.app.widgets.iter().any(|(k, _)| k == "panel:mask_browser"));
    assert!(workspace_rect(&h, "panel:right_panel").contains_rect(workspace_rect(&h, &row)));
    assert!(h.app.canvas_rect.unwrap().width() >= width);
    h.size.x = 1000.;
    h.step();
    h.step();
    assert!(workspace_rect(&h, "panel:mask_browser").contains_rect(workspace_rect(&h, &row)));
    assert_eq!(h.app.session.active_mask, Some(mask));
}

#[test]
fn a_pinned_strip_shrinks_before_it_crowds_out_the_comparison() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned()[..4].to_vec();
    app.run("library.select", json!({"ids":ids,"active":ids[0]})).unwrap();
    app.run("view.compare", Value::Null).unwrap();
    app.ui.filmstrip = true;
    let mut h = Headless::new(app, [640., 680.], 1.);
    h.step();
    h.step();
    let strip = workspace_rect(&h, "filmstrip");
    h.size.y = 400.;
    h.step();
    h.step();
    let small = workspace_rect(&h, "filmstrip");
    let canvas = h.app.canvas_rect.unwrap();
    assert!(small.height() < strip.height() && canvas.bottom() <= small.top());
    let id = format!("film:{}", ids[3].0);
    assert!(small.contains_rect(workspace_rect(&h, &id)));
    request(&mut h, "ui.clickWidget", json!({"id":id}));
    assert_eq!(h.app.session.active(), Some(ids[3]));
}

#[test]
fn changing_the_sync_source_hides_the_old_preview_and_disarms_replacement() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned()[..2].to_vec();
    app.run("library.select", json!({"ids":ids,"active":ids[0]})).unwrap();
    app.run("develop.copy", json!({"groups":["masks"]})).unwrap();
    app.run("workspace.syncSelection", Value::Null).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    h.step();
    h.step();
    let has_preview = |h: &Headless| h.app.widgets.iter().any(|(k, _)| k == "previewLocalEdits");
    assert!(has_preview(&h));
    request(&mut h, "ui.clickWidget", json!({"id":"replaceLocalEdits"}));
    assert!(h.app.ui.replace_local_edits);
    h.app.run("library.select", json!({"ids":ids,"active":ids[1]})).unwrap();
    h.step();
    h.step();
    assert!(!has_preview(&h));
    assert!(!h.app.ui.replace_local_edits);
    assert_eq!(h.request("ui.dialog.confirm", json!({}), Duration::from_secs(20))["ok"], false);
}

#[test]
fn the_export_report_opens_on_errors_and_keeps_skips_separate_from_writes() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let mut files = vec![json!({"path":"gallery/one.jpg"}), json!({"file":"two.raw","error":"offline"})];
    files.extend((0..11).map(|i| json!({"skipped":format!("gallery/skip-{i}.jpg")})));
    record_export(&mut app, json!({"files":files}));
    app.run("dialog.export", Value::Null).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    h.step();
    h.step();
    let visible = |h: &Headless, index: usize| h.app.widgets.iter().any(|(key, _)| *key == format!("exportResult:file:{index}"));
    let click = |h: &mut Headless, id: &str| {
        request(h, "ui.clickWidget", json!({"id":id}));
        h.step();
    };
    click(&mut h, "workspace:lastExport");
    assert!(visible(&h, 1) && !visible(&h, 0));
    click(&mut h, "button:exportResult:1");
    assert!(visible(&h, 2) && !visible(&h, 1) && !visible(&h, 12));
    click(&mut h, "exportResult:next");
    assert!(visible(&h, 12) && !visible(&h, 2));
    click(&mut h, "button:exportResult:2");
    assert!(visible(&h, 0) && !visible(&h, 12));
    record_export(&mut h.app, json!({"files":[{"skipped":"gallery/one.jpg"}]}));
    h.step();
    h.step();
    assert!(visible(&h, 0) && !visible(&h, 1));
    assert!(h.app.widgets.iter().any(|(k, _)| k == "button:exportResult:1"));
}

#[test]
fn highlight_review_stays_visible_and_escape_discards_only_the_preview() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let photo = app.session.active().unwrap();
    app.run("panel.masking", Value::Null).unwrap();
    let mut h = Headless::new(app, [1000., 640.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    let original = h.app.session.develop_of(photo).unwrap();
    request(&mut h, "ui.clickWidget", json!({"id":"maskNew:highlights"}));
    assert!(crate::tasks::wait_for(&mut h.app, &h.view.ctx, "Preview Highlights", Duration::from_secs(30)));
    h.step();
    h.step();
    let bounds = workspace_rect(&h, "panel:mask_browser");
    for key in
        ["slider:highlightLimit", "sliderValue:highlightFeather", "mask:highlightCoverage", "button:applyHighlights", "button:cancelHighlights"]
    {
        assert!(bounds.contains_rect(workspace_rect(&h, key)), "{key}");
    }
    request(&mut h, "ui.clickWidget", json!({"id":"slider:highlightLimit","fx":0.64}));
    request(&mut h, "ui.key", json!({"key":"Escape"}));
    h.step();
    assert!(h.app.widgets.iter().any(|(k, _)| k == "maskNew:highlights"));
    request(&mut h, "ui.key", json!({"key":"Enter"}));
    assert!(crate::tasks::wait_for(&mut h.app, &h.view.ctx, "Preview Highlights", Duration::from_secs(30)));
    h.step();
    assert!(h.app.widgets.iter().any(|(k, _)| k == "button:cancelHighlights"));
    assert_eq!(h.app.ui.right, RightPanel::Masking);
    assert_eq!(h.app.session.develop_of(photo).unwrap(), original);
}

#[test]
fn individual_people_are_reachable_before_and_after_the_first_mask() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("panel.masking", Value::Null).unwrap();
    let mut h = Headless::new(app, [1000., 640.], 1.);
    h.step();
    h.step();
    let rail = workspace_rect(&h, "panel:mask_browser");
    let group = workspace_rect(&h, "maskNew:people");
    let find = workspace_rect(&h, "button:findPeople");
    assert!(rail.contains_rect(find) && group.bottom() <= find.top());
    request(&mut h, "ui.clickWidget", json!({"id":"maskNew:radial"}));
    h.step();
    h.step();
    let find = workspace_rect(&h, "button:findPeople");
    let brush = workspace_rect(&h, "maskNew:brush");
    assert!(rail.contains_rect(find) && find.left() >= brush.right() && brush.y_range().contains(find.center().y));
    assert!(find.bottom() <= workspace_rect(&h, "mask:1").top());
}

#[test]
fn status_and_quick_filters_share_one_session_and_dispatch_once() {
    let app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let mut h = Headless::new(app, [1920., 960.], 1.);
    assert!(h.settle(Duration::from_secs(20)));
    let (before, _) = lightcraft_workspace_runtime::status(&mut h.app.session);
    let filter_commands = |app: &LightcraftApp| app.session.journal.iter().filter(|(id, _)| id == "library.filter").count();
    let initial = filter_commands(&h.app);
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:filter:four"}));
    let (filtered, _) = lightcraft_workspace_runtime::status(&mut h.app.session);
    assert!(filtered.visible < before.visible);
    assert_eq!(filter_commands(&h.app), initial + 1);
    assert_eq!(filtered.filtered_total, Some(before.visible));
    request(&mut h, "ui.clickWidget", json!({"id":"workspace:filter:four"}));
    let (restored, _) = lightcraft_workspace_runtime::status(&mut h.app.session);
    assert_eq!(restored.visible, before.visible);
    assert_eq!(filter_commands(&h.app), initial + 2);
    assert!(workspace_rect(&h, "workspace:selection").is_positive());
}

#[test]
fn the_auto_button_and_shortcut_keep_custom_color_and_undo_in_one_step() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let id = app.session.active().unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    app.run("develop.set", json!({"values":{"color.vibrance":-22.0,"color.saturation":13.0}})).unwrap();
    let original = app.session.develop_of(id).unwrap();
    let mut h = Headless::new(app, [1440., 900.], 1.);
    let mut edits = Vec::new();
    for (method, params) in [("ui.clickWidget", json!({"id":"button:auto"})), ("ui.key", json!({"key":"A","shift":true}))] {
        assert!(h.settle(Duration::from_secs(20)));
        let count = h.app.session.commits();
        request(&mut h, method, params);
        assert!(h.settle(Duration::from_secs(20)));
        assert_eq!(h.app.session.commits(), count + 1);
        let edited = h.app.session.develop_of(id).unwrap();
        assert_eq!(edited.color, original.color);
        assert_ne!(edited.light, original.light);
        edits.push(edited);
        h.app.run("edit.undo", Value::Null).unwrap();
        assert_eq!(h.app.session.develop_of(id).unwrap(), original);
    }
    assert_eq!(edits[0], edits[1]);
}

#[test]
fn filtered_compare_advances_once_from_menu_key_and_star() {
    for entry in ["menu", "key", "star"] {
        let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
        let ids = app.session.visible_shared().1;
        app.run("photo.rate", json!({"ids":ids.as_ref(),"rating":0})).unwrap();
        app.run("library.filter", json!({"rating":0,"ratingOp":"exactly"})).unwrap();
        app.run("library.select", json!({"ids":[ids[0]]})).unwrap();
        app.run("view.compare", Value::Null).unwrap();
        app.ui.auto_advance = true;
        let mut h = Headless::new(app, [1560., 900.], 1.);
        h.step();
        h.step();
        let count = |app: &LightcraftApp| app.session.journal.iter().filter(|(cmd, _)| cmd == "photo.rate").count();
        let before = count(&h.app);
        match entry {
            "menu" => {
                crate::menubar::run_item(&mut h.app, "photo.rate", json!({"rating":4})).unwrap();
            }
            "key" => request(&mut h, "ui.key", json!({"key":"4"})),
            _ => request(&mut h, "ui.clickWidget", json!({"id":"star:bottom:4"})),
        }
        h.step();
        assert_eq!(count(&h.app), before + 1, "{entry}");
        assert_eq!(h.app.session.active(), Some(ids[2]), "{entry}");
        assert_eq!(h.app.ui.compare, Some((ids[0].0, ids[2].0)), "{entry}");
        assert_eq!(h.app.session.catalog.photo(ids[0]).unwrap().rating, 0);
        assert_eq!(h.app.session.catalog.photo(ids[1]).unwrap().rating, 4);
        h.app.run("edit.undo", Value::Null).unwrap();
        assert_eq!(h.app.session.catalog.photo(ids[1]).unwrap().rating, 0);
    }
}

#[test]
fn collapsed_stack_strip_and_navigation_share_the_engine_group() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_shared().1;
    let first = &ids[..3];
    let second = &ids[4..8];
    for group in [first, second] {
        app.run("stack.group", json!({"ids":group,"top":group[0],"collapsed":true})).unwrap();
    }
    app.run("library.select", json!({"ids":[first[0]]})).unwrap();
    app.run("view.compareStack", Value::Null).unwrap();
    let mut h = Headless::new(app, [1280., 800.], 1.);
    let shows = |h: &Headless, id: lightcraft_catalog::PhotoId| h.app.widgets.iter().any(|(w, _)| *w == format!("film:{}", id.0));
    h.step();
    h.step();
    assert!(first.iter().all(|id| shows(&h, *id)));
    assert!(!shows(&h, second[0]));
    h.app.run("workspace.compareScope", Value::Null).unwrap();
    h.step();
    assert!(!shows(&h, first[2]));
    h.app.run("workspace.compareScope", Value::Null).unwrap();
    h.app.run("workspace.develop", Value::Null).unwrap();
    h.app.run("workspace.next", Value::Null).unwrap();
    assert_eq!(h.app.session.active(), Some(first[2]));
    h.app.run("workspace.previous", Value::Null).unwrap();
    h.app.run("workspace.library", Value::Null).unwrap();
    h.step();
    assert_eq!(h.app.session.active(), Some(first[1]));
    request(&mut h, "ui.clickWidget", json!({"id":format!("film:{}",first[2].0)}));
    assert_eq!(h.app.session.active(), Some(first[2]));
    h.app.run("compare.nextStack", Value::Null).unwrap();
    h.step();
    assert!(second.iter().all(|id| shows(&h, *id)));
    assert!(!shows(&h, first[0]));
    h.app.run("compare.finishStack", Value::Null).unwrap();
    assert_eq!(h.app.session.selected(), [second[0]]);
}

#[test]
fn named_loupe_rating_drops_the_last_filtered_edit_and_export_target() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_shared().1;
    app.run("photo.rate", json!({"ids":ids.as_ref(),"rating":0})).unwrap();
    app.run("photo.rate", json!({"ids":[ids[0]],"rating":5})).unwrap();
    app.run("library.filter", json!({"rating":5})).unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    mark(&mut app, "photo.rate", json!({"rating":1}), true).unwrap();
    assert!(app.session.visible().is_empty());
    assert!(app.session.active().is_none() && app.session.selected().is_empty());
    assert!(!crate::menus::ui_enabled(&app, "dialog.export"));
}

#[test]
fn switching_demo_libraries_rejects_old_strip_input_even_with_reused_ids() {
    use lightcraft_workspace_api::{Request, SelectionMode};
    use lightcraft_workspace_ui::sheet::Action;
    let root = std::env::temp_dir().join(format!("workspace-switch-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let mut session = Session::new().with_fs();
    for name in ["first", "second"] {
        session.open_library(root.join(name), true).unwrap();
        session.close_library().unwrap();
    }
    session.open_library(root.join("first"), false).unwrap();
    let mut app = LightcraftApp::new_workspace(session, Services::default());
    let ids = app.session.visible_shared().1;
    app.run("library.select", json!({"ids":&ids[..4]})).unwrap();
    app.run("view.compare", Value::Null).unwrap();
    let old = review::view(&mut app, true).model;
    let target = lightcraft_workspace_runtime::photos::key(&app.session, ids[3]);
    app.run("app.openLibrary", json!({"path":root.join("second")})).unwrap();
    let current = app.session.selection.clone();
    assert!(app.session.catalog.photo(ids[3]).is_some());
    assert!(!review::scoped(&app) && app.ui.compare.is_none());
    let action = Action::Select(Request::Select(target, SelectionMode::Replace));
    assert!(sheet::dispatch(&mut app, old, action, true).is_err());
    assert_eq!(app.session.selection, current);
    app.session.close_library().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn opening_a_grid_photo_does_not_submit_the_selection_twice() {
    let app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let mut h = Headless::new(app, [1280., 800.], 1.);
    h.step();
    h.step();
    let ids = h.app.session.visible_shared().1;
    let id = ids.iter().copied().find(|id| Some(*id) != h.app.session.active()).unwrap();
    let start = h.app.session.journal.len();
    request(&mut h, "ui.clickWidget", json!({"id":format!("thumb:{}",id.0),"count":2}));
    h.step();
    assert_eq!(h.app.ui.view, ViewMode::Detail);
    assert_eq!(h.app.session.selected(), [id]);
    assert_eq!(h.app.session.journal[start..].iter().filter(|(cmd, _)| cmd == "library.select").count(), 1);
}

#[test]
fn a_numeric_draft_cannot_cross_local_objects_on_the_same_photo() {
    for eye in [false, true] {
        let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
        app.run("workspace.develop", Value::Null).unwrap();
        let id = app.session.active().unwrap();
        for x in [0.25, 0.65] {
            if eye {
                app.run("redeye.add", json!({"center":[x,0.4],"rx":0.03,"ry":0.02})).unwrap();
            } else {
                app.run("spot.add", json!({"points":[[x,0.4]],"size":0.03,"source":[0.1,0.1]})).unwrap();
            }
        }
        let control = if eye { "redEye.darken" } else { "ui.removeOpacity" };
        app.run(if eye { "panel.redeye" } else { "panel.remove" }, json!({})).unwrap();
        app.ui.eye = 0;
        if !eye {
            app.run("spot.select", json!({"index":0})).unwrap();
        }
        let mut h = Headless::new(app, [1560., 960.], 1.);
        h.step();
        h.step();
        let before = h.app.session.develop_of(id).unwrap();
        let undo = h.app.session.undo.len();
        if eye {
            let key = egui::Id::unique(("red-eye-field-record", id, 0usize, control));
            let parts = h.view.ctx.data(|d| d.get_temp::<lightcraft_workspace_ui::parameter::Parts>(key)).unwrap();
            assert!(h.app.widgets.iter().any(|(name, r)| *name == format!("sliderValue:{control}") && *r == parts.value));
        }
        request(&mut h, "ui.clickWidget", json!({"id":format!("sliderValue:{control}")}));
        request(&mut h, "ui.text", json!({"text":"17"}));
        if eye {
            h.app.ui.eye = 1;
        } else {
            h.app.run("spot.select", json!({"index":1})).unwrap();
        }
        h.step();
        request(&mut h, "ui.key", json!({"key":"Enter"}));
        assert_eq!(h.app.session.undo.len(), undo, "{control} changed another object");
        assert_eq!(h.app.session.develop_of(id).unwrap(), before);
        assert!(h.app.session.interaction.is_none());
    }
}

#[test]
fn a_late_drag_update_and_release_leave_an_automation_client_in_control() {
    use crate::widgets::SliderOut;
    use lightcraft_workspace_api::edit::Adjustment;
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    let id = app.session.active().unwrap();
    let spec = lightcraft_develop::controls::find("light.exposure").unwrap();
    let mut out = SliderOut { drag_started: true, value: Some(0.8), ..Default::default() };
    editing::apply(&mut app, spec, out, Adjustment::Global(spec.id));
    app.run("develop.beginInteraction", json!({"label":spec.label})).unwrap();
    app.run("develop.set", json!({"control":spec.id,"value":1.4})).unwrap();
    let serial = app.session.interaction_serial().unwrap();
    out.drag_started = false;
    out.drag_stopped = true;
    out.value = Some(-0.9);
    editing::apply(&mut app, spec, out, Adjustment::Global(spec.id));
    assert_eq!(app.session.interaction_serial(), Some(serial));
    assert_eq!(app.session.develop_of(id).unwrap().light.exposure, 1.4);
    app.run("develop.cancelInteraction", json!({})).unwrap();
    assert_eq!(app.session.develop_of(id).unwrap().light.exposure, 0.8);
}

#[test]
fn switching_masks_and_reading_the_accessibility_tree_cannot_apply_a_pending_amount() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    app.run("panel.masking", Value::Null).unwrap();
    app.run("mask.add", json!({"kind":"radial"})).unwrap();
    let first = app.session.active_mask.unwrap();
    app.run("mask.add", json!({"kind":"linear"})).unwrap();
    let id = app.session.active().unwrap();
    let mut h = Headless::new(app, [1560., 1000.], 1.);
    h.step();
    h.step();
    let before = h.app.session.develop_of(id).unwrap();
    let undo = h.app.session.undo.len();
    request(&mut h, "ui.clickWidget", json!({"id":"sliderValue:amount"}));
    request(&mut h, "ui.text", json!({"text":"43"}));
    request(&mut h, "ui.accessibility", json!({}));
    h.app.run("mask.select", json!({"id":first})).unwrap();
    h.step();
    request(&mut h, "ui.key", json!({"key":"Enter"}));
    request(&mut h, "ui.accessibility", json!({}));
    assert_eq!(h.app.session.undo.len(), undo);
    assert_eq!(h.app.session.develop_of(id).unwrap(), before);
}

#[test]
fn escape_cancels_the_held_slider_without_back_navigation_or_a_late_commit() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    let mut h = Headless::new(app, [1440., 900.], 1.);
    h.step();
    h.step();
    let id = h.app.session.active().unwrap();
    let before = h.app.session.develop_of(id).unwrap();
    let undo = h.app.session.undo.len();
    let r = h.app.widgets.iter().find(|(n, _)| n == "slider:light.exposure").unwrap().1;
    let start = r.center();
    let end = start + egui::vec2(r.width() * 0.25, 0.);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    for e in [egui::Event::PointerMoved(start), button(start, true), egui::Event::PointerMoved(end)] {
        h.events.push(e);
        h.step();
    }
    assert!(h.app.session.interaction_serial().is_some());
    assert_ne!(h.app.session.develop_of(id).unwrap(), before);
    request(&mut h, "ui.key", json!({"key":"Escape"}));
    h.events.push(button(end, false));
    h.step();
    assert_eq!(mode(&h.app.ui), Some(Mode::Develop));
    assert!(h.app.session.interaction_serial().is_none());
    assert_eq!(h.app.session.develop_of(id).unwrap(), before);
    assert_eq!(h.app.session.undo.len(), undo);
}

/// The product inventory is a release contract. Check both directions so
/// a new upstream action cannot silently bypass shortcut and menu review.
#[cfg(target_os = "macos")]
#[test]
fn inventory_covers_the_active_registry_and_menus() {
    use std::collections::BTreeMap;
    let app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let commands = crate::control::all_commands(&app);
    let mut registry = BTreeMap::new();
    for entry in commands.as_array().unwrap() {
        let id = entry["id"].as_str().unwrap();
        assert!(registry.insert(id, entry).is_none(), "duplicate command {id}");
    }
    let mut menus = BTreeMap::new();
    for entry in crate::menus::menu_entries(&app) {
        assert!(menus.insert(entry.id, entry.menu.join(" > ")).is_none());
    }
    let inventory = include_str!("../../../../docs/default-ui-inventory.tsv");
    for row in inventory.lines().skip(1) {
        let columns: Vec<_> = row.split('\t').collect();
        assert_eq!(columns.len(), 11, "{row}");
        let id = columns[0];
        let entry = registry.remove(id).unwrap_or_else(|| panic!("stale or duplicate inventory entry {id}"));
        assert_eq!(entry["label"], columns[1], "{id}");
        let kind = if entry["ui"] == true {
            if id == "app.export" { "host export" } else { "UI" }
        } else if entry["read_only"] == true {
            "Engine read-only"
        } else {
            "Engine"
        };
        assert_eq!(kind, columns[8], "{id}");
        let shortcut = entry["shortcut"].as_str().unwrap_or_default();
        if id == "workspace.removeCandidate" {
            assert!(shortcut.is_empty(), "Survey owns / locally");
            assert_eq!(columns[7], "/ (Survey)");
        } else {
            assert_eq!(shortcut, columns[7], "{id}");
        }
        assert_eq!(menus.remove(id).as_deref().unwrap_or("—"), columns[9], "{id}");
    }
    assert!(registry.is_empty(), "unreviewed commands: {:?}", registry.keys());
    assert!(menus.is_empty(), "unreviewed menu items: {:?}", menus.keys());
}

#[test]
fn a_failed_open_keeps_the_show_but_a_new_library_drops_faces_and_slides() {
    let root = std::env::temp_dir().join(format!("workspace-show-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let mut s = Session::new().with_fs();
    s.open_library(root.join("destination"), true).unwrap();
    s.close_library().unwrap();
    s.open_library(root.join("source"), true).unwrap();
    let mut app = LightcraftApp::new_workspace(s, Services::default());
    let key = (app.session.active().unwrap().0, 0);
    app.ui.unnamed_selected.insert(key);
    app.ui.unnamed_anchor = Some(0);
    app.ui.unnamed_name = "Test".into();
    app.ui.person_page = Some("Test".into());
    app.run("view.slideshow", json!({"manual":true})).unwrap();
    let invalid = root.join("file");
    std::fs::write(&invalid, []).unwrap();
    assert!(app.run("app.openLibrary", json!({"path":invalid})).is_err());
    assert!(app.ui.slideshow.is_some() && app.ui.unnamed_selected.contains(&key));
    app.run("app.openLibrary", json!({"path":root.join("destination")})).unwrap();
    let selection = app.session.selection.clone();
    assert!(app.ui.slideshow.is_none() && !app.ui.fullscreen);
    assert!(app.ui.unnamed_selected.is_empty() && app.ui.unnamed_anchor.is_none());
    assert!(app.ui.person_page.is_none() && app.ui.unnamed_name.is_empty());
    assert!(app.run("slideshow.next", Value::Null).is_err());
    assert_eq!(app.session.selection, selection);
    app.session.close_library().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_independent_effects_form_enables_dependent_rows_and_undoes_a_number_once() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    app.ui.open_sections = vec!["effects".into()];
    let id = app.session.active().unwrap();
    let mut h = Headless::new(app, [1440., 900.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    let before = h.app.session.develop_of(id).unwrap();
    let undo = h.app.session.undo.len();
    request(&mut h, "ui.clickWidget", json!({"id":"sliderValue:grain.amount"}));
    request(&mut h, "ui.text", json!({"text":"35"}));
    request(&mut h, "ui.key", json!({"key":"Enter"}));
    assert_eq!(h.app.session.develop_of(id).unwrap().grain.amount, 35.);
    assert_eq!(h.app.session.undo.len(), undo + 1);
    request(&mut h, "ui.scroll", json!({"dy":-240.}));
    assert!(h.settle(Duration::from_secs(15)));
    request(&mut h, "ui.clickWidget", json!({"id":"sliderValue:grain.size"}));
    request(&mut h, "ui.text", json!({"text":"40"}));
    request(&mut h, "ui.key", json!({"key":"Enter"}));
    assert_eq!(h.app.session.develop_of(id).unwrap().grain.size, 40.);
    h.app.run("edit.undo", Value::Null).unwrap();
    assert_eq!(h.app.session.develop_of(id).unwrap().grain.size, before.grain.size);
    assert_eq!(h.app.session.develop_of(id).unwrap().grain.amount, 35.);
    h.app.run("edit.undo", Value::Null).unwrap();
    assert_eq!(*h.app.session.develop_of(id).unwrap(), *before);
}

#[test]
fn leaving_an_effect_number_for_a_style_commits_in_visual_order() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    app.run("workspace.develop", Value::Null).unwrap();
    app.ui.open_sections = vec!["effects".into()];
    let id = app.session.active().unwrap();
    let mut h = Headless::new(app, [1440., 900.], 1.);
    assert!(h.settle(Duration::from_secs(15)));
    let before = h.app.session.develop_of(id).unwrap();
    let undo = h.app.session.undo.len();
    request(&mut h, "ui.clickWidget", json!({"id":"sliderValue:effects.clarity"}));
    request(&mut h, "ui.text", json!({"text":"8"}));
    request(&mut h, "ui.clickWidget", json!({"id":"button:vignetteStyle-colorPriority"}));
    h.step();
    let after = h.app.session.develop_of(id).unwrap();
    assert_eq!(after.effects.clarity, 8.);
    assert_eq!(after.vignette.style, lightcraft_develop::VignetteStyle::ColorPriority);
    assert_eq!(h.app.session.undo.len(), undo + 2);
    h.app.run("edit.undo", Value::Null).unwrap();
    let first = h.app.session.develop_of(id).unwrap();
    assert_eq!(first.effects.clarity, 8.);
    assert_eq!(first.vignette.style, before.vignette.style);
    h.app.run("edit.undo", Value::Null).unwrap();
    assert_eq!(*h.app.session.develop_of(id).unwrap(), *before);
}

fn slider_hit(h: &Headless, control: &str) -> crate::widgets::WidgetHit {
    h.app
        .widget_hits
        .iter()
        .find(|(name, _)| name == &format!("slider:{control}"))
        .map(|(_, hit)| *hit)
        .unwrap_or_else(|| panic!("no slider hit for {control}"))
}

/// Focus the next workspace slider until `control` is reached.
fn focus_workspace_control(h: &mut Headless, control: &str) {
    for _ in 0..64 {
        let r = h.app.run("develop.focusNextControl", json!({})).unwrap_or_else(|e| panic!("focusNextControl: {e}"));
        let focused = r["control"].as_str().unwrap_or_else(|| panic!("focusNextControl result: {r}"));
        h.step();
        if focused == control {
            h.step();
            return;
        }
    }
    panic!("{control} was not reached by focusNextControl");
}

fn control_value(h: &Headless, photo: lightcraft_catalog::PhotoId, control: &str) -> f64 {
    let d = h.app.session.develop_of(photo).expect("the active photo has settings");
    lightcraft_develop::controls::get(&d, control).unwrap_or_else(|| panic!("no value for {control}"))
}

/// The keyboard slider commands walk the real focus stops of Craftone's independent rows in panel order:
/// closed sections are absent, disabled rows are skipped, focus is adopted by the shortcut gate, and a row below
/// the visible panel is scrolled into view.
#[test]
fn focus_commands_walk_enabled_workspace_sliders_and_skip_closed_and_disabled_rows() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    app.run("library.select", json!({"ids": [ids[0]]})).unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    app.ui.open_sections = vec!["light".into(), "effects".into()];
    let mut h = Headless::new(app, [1280.0, 420.0], 1.0);
    assert!(h.settle(Duration::from_secs(15)));

    assert!(slider_hit(&h, "light.exposure").enabled);
    assert!(slider_hit(&h, "grain.amount").enabled);
    assert!(!slider_hit(&h, "grain.size").enabled, "a dependent workspace slider publishes its disabled state");
    assert!(!h.app.widget_hits.iter().any(|(name, _)| name == "slider:detail.sharpenAmount"), "a closed section publishes no slider");
    assert!(!slider_hit(&h, "grain.amount").interact_rect.is_positive(), "grain.amount starts below the visible panel");

    let r = h.app.run("develop.focusPreviousControl", json!({})).unwrap();
    assert_eq!(r["control"], "grain.amount", "previous from nothing skips disabled and closed rows");
    assert!(
        h.step_until(Duration::from_secs(15), |h| {
            h.app.widget_hits.iter().find(|(name, _)| name == "slider:grain.amount").is_some_and(|(_, hit)| hit.interact_rect.is_positive())
        }),
        "the focused workspace slider scrolls into view"
    );
    let grain = slider_hit(&h, "grain.amount");
    let rec = craft::ui::runtime::focus::focused_rec(&h.view.ctx).expect("a real focus stop");
    assert_eq!(rec.stop.id, grain.id);
    assert!(crate::widgets::slider_has_focus(&h.view.ctx), "the workspace row's focus is adopted by the shortcut gate");

    let expected = [
        "light.exposure",
        "light.contrast",
        "light.highlights",
        "light.shadows",
        "light.whites",
        "light.blacks",
        "effects.texture",
        "effects.clarity",
        "effects.dehaze",
        "vignette.amount",
        "grain.amount",
        "light.exposure",
    ];
    for control in expected {
        let r = h.app.run("develop.focusNextControl", json!({})).unwrap();
        assert_eq!(r["control"], control);
        h.step();
        let rec = craft::ui::runtime::focus::focused_rec(&h.view.ctx).expect("a real focus stop");
        assert_eq!(rec.stop.id, slider_hit(&h, control).id, "{control}: the command focuses the row's real widget id");
        assert!(crate::widgets::slider_has_focus(&h.view.ctx), "{control}: the workspace row keeps slider focus");
    }
    let r = h.app.run("develop.focusPreviousControl", json!({})).unwrap();
    assert_eq!(r["control"], "grain.amount", "previous wraps across the enabled workspace rows");
}

/// Focused nudges reach each migrated command-capable workspace adapter (`workspace_slider`, Basic, Curve, Detail,
/// Optics/Defringe and Lens Blur), change the right control once, and undo as one step.
#[test]
fn focused_workspace_nudges_reach_each_migrated_adapter_and_undo_once() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    app.run("library.select", json!({"ids": [ids[0]]})).unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    app.run("develop.merge", json!({"settings": {"lens_blur": {"enabled": true, "amount": 50.0}}, "label": "Lens Blur"})).unwrap();
    app.ui.open_sections = vec!["light".into(), "effects".into(), "detail".into(), "optics".into(), "lensBlur".into()];
    app.ui.toggle_flyout("curve");
    let mut h = Headless::new(app, [1280.0, 900.0], 1.0);
    assert!(h.settle(Duration::from_secs(15)));
    let photo = ids[0];

    for control in ["light.exposure", "effects.texture", "curve.highlights", "detail.sharpenAmount", "optics.distortion", "lensBlur.amount"] {
        focus_workspace_control(&mut h, control);
        let rec = craft::ui::runtime::focus::focused_rec(&h.view.ctx).expect("a real focus stop");
        assert_eq!(rec.stop.id, slider_hit(&h, control).id, "{control}");
        assert!(crate::widgets::slider_has_focus(&h.view.ctx), "{control}");

        let spec = lightcraft_develop::controls::find(control).unwrap();
        let before_value = control_value(&h, photo, control);
        let before = h.app.session.develop_of(photo).unwrap();
        let undo = h.app.session.undo.len();
        let r = h.app.run("develop.nudgeFocused", json!({})).unwrap_or_else(|e| panic!("{control}: nudgeFocused: {e}"));
        assert_eq!(r["control"], control);
        assert_eq!(r["queued"], 1);
        h.step();
        let after = crate::widgets::nudged(spec, before_value, 1.0);
        assert_eq!(control_value(&h, photo, control), after, "{control}: one step up");
        assert_eq!(h.app.session.undo.len(), undo + 1, "{control}: one undo step");
        h.step();
        assert_eq!(control_value(&h, photo, control), after, "{control}: the queued step lands once");
        assert_eq!(h.app.session.undo.len(), undo + 1, "{control}: no second undo entry");
        h.app.run("edit.undo", Value::Null).unwrap();
        h.step();
        assert_eq!(*h.app.session.develop_of(photo).unwrap(), *before, "{control}: undo restores the photo");
    }

    focus_workspace_control(&mut h, "light.exposure");
    let exposure = lightcraft_develop::controls::find("light.exposure").unwrap();
    for (command, steps) in [("develop.increaseFocusedLarge", 5), ("develop.decreaseFocused", -1), ("develop.decreaseFocusedLarge", -5)] {
        let before_value = control_value(&h, photo, "light.exposure");
        let before = h.app.session.develop_of(photo).unwrap();
        let undo = h.app.session.undo.len();
        let r = h.app.run(command, json!({})).unwrap_or_else(|e| panic!("{command}: {e}"));
        assert_eq!(r["control"], "light.exposure");
        assert_eq!(r["queued"], steps);
        h.step();
        assert_eq!(control_value(&h, photo, "light.exposure"), crate::widgets::nudged(exposure, before_value, f64::from(steps)), "{command}");
        assert_eq!(h.app.session.undo.len(), undo + 1, "{command}: one undo step");
        h.app.run("edit.undo", Value::Null).unwrap();
        h.step();
        assert_eq!(*h.app.session.develop_of(photo).unwrap(), *before, "{command}: undo restores the photo");
    }
}

/// Focused nudges reach the migrated Mixer, point-color and grading rows, including the exact
/// indexed point-color id, and undo restores the photo without touching a sibling sample.
#[test]
fn focused_workspace_nudges_reach_mixer_point_color_and_grading_and_undo_once() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    app.run("library.select", json!({"ids": [ids[0]]})).unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    app.run(
        "develop.merge",
        json!({
            "settings": {
                "point_colors": [
                    {"lum": 0.72, "chroma": 0.14, "hue": 40.0, "hue_shift": 12.0, "range": 55.0},
                    {"lum": 0.45, "chroma": 0.10, "hue": 250.0, "hue_shift": -8.0, "range": 42.0}
                ],
                "grading": {
                    "shadows": {"hue": 30.0, "sat": 40.0, "lum": 10.0},
                    "midtones": {"hue": 120.0, "sat": 50.0, "lum": 5.0},
                    "highlights": {"hue": 240.0, "sat": 60.0, "lum": -5.0},
                    "blending": 55.0,
                    "balance": -12.0
                }
            },
            "label": "Mixer and grading fixture"
        }),
    )
    .unwrap();
    app.ui.open_sections = vec!["color".into()];
    app.ui.mixer_tab = "mixer".into();
    app.ui.mixer_adjust = "hsl".into();
    app.ui.mixer_group = "hue".into();
    app.ui.grading_mode = "3way".into();
    app.ui.toggle_flyout("mixer");
    app.ui.toggle_flyout("grading");
    let mut h = Headless::new(app, [1280.0, 1400.0], 1.0);
    assert!(h.settle(Duration::from_secs(15)));
    let photo = ids[0];

    let nudge = |h: &mut Headless, control: &str| {
        focus_workspace_control(h, control);
        let rec = craft::ui::runtime::focus::focused_rec(&h.view.ctx).expect("a real focus stop");
        assert_eq!(rec.stop.id, slider_hit(h, control).id, "{control}");
        assert!(crate::widgets::slider_has_focus(&h.view.ctx), "{control}");
        let spec = lightcraft_develop::controls::find(control).unwrap();
        let before_value = control_value(h, photo, control);
        let before = h.app.session.develop_of(photo).unwrap();
        let undo = h.app.session.undo.len();
        let r = h.app.run("develop.nudgeFocused", json!({})).unwrap_or_else(|e| panic!("{control}: nudgeFocused: {e}"));
        assert_eq!(r["control"], control);
        assert_eq!(r["queued"], 1);
        h.step();
        let after = crate::widgets::nudged(spec, before_value, 1.0);
        assert_eq!(control_value(h, photo, control), after, "{control}: one step up");
        assert_eq!(h.app.session.undo.len(), undo + 1, "{control}: one undo step");
        h.step();
        assert_eq!(control_value(h, photo, control), after, "{control}: the queued step lands once");
        assert_eq!(h.app.session.undo.len(), undo + 1, "{control}: no second undo entry");
        h.app.run("edit.undo", Value::Null).unwrap();
        h.step();
        assert_eq!(*h.app.session.develop_of(photo).unwrap(), *before, "{control}: undo restores the photo");
    };

    nudge(&mut h, "mixer.red.hue");
    nudge(&mut h, "grading.shadows.lum");
    nudge(&mut h, "grading.blending");

    h.app.ui.mixer_tab = "point".into();
    h.app.ui.point_color = 0;
    h.app.ui.grading_mode = "shadows".into();
    h.step();
    h.step();
    assert!(slider_hit(&h, "pointColor.0.hueShift").enabled);
    assert!(!h.app.widget_hits.iter().any(|(name, _)| name == "slider:pointColor.1.hueShift"));
    assert!(!h.app.widget_hits.iter().any(|(name, _)| name == "slider:grading.midtones.lum"));

    focus_workspace_control(&mut h, "pointColor.0.hueShift");
    let rec = craft::ui::runtime::focus::focused_rec(&h.view.ctx).expect("a real focus stop");
    assert_eq!(rec.stop.id, slider_hit(&h, "pointColor.0.hueShift").id);
    let before_samples = h.app.session.develop_of(photo).unwrap().point_colors.clone();
    let spec = lightcraft_develop::controls::find("pointColor.0.hueShift").unwrap();
    let undo = h.app.session.undo.len();
    let r = h.app.run("develop.nudgeFocused", json!({})).unwrap();
    assert_eq!(r["control"], "pointColor.0.hueShift");
    assert_eq!(r["queued"], 1);
    h.step();
    let after_samples = &h.app.session.develop_of(photo).unwrap().point_colors;
    assert_eq!(after_samples[0].hue_shift, crate::widgets::nudged(spec, before_samples[0].hue_shift, 1.0));
    assert_eq!(after_samples[1].hue_shift, before_samples[1].hue_shift, "sample 1 is untouched");
    assert_eq!(after_samples[1].range, before_samples[1].range, "sample 1 range is untouched");
    assert_eq!(h.app.session.undo.len(), undo + 1);
    h.step();
    assert_eq!(h.app.session.undo.len(), undo + 1, "the point-color step lands once");
    h.app.run("edit.undo", Value::Null).unwrap();
    h.step();
    assert_eq!(h.app.session.develop_of(photo).unwrap().point_colors[0].hue_shift, before_samples[0].hue_shift);
    assert_eq!(h.app.session.develop_of(photo).unwrap().point_colors[1].hue_shift, before_samples[1].hue_shift);

    nudge(&mut h, "grading.shadows.hue");
    nudge(&mut h, "grading.shadows.sat");
}

/// Physical arrow keys on a hovered workspace value readout nudge it once, a disabled row never takes a queued
/// nudge, and a step queued before the photo changes never lands on the next photo.
#[test]
fn workspace_hovered_nudges_apply_once_and_disabled_or_cross_photo_steps_do_not_land() {
    let mut app = LightcraftApp::new_workspace(Session::with_demo(), Services::default());
    let ids = app.session.visible_cloned();
    app.run("library.select", json!({"ids": [ids[0]]})).unwrap();
    app.run("workspace.develop", Value::Null).unwrap();
    app.ui.open_sections = vec!["light".into(), "effects".into()];
    let mut h = Headless::new(app, [1280.0, 900.0], 1.0);
    assert!(h.settle(Duration::from_secs(15)));
    let photo = ids[0];

    let arrow_up = |h: &mut Headless| {
        for pressed in [true, false] {
            h.events.push(egui::Event::Key {
                key: egui::Key::ArrowUp,
                physical_key: Some(egui::Key::ArrowUp),
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
    };

    for (control, focus) in [("light.exposure", true), ("effects.texture", false)] {
        if focus {
            let r = h.app.run("develop.focusNextControl", json!({})).unwrap();
            assert_eq!(r["control"], control);
            h.step();
        } else {
            request(&mut h, "ui.clickWidget", json!({"id": format!("slider:{control}")}));
            h.step();
        }
        assert!(crate::widgets::slider_has_focus(&h.view.ctx), "{control}: focus is adopted");
        request(&mut h, "ui.hoverWidget", json!({"id": format!("sliderValue:{control}")}));
        let spec = lightcraft_develop::controls::find(control).unwrap();
        let before = control_value(&h, photo, control);
        let undo = h.app.session.undo.len();
        arrow_up(&mut h);
        assert_eq!(control_value(&h, photo, control), crate::widgets::nudged(spec, before, 1.0), "{control}: Up on the hovered readout");
        assert_eq!(h.app.session.undo.len(), undo + 1, "{control}: one undo step");
    }

    let size_before = h.app.session.develop_of(photo).unwrap().grain.size;
    crate::widgets::queue_value_nudge(&h.view.ctx, "grain.size", 1);
    assert!(crate::widgets::value_nudge_pending(&h.view.ctx));
    h.step();
    assert_eq!(h.app.session.develop_of(photo).unwrap().grain.size, size_before, "a disabled row does not take the nudge");
    assert!(!crate::widgets::value_nudge_pending(&h.view.ctx));

    focus_workspace_control(&mut h, "light.exposure");
    let next = ids[1];
    let first_before = h.app.session.develop_of(photo).unwrap().light.exposure;
    let next_before = h.app.session.develop_of(next).unwrap().light.exposure;
    let r = h.app.run("develop.nudgeFocused", json!({})).unwrap();
    assert_eq!(r["control"], "light.exposure");
    assert!(crate::widgets::value_nudge_pending(&h.view.ctx));
    h.app.run("library.select", json!({"ids": [next]})).unwrap();
    assert_eq!(h.app.session.active(), Some(next));
    h.step();
    assert!(!crate::widgets::value_nudge_pending(&h.view.ctx), "the photo change drops the waiting step");
    assert_eq!(h.app.session.develop_of(photo).unwrap().light.exposure, first_before, "the first photo keeps its value");
    assert_eq!(h.app.session.develop_of(next).unwrap().light.exposure, next_before, "the queued step never lands on the next photo");
}
