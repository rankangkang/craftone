use super::{Session, demo, json};
use lightcraft_catalog::PhotoId;

fn select(s: &mut Session, ids: &[u64]) {
    s.execute("library.select", &json!({"ids": ids, "active": ids[0]})).unwrap();
}

#[test]
fn local_sync_requires_a_link_and_respects_independent_changes() {
    let mut s = demo();
    select(&mut s, &[2]);
    s.execute("mask.add", &json!({"kind":"linear", "name":"same"})).unwrap();
    let original = s.develop_of(PhotoId(2)).unwrap();
    select(&mut s, &[1]);
    s.execute("mask.add", &json!({"kind":"radial", "name":"same"})).unwrap();
    select(&mut s, &[1, 2]);
    s.execute("develop.autoSync", &json!({"on":true})).unwrap();
    let adjust = |s: &mut Session, id, ev: f64| {
        s.execute("mask.adjust", &json!({"id":id,"values":{"exposure":ev}})).unwrap();
    };
    adjust(&mut s, 1u32, 0.5);
    assert_eq!(s.develop_of(PhotoId(2)).unwrap(), original);
    let groups = json!({"groups":["masks"]});
    s.execute("develop.sync", &groups).unwrap();
    let merged = s.develop_of(PhotoId(2)).unwrap();
    assert_eq!(merged.masks.len(), 2);
    assert_eq!(merged.masks[0], original.masks[0]);
    let linked = merged.masks[1].id;
    assert_ne!(linked, merged.masks[0].id);
    let rev = s.catalog.revision;
    s.execute("develop.sync", &groups).unwrap();
    assert_eq!(rev, s.catalog.revision);
    s.begin_interaction("Mask Adjustment").unwrap();
    adjust(&mut s, 1, 1.5);
    s.end_interaction().unwrap();
    assert!(s.develop_of(PhotoId(2)).unwrap().masks[1].adjust.exposure > merged.masks[1].adjust.exposure);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.develop_of(PhotoId(2)).unwrap(), merged);
    select(&mut s, &[2]);
    adjust(&mut s, linked, -1.);
    let edited = s.develop_of(PhotoId(2)).unwrap();
    select(&mut s, &[1, 2]);
    adjust(&mut s, 1, 2.);
    let result = s.execute("develop.sync", &groups).unwrap();
    assert_eq!(result["local"]["conflicts"], 1);
    assert_eq!(s.develop_of(PhotoId(2)).unwrap(), edited);
}

#[test]
fn clearing_is_explicit_and_preview_does_not_write() {
    let mut s = demo();
    select(&mut s, &[2]);
    s.execute("mask.add", &json!({"kind":"brush"})).unwrap();
    s.execute("spot.add", &json!({"points":[[0.5,0.5]]})).unwrap();
    let old = s.develop_of(PhotoId(2)).unwrap();
    select(&mut s, &[1, 2]);
    let mut args = json!({"groups":["spots","masks"]});
    s.execute("develop.sync", &args).unwrap();
    assert_eq!(s.develop_of(PhotoId(2)).unwrap(), old);
    args["localMode"] = json!("replace");
    args["preview"] = json!(true);
    assert_eq!(s.execute("develop.sync", &args).unwrap()["local"]["removed"], 2);
    assert_eq!(s.develop_of(PhotoId(2)).unwrap(), old);
    args["preview"] = json!(false);
    s.execute("develop.sync", &args).unwrap();
    let empty = s.develop_of(PhotoId(2)).unwrap();
    assert!(empty.spots.is_empty() && empty.masks.is_empty());
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.develop_of(PhotoId(2)).unwrap(), old);
}

#[test]
fn paste_chooses_auto_sources_on_the_recipient_and_keeps_manual_pins() {
    let mut s = demo();
    let target = PhotoId(2);
    let auto = json!({"points":[[0.5,0.5]]});
    select(&mut s, &[2]);
    s.execute("spot.add", &auto).unwrap();
    let expected = s.develop_of(target).unwrap().spots[0].source_offset;
    select(&mut s, &[1]);
    s.execute("spot.add", &auto).unwrap();
    s.execute("spot.add", &json!({"points":[[0.4,0.4]],"source":[0.125,0.125]})).unwrap();
    let source = s.develop_of(PhotoId(1)).unwrap();
    assert_ne!(source.spots[0].source_offset, expected);
    s.execute("develop.copy", &json!({"groups":["spots"]})).unwrap();
    select(&mut s, &[2]);
    s.execute("develop.paste", &json!({})).unwrap();
    let d = s.develop_of(target).unwrap();
    assert_eq!(d.spots.len(), 3);
    assert_eq!(d.spots[1].source_offset, expected);
    assert_eq!(d.spots[2].source_offset, source.spots[1].source_offset);
    s.execute("develop.pastePrevious", &json!({"groups":["spots"]})).unwrap();
    assert_eq!(s.develop_of(target).unwrap(), d);
}

#[test]
fn foreign_ai_subtraction_cannot_be_dropped_or_wipe_the_target() {
    let mut s = demo();
    select(&mut s, &[2]);
    s.execute("mask.add", &json!({"kind":"linear"})).unwrap();
    let old = s.develop_of(PhotoId(2)).unwrap();
    select(&mut s, &[1]);
    s.execute("mask.add", &json!({"kind":"radial"})).unwrap();
    let seg = lightcraft_develop::SegMask::from_logits(2, &[1., -1., 1., -1.]);
    s.execute("mask.addComponent", &json!({"op":"subtract","kind":"prompt","text":"sky","seg":seg})).unwrap();
    select(&mut s, &[1, 2]);
    for mode in ["merge", "replace"] {
        let result = s.execute("develop.sync", &json!({"groups":["masks"],"localMode":mode})).unwrap();
        assert_eq!(result["local"]["skipped"], 1);
        assert_eq!(s.develop_of(PhotoId(2)).unwrap(), old);
    }
}

#[test]
fn repeated_sync_survives_a_recipe_round_trip_and_duplicate_is_independent() {
    let mut s = demo();
    select(&mut s, &[1]);
    s.execute("mask.add", &json!({"kind":"linear"})).unwrap();
    assert!(s.execute("mask.adjust", &json!({"values":{"zone_gains":[1,2]}})).is_err());
    select(&mut s, &[1, 2]);
    let groups = json!({"groups":["masks"]});
    s.execute("develop.sync", &groups).unwrap();
    let d = s.develop_of(PhotoId(2)).unwrap();
    let json = serde_json::to_string(&*d).unwrap();
    let mut restored: lightcraft_develop::DevelopSettings = serde_json::from_str(&json).unwrap();
    s.set_develop(PhotoId(2), restored.clone(), "Round trip").unwrap();
    restored.masks[0].sync = None;
    assert_eq!(restored.hash64(), d.hash64());
    s.execute("mask.duplicate", &json!({"id":1})).unwrap();
    s.execute("develop.sync", &groups).unwrap();
    let copies = s.develop_of(PhotoId(2)).unwrap();
    assert_eq!(copies.masks.len(), 2);
    assert_ne!(copies.masks[0].sync, copies.masks[1].sync);
}

#[test]
fn auto_sync_warns_once_and_manual_preview_identifies_the_conflicting_photo() {
    let mut s = demo();
    select(&mut s, &[1]);
    s.execute("mask.add", &json!({"kind":"linear"})).unwrap();
    select(&mut s, &[1, 2]);
    let groups = json!({"groups":["masks"]});
    s.execute("develop.sync", &groups).unwrap();
    select(&mut s, &[2]);
    s.execute("mask.adjust", &json!({"id":1,"values":{"exposure":-0.7}})).unwrap();
    let edited = s.develop_of(PhotoId(2)).unwrap();
    select(&mut s, &[1, 2, 3]);
    s.execute("develop.autoSync", &json!({"on":true})).unwrap();
    let r = s.execute("mask.adjust", &json!({"id":1,"values":{"exposure":1.2}})).unwrap();
    assert_eq!(r["autoLocal"]["conflicts"], 1);
    assert_eq!(r["autoLocal"]["unlinked"], 1);
    assert_eq!(edited, s.develop_of(PhotoId(2)).unwrap());
    assert!(s.develop_of(PhotoId(3)).unwrap().masks.is_empty());
    let preview = s.execute("develop.sync", &json!({"groups":["masks"],"preview":true})).unwrap();
    assert!(preview.get("autoLocal").is_none());
    let rows = preview["local"]["photos"].as_array().unwrap();
    assert!(rows.iter().any(|r| r["photo"] == 2 && r["masks"]["conflicts"] == 1));
    assert!(rows.iter().any(|r| r["photo"] == 3 && r["masks"]["added"] == 1));
    assert_eq!(s.execute("develop.sync", &groups).unwrap()["local"], preview["local"]);
}

#[test]
fn transfer_cancel_or_version_conflict_writes_nothing_to_any_target() {
    use crate::{activity::Cancel, cmd::prepare_transfer};
    use std::sync::{Arc, atomic::AtomicBool};
    let mut s = demo();
    select(&mut s, &[1]);
    s.execute("mask.add", &json!({"kind":"linear"})).unwrap();
    s.execute("spot.add", &json!({"points":[[0.5,0.5]]})).unwrap();
    select(&mut s, &[1, 2, 3]);
    let p = json!({"groups":["spots","masks"]});
    let original = s.develop_of(PhotoId(3)).unwrap();
    let count = s.commits();
    let plan = prepare_transfer(&mut s, "develop.sync", &p).unwrap();
    let task = s.activity.start("transfer", "test", Cancel::Flag(Arc::new(AtomicBool::new(true))));
    assert!(plan.run(Some(&task.handle())).is_err());
    assert_eq!(s.commits(), count);
    let done = prepare_transfer(&mut s, "develop.sync", &p).unwrap().run(None).unwrap();
    select(&mut s, &[2]);
    s.execute("mask.add", &json!({"kind":"brush"})).unwrap();
    let changed = s.develop_of(PhotoId(2)).unwrap();
    assert!(done.apply(&mut s).is_err());
    assert_eq!(s.develop_of(PhotoId(2)).unwrap(), changed);
    assert_eq!(s.develop_of(PhotoId(3)).unwrap(), original);
    select(&mut s, &[1, 2, 3]);
    let done = prepare_transfer(&mut s, "develop.sync", &p).unwrap().run(None).unwrap();
    let r = s.execute_fn("develop.sync", |s| done.apply(s)).unwrap();
    assert_eq!(r["changed"], 2);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.develop_of(PhotoId(2)).unwrap(), changed);
    assert_eq!(s.develop_of(PhotoId(3)).unwrap(), original);
}

#[test]
fn recopy_invalidates_a_prepared_paste_even_when_only_the_clipboard_changed() {
    let mut s = demo();
    select(&mut s, &[1]);
    s.execute("mask.add", &json!({"kind":"linear"})).unwrap();
    s.execute("develop.copy", &json!({"groups":["masks"]})).unwrap();
    select(&mut s, &[2]);
    let done = crate::cmd::prepare_transfer(&mut s, "develop.paste", &json!({})).unwrap().run(None).unwrap();
    s.execute("develop.copy", &json!({"groups":["masks"]})).unwrap();
    assert!(done.apply(&mut s).is_err());
    assert!(s.develop_of(PhotoId(2)).unwrap().masks.is_empty());
}

#[test]
fn saved_grids_follow_a_virtual_copy_but_not_an_incompatible_decode() {
    let mut s = demo();
    let mut source = s.catalog.photo(PhotoId(1)).unwrap().as_ref().clone();
    // Same content and size. Only the availability of sensor pixels differs.
    source.id = PhotoId(301);
    source.preview_only = Some("synthetic preview".into());
    s.catalog.apply(lightcraft_catalog::Op::AddPhoto { photo: Box::new(source) }).unwrap();
    select(&mut s, &[1]);
    let copy = s.execute("photo.virtualCopy", &json!({})).unwrap()["ids"][0].as_u64().unwrap();
    select(&mut s, &[1]);
    let seg = lightcraft_develop::SegMask::from_logits(2, &[8., -8., 8., -8.]);
    s.execute("mask.add", &json!({"kind":"people","seg":seg})).unwrap();
    select(&mut s, &[1, copy, 301]);
    let r = s.execute("develop.sync", &json!({"groups":["masks"]})).unwrap();
    assert_eq!(r["local"]["incompatible"], 1);
    assert_eq!(r["changed"], 1);
    assert!(s.develop_of(PhotoId(301)).unwrap().masks.is_empty());
    let target = s.develop_of(PhotoId(copy)).unwrap();
    assert_eq!(target.masks[0].components, s.develop_of(PhotoId(1)).unwrap().masks[0].components);
    assert!(r["local"]["photos"].as_array().unwrap().iter().any(|p| p["photo"] == 301 && p["masks"]["incompatible"] == 1));
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.develop_of(PhotoId(copy)).unwrap().masks.is_empty());
}

#[test]
fn a_preset_cannot_carry_a_frozen_subtraction_onto_an_unrelated_photo() {
    use lightcraft_develop::{Preset, SettingsGroup};
    let mut s = demo();
    select(&mut s, &[1]);
    s.execute("mask.add", &json!({"kind":"linear"})).unwrap();
    let seg = lightcraft_develop::SegMask::from_logits(2, &[8., -8., 8., -8.]);
    s.execute("mask.addComponent", &json!({"kind":"people","op":"subtract","seg":seg})).unwrap();
    assert!(s.execute("preset.create", &json!({"name":"Foreign","groups":["masks"]})).is_err());
    let source = s.develop_of(PhotoId(1)).unwrap();
    let preset = Preset::from_settings("synthetic", "Synthetic", "Tests", &source, &[SettingsGroup::Masks]);
    select(&mut s, &[2]);
    let before = s.develop_of(PhotoId(2)).unwrap();
    assert!(preset.apply(&before, 1.).masks.is_empty());
    s.presets.push(preset);
    assert!(s.execute("preset.apply", &json!({"id":"synthetic"})).is_err());
    assert_eq!(s.develop_of(PhotoId(2)).unwrap(), before);
}

#[test]
fn a_manual_repair_cannot_read_off_the_photo_at_the_far_end_of_the_stroke() {
    let mut s = demo();
    select(&mut s, &[2]);
    s.execute("spot.add", &json!({"points":[[0.3,0.3]],"source":[0.1,0.1]})).unwrap();
    let before = s.develop_of(PhotoId(2)).unwrap();
    select(&mut s, &[1]);
    s.execute("spot.add", &json!({"points":[[0.5,0.5],[0.93,0.5]],"source":[0.15,0.]})).unwrap();
    select(&mut s, &[1, 2]);
    for mode in ["merge", "replace"] {
        let r = s.execute("develop.sync", &json!({"groups":["spots"],"localMode":mode})).unwrap();
        assert_eq!(r["local"]["photos"][0]["spots"]["outside"], 1);
        assert_eq!(r["changed"], 0);
        assert_eq!(s.develop_of(PhotoId(2)).unwrap(), before);
    }
}
