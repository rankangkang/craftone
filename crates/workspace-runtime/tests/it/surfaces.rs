//! Synthetic libraries, including two with the same photo numbers.
use lightcraft_engine::{
    Session,
    map::{Viewport, mercator::LatLon},
    print::{compose, layout::Style},
};
use lightcraft_workspace_api::{Search, host::Close};
use lightcraft_workspace_runtime::{
    lifecycle,
    photos::{self, Index},
    places::Points,
    printing, slides,
};
use serde_json::json;
use std::sync::Arc;

#[test]
fn the_visible_print_page_matches_the_job_in_selection_order() {
    let mut s = Session::with_demo();
    let mut ids = s.visible_shared().1[..7].to_vec();
    ids.reverse();
    s.execute("library.select", &json!({"ids":ids})).unwrap();
    let mut layout = s.print.layout.clone();
    layout.style = Style::ContactSheet;
    layout.grid.rows = 2;
    layout.grid.columns = 2;
    let all = compose::plan_cells(&layout, &s.selected()).unwrap();
    for (page, cells) in all.iter().enumerate() {
        assert_eq!(printing::grid(&s, &layout, page), cells.iter().map(|(r, p)| (*r, Some(*p))).collect::<Vec<_>>());
    }
    s.selection.ids.clear();
    assert_eq!(printing::first(&s), s.active());
    assert_eq!(printing::count(&s), s.selected().len());
    s.selection.ids = vec![ids[0]; compose::MAX_PHOTOS + 1];
    assert!(compose::plan_cells(&layout, &s.selected()).is_err());
    let empty = printing::grid(&s, &layout, 0);
    assert_eq!(empty.len(), layout.cells_per_page());
    assert!(empty.iter().all(|(_, p)| p.is_none()));
}

#[test]
fn map_selection_invalidates_badges_without_reprojecting_and_switch_invalidates_both() {
    let mut points = Points::default();
    let mut index = Index::default();
    let vp = Viewport::new(LatLon::new(45., 6.).unwrap(), 12., 800., 600.);
    fn library() -> Session {
        let mut s = Session::with_demo();
        let id = s.active().unwrap();
        s.execute("photo.setGps", &json!({"ids":[id],"lat":45.,"lon":6.})).unwrap();
        s.execute("map.location.add", &json!({"name":"Point","lat":45.,"lon":6.,"radius":100.})).unwrap();
        s.execute("library.select", &json!({"ids":[id]})).unwrap();
        s
    }
    let mut s = library();
    points.refresh(&mut s);
    let a = points.project(&vp, true);
    let counts = points.selected(&s, &mut index, 1, &a);
    assert_eq!(counts.iter().sum::<usize>(), 1);
    let rows = points.saved(&s, &mut index, 1);
    assert!(rows.iter().any(|(_, n, selected)| *n == 1 && *selected));
    points.refresh(&mut s);
    assert!(Arc::ptr_eq(&a, &points.project(&vp, true)));
    assert!(Arc::ptr_eq(&counts, &points.selected(&s, &mut index, 1, &a)));
    assert!(Arc::ptr_eq(&rows, &points.saved(&s, &mut index, 1)));
    let other = s.visible_shared().1.iter().copied().find(|p| Some(*p) != s.active()).unwrap();
    s.execute("library.select", &json!({"ids":[other]})).unwrap();
    points.refresh(&mut s);
    assert!(Arc::ptr_eq(&a, &points.project(&vp, true)));
    assert_eq!(points.selected(&s, &mut index, 2, &a).iter().sum::<usize>(), 0);
    assert!(points.saved(&s, &mut index, 2).iter().all(|(_, _, selected)| !*selected));
    let mut next = library();
    points.refresh(&mut next);
    let b = points.project(&vp, true);
    assert!(!Arc::ptr_eq(&a, &b));
    assert_eq!(points.selected(&next, &mut index, 2, &b).iter().sum::<usize>(), 1);
    assert!(points.saved(&next, &mut index, 2).iter().any(|(_, _, selected)| *selected));
}

#[test]
fn stale_header_and_second_window_requests_cannot_target_a_reused_id() {
    let s = Session::with_demo();
    let photo = photos::key(&s, s.active().unwrap());
    let mut next = Session::with_demo();
    assert_eq!(photo.id, next.active().unwrap().0);
    assert!(slides::second(&mut next, photo, [120, 100]).is_none());
    assert!(photos::search(&next, Search { library: photo.library, text: "stale" }).is_err());
    assert!(matches!(lifecycle::check_close(&mut next,true),Close::Tasks(list) if !list.is_empty()));
    assert_eq!(lifecycle::check_close(&mut next, false), Close::Ready);
}

#[test]
fn a_stale_import_review_cannot_create_an_album_in_the_next_library() {
    use lightcraft_workspace_api::files::{ImportReview, Transfer};
    use lightcraft_workspace_runtime::intake::ImportTask;

    let mut source = Session::with_demo();
    let mut next = Session::with_demo();
    let recipe = std::collections::BTreeMap::new();
    let review = || ImportReview {
        library: Some(source.library_generation()),
        transfer: Transfer::Add,
        keywords: " one, , two ",
        recipe: &recipe,
        on_deleted: "",
        album: None,
        new_album: "Review",
        preset: "",
        metadata_preset: "",
        destination: "",
        organize: "",
        folder_template: "",
        rename: "",
        backup: "",
    };
    let queue = vec!["synthetic.png".to_string()];
    let history = next.undo.len();
    assert!(ImportTask::from_review(&mut next, queue.clone(), review()).is_err());
    assert_eq!(next.undo.len(), history);
    let accepted = review();
    let task = ImportTask::from_review(&mut source, queue, accepted).unwrap();
    assert!(task.params["album"].is_u64());
    assert_eq!(task.params["keywords"], json!(["one", "two"]));
}
