//! Presets and Keyword List runtime contracts: cached models, ticks, validation and commands.
use std::sync::Arc;

use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    keyword_list::{Action, DropTarget, MenuAction, Tick},
    presets::{self as api, Operation, Request},
};
use lightcraft_workspace_runtime::{keyword_list, presets};
use serde_json::json;

#[test]
fn presets_group_favorites_search_cache_and_preview_follow_the_session() {
    let mut s = Session::with_demo();
    let mut cache = presets::Cache::default();
    let first = cache.read(&s);
    assert!(Arc::ptr_eq(&first, &cache.read(&s)), "an unchanged pass reuses the snapshot");
    assert!(!first.has_user());

    s.execute("preset.favorite", &json!({"id": "lc.warm-glow", "favorite": true})).unwrap();
    let next = cache.read(&s);
    assert!(!Arc::ptr_eq(&first, &next), "a preset change invalidates the snapshot");
    let favorites = next.groups.iter().find(|g| g.favorites).expect("Favorites section");
    assert_eq!(favorites.items.iter().map(|&i| next.entry(i).unwrap().id.as_str()).collect::<Vec<_>>(), ["lc.warm-glow"]);

    let found =
        api::search_groups(&next.groups, &next.entries, "warm", false, |name, builtin| if builtin { name.to_uppercase() } else { name.to_string() });
    assert!(found.iter().flat_map(|g| &g.items).any(|&i| next.entry(i).unwrap().id == "lc.warm-glow"));
    assert!(found.iter().all(|g| !g.favorites));
    assert!(api::search_groups(&next.groups, &next.entries, "no such preset", false, |name, _| name.to_string()).is_empty());
    let starred = api::search_groups(&next.groups, &next.entries, "warm", true, |name, _| name.to_string());
    assert!(starred.iter().all(|g| g.favorites));

    let active = s.active().unwrap();
    let commits = s.commits();
    let preview = presets::preview(&mut s, Some(active), "lc.golden-hour", 55.0).expect("preview settings");
    assert_eq!(s.commits(), commits, "preview never edits the photo");
    let preset = s.presets.iter().find(|p| p.id == "lc.golden-hour").cloned().unwrap();
    assert_eq!(preview.light.exposure, s.preset_applied(active, &preset, 55.0).unwrap().light.exposure);
}

#[test]
fn preset_commands_map_and_reject_stale_selection_photos_libraries_and_amount_undo() {
    let mut s = Session::with_demo();
    let mut cache = presets::Cache::default();
    let panel = cache.read(&s);
    let scope = presets::scope(&s);
    let req = |operation| Request::new(panel.library, panel.generation, scope.clone(), operation);
    assert_eq!(presets::command(&s, &req(Operation::CreateGroup { name: "Trips".into() })).unwrap().0, "preset.createGroup");
    assert_eq!(presets::command(&s, &req(Operation::Favorite { id: "lc.warm-glow".into(), favorite: true })).unwrap().0, "preset.favorite");
    assert!(presets::command(&s, &req(Operation::Update { id: "lc.golden-hour".into() })).unwrap_err().contains("built-in"));

    let apply = req(Operation::Apply { id: "lc.golden-hour".into(), amount: 100.0 });
    let (id, params) = presets::command(&s, &apply).unwrap();
    assert_eq!(id, "preset.apply");
    s.execute(id, &params).unwrap();
    let applied = presets::AppliedPreset::new(&s, "lc.golden-hour".into(), 100.0);
    assert!(applied.is_current(&s));
    let amount = Request::new(panel.library, panel.generation, presets::scope(&s), Operation::Amount { id: "lc.golden-hour".into(), amount: 55.0 });
    let commands = presets::amount_commands(&s, &amount).unwrap();
    assert_eq!(commands.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["edit.undo", "preset.apply"]);
    let undo_len = s.undo.len();
    for (id, params) in commands {
        s.execute(id, &params).unwrap();
    }
    assert_eq!(s.undo.len(), undo_len, "the new amount replaces the same undo step");
    assert!(!applied.is_current(&s), "the old amount owner is stale after replacement");
    s.execute("develop.set", &json!({"values": {"light.exposure": 0.75}})).unwrap();
    assert!(presets::amount_commands(&s, &req(Operation::Amount { id: "lc.golden-hour".into(), amount: 75.0 })).is_err());

    s.execute("library.select", &json!({"ids": []})).unwrap();
    assert!(presets::command(&s, &req(Operation::Apply { id: "lc.golden-hour".into(), amount: 100.0 })).unwrap_err().contains("selection"));
    let other = Session::with_demo();
    assert!(presets::command(&other, &req(Operation::Apply { id: "lc.golden-hour".into(), amount: 100.0 })).unwrap_err().contains("library"));

    let mut photos = Session::with_demo();
    let created = photos.execute("preset.create", &json!({"name": "Runtime", "group": "Tests"})).unwrap();
    let runtime_id = created["id"].as_str().unwrap().to_string();
    let user_panel = presets::Cache::default().read(&photos);
    let user_scope = presets::scope(&photos);
    let active = photos.active().unwrap();
    let next = photos.visible().iter().copied().find(|id| *id != active).unwrap();
    photos.execute("library.select", &json!({"ids": [next.0]})).unwrap();
    let update = Request::new(user_panel.library, user_panel.generation, user_scope, Operation::Update { id: runtime_id });
    assert!(presets::command(&photos, &update).unwrap_err().contains("active photo"));
}

#[test]
fn keyword_cache_reuses_layout_and_ticks_and_filters_the_tree() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    let first = ids[0];
    let second = ids[1];
    s.execute("photo.setMeta", &json!({"ids": [first], "addKeywords": ["travel|Italy", "beach"]})).unwrap();
    let mut cache = keyword_list::Cache::default();
    let tree = cache.tree(&s.catalog);
    assert!(Arc::ptr_eq(&tree, &cache.tree(&s.catalog)));
    let flat = cache.flat(&s.catalog);
    assert!(Arc::ptr_eq(&flat, &cache.flat(&s.catalog)));
    let (_, rows) = cache.rows(&s.catalog, "italy", &[]);
    let listed: Vec<String> = rows.iter().filter_map(|&shown| flat.row(shown)).map(|row| row.path.to_string()).collect();
    assert_eq!(listed, ["travel", "travel|Italy"]);
    let (_, again) = cache.rows(&s.catalog, "italy", &[]);
    assert!(Arc::ptr_eq(&rows, &again), "same filter and open levels reuse the row list");

    s.execute("photo.setMeta", &json!({"ids": [second], "addKeywords": ["travel|Spain"]})).unwrap();
    let next = cache.flat(&s.catalog);
    assert!(!next.same_layout(&flat), "a new keyword relayouts the tree");
    assert!(next.has("travel|Spain"));

    s.execute("library.select", &json!({"ids": [first, second]})).unwrap();
    assert_eq!(cache.ticks(&s.catalog, &s.selected()).tick("travel"), Tick::No);
    s.execute("photo.setMeta", &json!({"ids": [first], "addKeywords": ["travel"]})).unwrap();
    assert_eq!(cache.ticks(&s.catalog, &s.selected()).tick("travel"), Tick::Some);
    s.execute("photo.setMeta", &json!({"ids": [second], "addKeywords": ["travel"]})).unwrap();
    assert_eq!(cache.ticks(&s.catalog, &s.selected()).tick("travel"), Tick::All);
    let once = cache.ticks(&s.catalog, &s.selected());
    assert!(Arc::ptr_eq(&once, &cache.ticks(&s.catalog, &s.selected())));
    assert_eq!(cache.ticks(&s.catalog, &[first, first]).photos(), 1, "the same photo is never counted twice");
    s.execute("photo.setMeta", &json!({"ids": [first], "addKeywords": ["travel|Italy|Rome"]})).unwrap();
    let inside = cache.ticks(&s.catalog, &s.selected());
    assert!(inside.inside("travel").contains(&"Rome".to_string()), "inside names descend from the applied keyword");
}

#[test]
fn keyword_drop_rules_commands_and_stale_inputs_are_validated() {
    let mut s = Session::with_demo();
    for (name, parent) in [("Portugal", None), ("Lisbon", None), ("Spain", None), ("Lisbon", Some("Spain"))] {
        let mut params = json!({"name": name});
        params["parent"] = parent.map_or(serde_json::Value::Null, |p: &str| json!(p));
        s.execute("keyword.create", &params).unwrap();
    }
    let scope = keyword_list::Scope::of(&s);
    assert!(matches!(
        keyword_list::drop_keyword(&s, &scope, "Portugal", &DropTarget::Keyword("Portugal".into())).unwrap(),
        keyword_list::DropOutcome::Refused
    ));
    assert!(matches!(keyword_list::drop_keyword(&s, &scope, "Lisbon", &DropTarget::TopLevel).unwrap(), keyword_list::DropOutcome::Ignore));
    assert!(matches!(
        keyword_list::drop_keyword(&s, &scope, "Lisbon", &DropTarget::Keyword("Spain".into())).unwrap(),
        keyword_list::DropOutcome::Merge { .. }
    ));
    match keyword_list::drop_keyword(&s, &scope, "Portugal", &DropTarget::Keyword("Spain".into())).unwrap() {
        keyword_list::DropOutcome::Move { to, command, .. } => {
            assert_eq!(to, "Spain|Portugal");
            assert_eq!(command.0, "keyword.move");
        }
        other => panic!("expected a move, got {other:?}"),
    }

    let (id, params) = keyword_list::command(&s, &scope, &Action::Check { path: "Portugal".into(), remove: false }).unwrap().unwrap();
    assert_eq!(id, "photo.setMeta");
    assert_eq!(params["addKeywords"], json!(["Portugal"]));
    assert_eq!(keyword_list::command(&s, &scope, &Action::ShowPhotos("Portugal".into())).unwrap().unwrap().0, "library.filter");
    assert_eq!(
        keyword_list::command(&s, &scope, &Action::Menu(MenuAction::SetDefaultParent { path: "Portugal".into(), on: true })).unwrap().unwrap().0,
        "keyword.setDefaultParent"
    );
    assert_eq!(keyword_list::command(&s, &scope, &Action::ToggleOpen { path: "Spain".into(), open: true }).unwrap(), None);

    let active = s.active().unwrap();
    let next = s.visible().iter().copied().find(|id| *id != active).unwrap();
    s.execute("library.select", &json!({"ids": [next.0]})).unwrap();
    assert!(keyword_list::command(&s, &scope, &Action::Check { path: "Portugal".into(), remove: false }).is_err());
    let other = Session::with_demo();
    assert!(keyword_list::command(&other, &scope, &Action::ShowPhotos("Portugal".into())).is_err());
    let live = keyword_list::Scope::of(&s);
    assert!(keyword_list::command(&s, &live, &Action::DropPhotos { ids: vec![999_999], path: "Portugal".into() }).is_err());
}
