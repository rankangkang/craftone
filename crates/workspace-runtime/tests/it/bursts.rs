//! Bursts grouping cache, display state and registered drop command mapping.
use lightcraft_engine::{
    Session,
    catalog::{Analysis, Flag, Op, Photo, PhotoId, Source},
};
use lightcraft_workspace_api::bursts::{Action, Flag as ApiFlag, Hint, LAST, Selection, Target};
use lightcraft_workspace_runtime::bursts;
use serde_json::json;

fn add(s: &mut Session, name: &str, culled: Option<(u32, f32, bool)>) -> PhotoId {
    let id = s.catalog.alloc_photo_id();
    let mut p = Photo::new(id, Source::File { path: format!("/nowhere/{name}") }, name, "JPEG", 300, 200, "2026-05-01T12:00:00");
    p.analysis = culled.map(|(group, sharpness, best)| Analysis { sharpness, group: Some(group), best, ..Default::default() });
    s.catalog.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
    id
}

fn fixture() -> (Session, [PhotoId; 6]) {
    let mut s = Session::new();
    let a = add(&mut s, "a.jpg", Some((1, 80.0, true)));
    let b = add(&mut s, "b.jpg", Some((1, 60.0, false)));
    let c = add(&mut s, "c.jpg", Some((1, 40.0, false)));
    let d = add(&mut s, "d.jpg", Some((2, 70.0, true)));
    let e = add(&mut s, "e.jpg", Some((2, 30.0, false)));
    let f = add(&mut s, "f.jpg", None);
    s.catalog.apply(Op::SetFlag { id: a, flag: Flag::Pick }).unwrap();
    (s, [a, b, c, d, e, f])
}

#[test]
fn bursts_cache_groups_pick_first_and_reuses_until_the_view_changes() {
    let (mut s, [a, b, c, d, e, _f]) = fixture();
    let mut cache = bursts::Cache::default();
    let (shown, all) = cache.read(&mut s);
    assert_eq!(shown.len(), 2);
    let first = shown.iter().find(|(g, _)| *g == 1).expect("burst 1");
    let second = shown.iter().find(|(g, _)| *g == 2).expect("burst 2");
    assert_eq!(first.1, [a.0, b.0, c.0]);
    assert_eq!(second.1, [d.0, e.0]);
    assert_eq!(all.get(&1).map(Vec::as_slice), Some([a.0, b.0, c.0].as_slice()));
    assert_eq!(all.get(&2).map(Vec::as_slice), Some([d.0, e.0].as_slice()));

    let (shown_again, all_again) = cache.read(&mut s);
    assert!(std::sync::Arc::ptr_eq(&shown, &shown_again));
    assert!(std::sync::Arc::ptr_eq(&all, &all_again));

    // Arranging a burst changes the view generation and its pick-first order.
    s.execute("photo.moveToBurst", &json!({"ids":[b.0], "burst":1, "index":0})).unwrap();
    let (moved, moved_all) = cache.read(&mut s);
    assert!(!std::sync::Arc::ptr_eq(&shown, &moved));
    assert!(!std::sync::Arc::ptr_eq(&all, &moved_all));
    assert_eq!(moved.iter().find(|(g, _)| *g == 1).expect("burst 1").1, [b.0, a.0, c.0]);
    assert!(std::sync::Arc::ptr_eq(&moved, &cache.read(&mut s).0));
}

#[test]
fn photo_state_selection_and_drag_reflect_the_session() {
    let (mut s, [a, b, _c, _d, _e, f]) = fixture();
    s.execute("library.select", &json!({"ids":[a.0, b.0], "active": a.0})).unwrap();
    let pa = bursts::photo(&s, a.0).expect("photo a");
    assert_eq!(pa.id, a.0);
    assert_eq!(pa.file_name, "a.jpg");
    assert!(pa.pick);
    assert_eq!(pa.flag, ApiFlag::Pick);
    assert_eq!(pa.selection, Selection::Active);
    assert_eq!(pa.focus, 80);
    let pb = bursts::photo(&s, b.0).expect("photo b");
    assert!(!pb.pick);
    assert_eq!(pb.flag, ApiFlag::None);
    assert_eq!(pb.selection, Selection::Selected);
    assert_eq!(pb.focus, 60);
    assert_eq!(bursts::photo(&s, 99_999), None);

    let drag = bursts::drag(&s, &[a.0, b.0]);
    assert_eq!(drag.ids, [a.0, b.0]);
    assert!(drag.scored);
    assert_eq!(drag.from_group, Some(1));
    let unscored = bursts::drag(&s, &[f.0]);
    assert!(!unscored.scored);
    assert_eq!(unscored.from_group, None);
}

#[test]
fn burst_drop_plans_map_to_move_to_burst_and_refuse_unscored_or_stale_photos() {
    let (mut s, [a, b, c, _d, _e, f]) = fixture();
    let mut cache = bursts::Cache::default();
    let (shown, all) = cache.read(&mut s);

    assert_eq!(bursts::commands(&s, &Action::Select(a.0), &all, &shown).unwrap(), vec![("library.select", json!({"ids":[a.0]}))]);
    assert!(bursts::commands(&s, &Action::Select(99_999), &all, &shown).is_err());
    assert!(bursts::commands(&s, &Action::StartDrag(vec![a.0]), &all, &shown).unwrap().is_empty());
    assert!(bursts::commands(&s, &Action::EndDrag, &all, &shown).unwrap().is_empty());

    // Moving a photo within its burst to the front makes it the pick.
    let plan = bursts::drop_plan(&s, &all, &shown, &[c.0], Target::Burst { group: 1, slot: 0, before: true }).unwrap();
    assert_eq!(plan.hint, Hint::MakePick);
    assert!(!plan.refused);
    assert_eq!(
        bursts::commands(&s, &Action::Drop { ids: vec![c.0], target: Target::Burst { group: 1, slot: 0, before: true } }, &all, &shown).unwrap(),
        vec![("photo.moveToBurst", json!({"ids":[c.0], "burst":1, "index":0}))]
    );

    // A whole burst dropped onto another merges into it, after its photos.
    let plan = bursts::drop_plan(&s, &all, &shown, &[a.0, b.0, c.0], Target::Burst { group: 2, slot: LAST, before: false }).unwrap();
    assert_eq!(plan.hint, Hint::Merge);
    assert_eq!(
        bursts::commands(&s, &Action::Drop { ids: vec![a.0, b.0, c.0], target: Target::Burst { group: 2, slot: LAST, before: false } }, &all, &shown)
            .unwrap(),
        vec![("photo.moveToBurst", json!({"ids":[a.0,b.0,c.0], "burst":2, "index":null}))]
    );

    assert_eq!(
        bursts::commands(&s, &Action::Drop { ids: vec![b.0], target: Target::New }, &all, &shown).unwrap(),
        vec![("photo.moveToBurst", json!({"ids":[b.0], "burst":"new"}))]
    );
    assert_eq!(
        bursts::commands(&s, &Action::Drop { ids: vec![b.0], target: Target::Nowhere }, &all, &shown).unwrap(),
        vec![("photo.moveToBurst", json!({"ids":[b.0], "burst":null}))]
    );

    // A photo Assisted Culling never scored cannot enter a burst.
    let refused = bursts::drop_plan(&s, &all, &shown, &[f.0], Target::New).unwrap();
    assert!(refused.refused);
    assert_eq!(refused.hint, Hint::RunOne);
    let error = bursts::commands(&s, &Action::Drop { ids: vec![f.0], target: Target::New }, &all, &shown).unwrap_err();
    assert!(error.contains("Assisted Culling"), "{error}");

    assert!(bursts::drop_plan(&s, &all, &shown, &[], Target::New).is_err());
    assert!(bursts::drop_plan(&s, &all, &shown, &[99_999], Target::New).is_err());
    assert!(bursts::commands(&s, &Action::Drop { ids: vec![99_999], target: Target::New }, &all, &shown).is_err());
}
