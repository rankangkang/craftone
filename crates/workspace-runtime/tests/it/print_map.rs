use lightcraft_engine::{
    Session,
    map::{Viewport, mercator::LatLon},
};
use lightcraft_workspace_api::{PhotoRef, map as m, printing as p};
use lightcraft_workspace_runtime::{locations, photos::Index, places::Points, print_view as print, tracks};
use serde_json::json;
use std::sync::Arc;
fn submit(s: &mut Session, c: &mut print::Cache, key: p::Key, operation: p::Operation) -> p::ResultInfo {
    let (id, p) = print::command(s, c, &p::Request { key, operation }).unwrap();
    let replace = print::replaces_document(id, &p);
    let result = s.execute(id, &p).unwrap();
    c.changed(replace);
    print::result(&result)
}
#[test]
fn print_requests_keep_engine_layout_photo_ownership_and_reject_replaced_documents() {
    let mut s = Session::with_demo();
    let mut c = print::Cache::default();
    let key = print::view(&s, &mut c, 0).key;
    submit(&mut s, &mut c, key, p::Operation::Change(p::Change::Style(p::Style::CustomPackage)));
    let key = print::view(&s, &mut c, 0).key;
    let id = submit(&mut s, &mut c, key, p::Operation::AddCell { width: 3., height: 2. }).cell.unwrap();
    let photo = PhotoRef { library: key.library, id: s.active().unwrap().0 };
    submit(&mut s, &mut c, key, p::Operation::Photo { id, photo: Some(photo) });
    submit(&mut s, &mut c, key, p::Operation::Move { id, x: 0.6, y: 0.7, snap: None });
    submit(&mut s, &mut c, key, p::Operation::Resize { id, width: 2., height: 1.5, snap: None });
    let model = print::view(&s, &mut c, 0);
    let cell = model.layout.cell(id).unwrap();
    assert_eq!(cell.photo, Some(photo));
    assert!(cell.rect.x > 0.5 && cell.rect.w < 3.);
    let q = p::ImageQuery { key, photo: Some(photo), size: [200., 100.] };
    assert!(print::image(&s, &mut c, &q).is_some());
    let mut other = Session::with_demo();
    assert!(print::command(&other, &mut c, &p::Request { key, operation: p::Operation::Delete(id) }).is_err());
    assert!(print::image(&other, &mut c, &q).is_none());
    assert!(other.print.layout.cells.is_empty());
    let key = print::view(&s, &mut c, 0).key;
    submit(&mut s, &mut c, key, p::Operation::Clear);
    assert!(print::command(&s, &mut c, &p::Request { key, operation: p::Operation::Delete(id) }).is_err());
    assert!(print::image(&s, &mut c, &q).is_none());
    assert!(s.print.layout.cells.is_empty());
    let fresh = print::view(&other, &mut c, 0).key;
    submit(&mut other, &mut c, fresh, p::Operation::Change(p::Change::Flag(p::Flag::CropMarks, true)));
    assert!(other.print.page.crop_marks);
}
const GPX: &str = r#"<gpx><trk><name>Synthetic</name><trkseg><trkpt lat="46" lon="7"><time>2026-05-01T10:00:00Z</time></trkpt><trkpt lat="46.1" lon="7.1"><time>2026-05-01T10:02:00Z</time></trkpt></trkseg></trk></gpx>"#;
#[test]
fn track_projection_is_shared_and_scoped_requests_cannot_retarget_a_new_track() {
    let mut s = Session::with_demo();
    s.execute("map.trackLog", &json!({"gpx":GPX})).unwrap();
    let mut c = tracks::Cache::default();
    let vp = Viewport::new(LatLon::new(46., 7.).unwrap(), 10., 800., 600.);
    let a = tracks::drawing(&s, &mut c, 1, &vp);
    let b = tracks::drawing(&s, &mut c, 1, &vp);
    assert!(Arc::ptr_eq(&a.lines, &b.lines));
    assert!(a.lines.iter().any(|l| !l.lines.is_empty()));
    let menu = tracks::menu(&s, &mut c, 1);
    assert!(Arc::ptr_eq(&menu, &tracks::menu(&s, &mut c, 1)));
    let next = tracks::drawing(&s, &mut c, 2, &vp);
    assert!(Arc::ptr_eq(&a.lines, &next.lines), "selection does not reproject tracks");
    let fit = tracks::fit(&s, 800., 600., 16.).unwrap();
    assert!((46. ..46.1).contains(&fit[0]));
    let r = m::TrackRequest { key: menu.key, action: m::TrackAction::Clear };
    s.execute("map.trackLog", &json!({"gpx":GPX})).unwrap();
    assert!(tracks::command(&s, &mut c, r).is_err());
    assert!(s.map.track.is_some());
    let other = Session::with_demo();
    assert!(tracks::command(&other, &mut c, r).is_err());
}
#[test]
fn saved_location_operations_share_membership_and_refuse_reused_ids() {
    let mut s = Session::with_demo();
    let id = s.active().unwrap();
    s.execute("photo.setGps", &json!({"ids":[id],"lat":46.,"lon":7.})).unwrap();
    s.execute("map.location.add", &json!({"name":"Synthetic","lat":46.,"lon":7.,"radius":100.})).unwrap();
    let mut points = Points::default();
    points.refresh(&mut s);
    let mut index = Index::default();
    let mut c = locations::Cache::default();
    let counts = points.saved(&s, &mut index, 1);
    let view = c.view(&s, counts.clone());
    assert!(Arc::ptr_eq(&view, &c.view(&s, counts)));
    let location = &view.rows[0];
    assert!(location.count > 0);
    let mut request = m::LocationRequest { library: view.library, revision: view.revision, id: location.id, action: m::LocationAction::Select(true) };
    let locations::Outcome::Command(command, params) = locations::operation(&mut s, &request).unwrap() else { panic!("selection command") };
    s.execute(command, &params).unwrap();
    assert!(s.selection.ids.contains(&id));
    request.action = m::LocationAction::Rename("Renamed".into());
    let locations::Outcome::Command(command, params) = locations::operation(&mut s, &request).unwrap() else { panic!("rename command") };
    s.execute(command, &params).unwrap();
    assert_eq!(s.map.locations.get(location.id).unwrap().name, "Renamed");
    assert!(locations::operation(&mut s, &request).is_err(), "old location revision cannot write");
    let mut other = Session::with_demo();
    assert!(locations::operation(&mut other, &request).is_err());
}

/// A folder's count is the union of its locations' photos in view, and its checkbox is ticked only
/// when every photo in it, at any depth, is selected.
#[test]
fn folder_membership_covers_nested_locations_and_selection() {
    let mut s = Session::with_demo();
    let ids = s.visible_cloned();
    let europe = s.execute("map.folder.add", &json!({"name": "Europe"})).unwrap()["id"].as_u64().unwrap();
    let france = s.execute("map.folder.add", &json!({"name": "France", "parent": europe})).unwrap()["id"].as_u64().unwrap();
    s.execute("map.location.add", &json!({"name":"Paris", "lat":48.857, "lon":2.33, "radius":3000, "folder":france})).unwrap();
    s.execute("map.location.add", &json!({"name":"London", "lat":51.505, "lon":-0.1, "radius":5000, "folder":europe})).unwrap();
    for (i, id) in ids[..5].iter().enumerate() {
        let (lat, lon) = if i < 3 { (48.857, 2.33) } else { (51.505, -0.1) };
        s.execute("photo.setGps", &json!({"ids": [id], "lat": lat, "lon": lon})).unwrap();
    }
    let mut points = Points::default();
    points.refresh(&mut s);
    let mut index = Index::default();
    let mut cache = locations::Cache::default();
    let counts = points.saved(&s, &mut index, 1);
    let view = cache.view_with_inside(&s, counts, points.inside.as_ref());
    let folder = |view: &m::Locations| view.folders.iter().find(|f| f.id == europe).map(|f| (f.count, f.all_selected));
    assert_eq!(folder(&view), Some((5, false)), "all five photos in Europe, none selected yet");
    s.execute("library.select", &json!({"ids": ids[..5]})).unwrap();
    let counts = points.saved(&s, &mut index, 2);
    let view = cache.view_with_inside(&s, counts, points.inside.as_ref());
    assert_eq!(folder(&view), Some((5, true)), "every photo in the nested folder is selected");
    s.execute("library.select", &json!({"ids": ids[..4]})).unwrap();
    let counts = points.saved(&s, &mut index, 3);
    let view = cache.view_with_inside(&s, counts, points.inside.as_ref());
    assert_eq!(folder(&view), Some((5, false)), "one photo unselected unticks the folder");
}

#[test]
fn opening_another_real_library_keeps_the_print_layout_but_not_its_photo_bindings() {
    use lightcraft_engine::{catalog::MemStore, library::LibraryStores};
    let mut s = Session::new();
    let memory =
        |name: &str| LibraryStores { dir: name.into(), catalog: Box::new(MemStore::new()), files: Box::new(MemStore::new()), on_disk: false };
    s.open_library_in(memory("print-first"), true).unwrap();
    let mut cache = print::Cache::default();
    let key = print::view(&s, &mut cache, 0).key;
    submit(&mut s, &mut cache, key, p::Operation::Change(p::Change::Style(p::Style::CustomPackage)));
    let key = print::view(&s, &mut cache, 0).key;
    let id = submit(&mut s, &mut cache, key, p::Operation::AddCell { width: 3., height: 2. }).cell.unwrap();
    let photo = s.visible_shared().1[1];
    submit(&mut s, &mut cache, key, p::Operation::Photo { id, photo: Some(PhotoRef { library: key.library, id: photo.0 }) });
    let before = s.print.clone();
    assert!(before.layout.cells.iter().any(|cell| cell.photo == Some(photo.0)));
    let old_query = p::ImageQuery { key, photo: Some(PhotoRef { library: key.library, id: photo.0 }), size: [200., 100.] };
    s.open_library_in(memory("print-second"), true).unwrap();
    assert!(s.catalog.photo(photo).is_some(), "the new library really reuses the old numeric ID");
    assert_ne!(s.library_generation(), key.library);
    assert!(s.print.layout.cells.iter().all(|cell| cell.photo.is_none()), "old assignments must not silently target a new photo");
    let mut expected = before;
    for cell in &mut expected.layout.cells {
        cell.photo = None;
    }
    assert_eq!(s.print, expected, "page layout and print preferences are retained");
    assert!(print::image(&s, &mut cache, &old_query).is_none());
    assert!(print::command(&s, &mut cache, &p::Request { key, operation: p::Operation::Photo { id, photo: None } }).is_err());
}
