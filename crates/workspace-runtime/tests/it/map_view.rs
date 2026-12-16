//! Geographic projection, immutable sharing and catalog-local drag identities.
use lightcraft_engine::{Session, catalog::PhotoId};
use lightcraft_workspace_api::map as v;
use lightcraft_workspace_runtime::{map_view, photos::Index, places::Points};
use serde_json::json;
use std::sync::Arc;
fn view() -> v::View {
    v::View { center: [46., 7.], zoom: 10., size: [800., 600.] }
}
#[test]
fn map_queries_share_pin_members_while_selection_and_coordinates_invalidate_independently() {
    let mut s = Session::with_demo();
    s.execute("photo.setGps", &json!({"ids":[1,2],"lat":46.,"lon":7.})).unwrap();
    let mut points = Points::default();
    let mut index = Index::default();
    let mut cache = map_view::Cache::default();
    points.refresh(&mut s);
    let a = cache.pins(&s, &mut points, &mut index, 1, view(), true);
    let b = cache.pins(&s, &mut points, &mut index, 1, view(), true);
    assert!(Arc::ptr_eq(&a.rows, &b.rows));
    assert!(Arc::ptr_eq(&a.selected, &b.selected));
    s.execute("library.select", &json!({"ids":[1,2],"active":2})).unwrap();
    points.refresh(&mut s);
    let selected = cache.pins(&s, &mut points, &mut index, 2, view(), true);
    assert!(Arc::ptr_eq(&a.rows, &selected.rows));
    assert!(selected.selected.iter().sum::<usize>() > a.selected.iter().sum::<usize>());
    s.execute("photo.rate", &json!({"ids":[1],"rating":4})).unwrap();
    points.refresh(&mut s);
    let rated = cache.pins(&s, &mut points, &mut index, 2, view(), true);
    assert!(Arc::ptr_eq(&selected.rows, &rated.rows));
    let request = v::Request {
        library: s.library_generation(),
        operation: v::Operation::Place { ids: Arc::from([1]), view: view(), at: v::Point { x: 600., y: 350. } },
    };
    let undo = s.undo.len();
    let (id, p) = map_view::command(&s, &request).unwrap();
    s.execute(id, &p).unwrap();
    points.refresh(&mut s);
    let moved = cache.pins(&s, &mut points, &mut index, 2, view(), true);
    assert!(!Arc::ptr_eq(&rated.rows, &moved.rows));
    assert_eq!(s.undo.len(), undo + 1);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.catalog.photo(PhotoId(1)).unwrap().meta.gps, Some((46., 7.)));
}
#[test]
fn delayed_map_moves_refuse_another_library_even_when_photo_and_location_numbers_are_reused() {
    let mut s = Session::with_demo();
    s.execute("map.location.add", &json!({"name":"Synthetic first","lat":46.,"lon":7.,"radius":100.})).unwrap();
    let c = map_view::circles(&s, view(), Some(1), None);
    let photo = v::Request {
        library: s.library_generation(),
        operation: v::Operation::Place { ids: Arc::from([1]), view: view(), at: v::Point { x: 500., y: 350. } },
    };
    let location = v::Request {
        library: c.library,
        operation: v::Operation::MoveLocation {
            revision: c.revision,
            movement: v::LocationMove { id: 1, handle: v::Handle::Centre, at: v::Point { x: 500., y: 350. } },
            view: view(),
        },
    };
    let mut next = Session::with_demo();
    next.execute("map.location.add", &json!({"name":"Synthetic next","lat":46.,"lon":7.,"radius":100.})).unwrap();
    assert!(next.catalog.photo(PhotoId(1)).is_some());
    assert!(next.map.locations.get(1).is_some());
    let undo = next.undo.len();
    assert!(map_view::command(&next, &photo).is_err());
    assert!(map_view::command(&next, &location).is_err());
    assert_eq!(next.undo.len(), undo);
    let (id, p) = map_view::command(&s, &location).unwrap();
    s.execute(id, &p).unwrap();
    assert!(map_view::command(&s, &location).is_err(), "a second release cannot reuse the old location revision");
}
