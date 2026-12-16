//! Live values, disabled controls, typed proposals and catalog-local style targets.
use lightcraft_engine::{Session, catalog::PhotoId};
use lightcraft_workspace_api::edit::Motion;
use lightcraft_workspace_runtime::{edit, saved};
use serde_json::json;
use std::sync::Arc;
#[test]
fn a_basic_snapshot_tracks_live_values_before_commit_and_undo_without_copying_a_stable_form() {
    let mut s = Session::with_demo();
    let id = s.active().unwrap();
    let mut cache = edit::BasicCache::default();
    let before = cache.read(&s, id).unwrap();
    let stable = cache.read(&s, id).unwrap();
    assert!(Arc::ptr_eq(&before, &stable));
    let row = |m: &lightcraft_workspace_api::edit::Basic, key: &str| m.effects.iter().find(|r| r.parameter.id == key).unwrap().parameter;
    assert!(!row(&before, "grain.size").enabled);
    let undo = s.undo.len();
    s.execute("develop.beginInteraction", &json!({"label":"Grain"})).unwrap();
    s.execute("develop.set", &json!({"control":"grain.amount","value":35})).unwrap();
    let live = cache.read(&s, id).unwrap();
    assert_ne!(row(&before, "grain.amount").value, row(&live, "grain.amount").value);
    assert!(row(&live, "grain.size").enabled);
    assert_eq!(s.undo.len(), undo);
    s.execute("develop.endInteraction", &json!({})).unwrap();
    assert_eq!(s.undo.len(), undo + 1);
    s.execute("edit.undo", &json!({})).unwrap();
    let restored = cache.read(&s, id).unwrap();
    assert_eq!(row(&restored, "grain.amount"), row(&before, "grain.amount"));
    let next = Session::with_demo();
    assert!(next.catalog.photo(PhotoId(id.0)).is_some());
    assert!(edit::vignette_style(&next, before.photo, 1).is_err());
    assert!(edit::vignette_style(&s, before.photo, 1).is_ok());
}
#[test]
fn numeric_proposals_use_the_registered_steps_and_profile_menu_retains_command_defaults() {
    let mut s = Session::with_demo();
    let spec = lightcraft_engine::develop::controls::find("light.exposure").unwrap();
    assert_eq!(edit::resolve(spec, 0., Motion::Typed(1.23)), edit::resolve(spec, 0., Motion::Position(spec.position(1.23))));
    s.execute("develop.profile", &json!({"id":"lc.vivid","amount":37})).unwrap();
    let id = s.active().unwrap();
    let stamp = saved::stamp(&s, id);
    let r = lightcraft_workspace_api::saved::ProfileRequest {
        stamp,
        operation: lightcraft_workspace_api::saved::ProfileOperation::Choose("lc.neutral".into()),
    };
    let (name, p) = saved::profile_request(&s, &r).unwrap();
    assert!(p.get("amount").is_none());
    let mut direct = Session::with_demo();
    direct.execute("develop.profile", &json!({"id":"lc.vivid","amount":37})).unwrap();
    direct.execute("develop.profile", &json!({"id":"lc.neutral"})).unwrap();
    s.execute(name, &p).unwrap();
    assert_eq!(s.develop_of(id).unwrap().profile, direct.develop_of(direct.active().unwrap()).unwrap().profile);
}
