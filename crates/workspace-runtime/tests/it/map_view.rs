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

#[test]
fn map_search_formats_results_and_go_to_normalizes_coordinates() {
    let coordinate = map_view::parse_search(&json!({
        "coordinates": {"lat": 35.6586, "lon": 139.7454},
        "places": [{"name": "Ignored", "lat": 1.0, "lon": 2.0}]
    }))
    .unwrap();
    assert_eq!(coordinate.len(), 1);
    assert!(!coordinate[0].place && coordinate[0].label == "35.65860, 139.74540");

    let places = map_view::parse_search(&json!({"places": [
        {"name": "Paris", "state": "Ile-de-France", "country": "France", "lat": 48.8566, "lon": 2.3522},
        {"name": "Lyon", "state": "", "country": "France", "lat": 45.764, "lon": 4.836},
        {"name": "Broken", "state": "Nowhere", "country": "Nowhere", "lat": "north", "lon": 2.0}
    ]}))
    .unwrap();
    assert_eq!(places.iter().map(|hit| hit.label.as_str()).collect::<Vec<_>>(), ["Paris, Ile-de-France, France", "Lyon, France"]);
    assert!(places.iter().all(|hit| hit.place));
    assert_eq!(map_view::parse_search(&json!({"places": []})).unwrap_err(), map_view::NO_SEARCH_MATCH);

    let mut s = Session::with_demo();
    let typed = map_view::search(&mut s, "48.8566, 2.3522").unwrap();
    assert_eq!(typed.len(), 1);
    assert!(!typed[0].place && (typed[0].lat - 48.8566).abs() < 1e-4 && (typed[0].lon - 2.3522).abs() < 1e-4);
    assert!(map_view::search(&mut s, "   ").unwrap().is_empty());
    let missing = map_view::search(&mut s, "Paris").unwrap_err();
    assert!(missing.contains("download"), "{missing}");

    let mut current = view();
    let hit = v::SearchHit { label: "Far".into(), lat: 89.0, lon: 190.0, place: false };
    map_view::go_to(&mut current, &hit, 19.0);
    assert!((current.center[0] - 85.051_128_78).abs() < 1e-6);
    assert!((current.center[1] + 170.0).abs() < 1e-9);
    assert_eq!(current.zoom, 15.0);
    map_view::go_to(&mut current, &hit, 0.0);
    assert_eq!(current.zoom, 0.0);
    let place = v::SearchHit { place: true, ..hit };
    map_view::go_to(&mut current, &place, 19.0);
    assert_eq!(current.zoom, 11.0);

    let found = map_view::find(&mut s, "35.6586, 139.7454", &mut current, 19.0).unwrap().expect("typed coordinate hit");
    assert!(!found.place && (current.center[0] - 35.6586).abs() < 1e-4 && (current.center[1] - 139.7454).abs() < 1e-4);
    assert!(map_view::find(&mut s, "", &mut current, 19.0).unwrap().is_none());
    assert!(map_view::find(&mut s, "48.0, 2.0\u{7}", &mut current, 19.0).is_err(), "a control character is refused");
}

#[test]
fn map_view_requests_clip_zoom_wrap_longitude_and_count_photos_across_180() {
    assert!(map_view::parse_set_view(&json!({"lat": 91})).is_err());
    assert!(map_view::parse_set_view(&json!({"lon": "east"})).is_err());
    assert!(map_view::parse_set_view(&json!({"zoom": 99})).is_err());
    assert_eq!(map_view::parse_set_view(&json!({"lat": null, "lon": null, "zoom": null})).unwrap(), v::SetView { lat: None, lon: None, zoom: None });

    let mut current = view();
    let request = map_view::parse_set_view(&json!({"lat": 89.0, "lon": 550.0, "zoom": 22.0})).unwrap();
    map_view::set_view(&mut current, request, 19.0).unwrap();
    assert!(current.center[0] <= 85.052 && (current.center[1] + 170.0).abs() < 1e-9 && current.zoom == 19.0);
    map_view::set_view(&mut current, v::SetView { zoom: Some(5.0), ..Default::default() }, 0.0).unwrap();
    assert_eq!(current.zoom, 0.0);
    assert_eq!(map_view::zoom_step(5.0, 1, 0.0).unwrap(), 0.0);
    assert_eq!(map_view::zoom_step(f64::NAN, -1, 4.0).unwrap(), 1.0);
    assert!(map_view::zoom_step(5.0, 2, 19.0).is_err());

    let base = v::View { center: [0.0, 0.0], zoom: 5.0, size: [800.0, 600.0] };
    let boxed = map_view::zoom_to_box(base, v::Point { x: 300.0, y: 200.0 }, v::Point { x: 500.0, y: 400.0 }, 50.0, 36.0, 19.0);
    assert!(boxed.zoom > base.zoom);
    let tiny = map_view::zoom_to_box(base, v::Point { x: 300.0, y: 200.0 }, v::Point { x: 302.0, y: 202.0 }, 0.0, 0.0, 19.0);
    assert_eq!(tiny, base);

    let mut s = Session::with_demo();
    let all: Vec<u64> = s.visible_cloned().iter().map(|p| p.0).collect();
    assert!(all.len() >= 3);
    s.execute("photo.removeGps", &json!({"ids": all})).unwrap();
    s.execute("photo.setGps", &json!({"ids": [all[0]], "lat": 0.0, "lon": 179.5})).unwrap();
    s.execute("photo.setGps", &json!({"ids": [all[1]], "lat": 0.5, "lon": -179.5})).unwrap();
    s.execute("photo.setGps", &json!({"ids": [all[2]], "lat": 0.0, "lon": 0.0})).unwrap();
    let mut points = Points::default();
    points.refresh(&mut s);
    let boundary = v::View { center: [0.0, 179.0], zoom: 5.0, size: [800.0, 600.0] };
    let counts = map_view::filter_counts(&points, boundary);
    assert_eq!((counts.visible, counts.tagged, counts.untagged, counts.all), (2, 3, all.len() - 3, all.len()));
    let state = map_view::filter_state(&points, Some(boundary), v::Filter::Visible, Some(map_view::area(boundary)));
    assert_eq!(state.counts.visible, 2);
    assert!(state.settled && state.area.is_some());
    let json = map_view::filter_json(&state, Some(2));
    assert_eq!(json["mode"], "visible");
    assert_eq!(json["visible"], 2);
    assert_eq!(json["shown"], 2);
    let mut cache = map_view::Cache::default();
    assert_eq!(cache.counts(&points, boundary), [2, 3, all.len() - 3, all.len()]);
    assert_eq!(cache.counts(&points, boundary), [2, 3, all.len() - 3, all.len()]);
}

fn demo_snapshot(s: &mut Session) -> (Vec<u64>, v::MapSnapshot) {
    let ids: Vec<u64> = s.visible_cloned().iter().take(3).map(|p| p.0).collect();
    let hit = v::SearchHit { label: "Paris, France".into(), lat: 48.8566, lon: 2.3522, place: true };
    let snapshot = v::MapSnapshot {
        shown: true,
        filmstrip: true,
        canvas: Some(lightcraft_workspace_api::geometry::Rect::new(10.0, 20.0, 810.0, 620.0)),
        view: v::View { center: [46.0, 7.0], zoom: 9.5, size: [800.0, 600.0] },
        pins: vec![v::PinSnapshot {
            cluster: 3,
            ids: Arc::from([ids[0], ids[1]]),
            selected: 1,
            at: v::Point { x: 300.0, y: 220.0 },
            position: [46.2, 6.9],
        }],
        cluster_ms: 1.25,
        with_gps: 2,
        without_gps: 1,
        lock_markers: true,
        show_pins: true,
        show_locations: false,
        moving_pin: Some(v::MovingPin { id: ids[0], at: v::Point { x: 310.0, y: 230.0 } }),
        hovered: Some(Arc::from([ids[0], ids[1]])),
        drop: Some(v::DropPreview { count: 2, at: v::Point { x: 420.0, y: 330.0 }, position: [45.5, 6.5] }),
        location_filter: v::LocationFilterState {
            filter: v::Filter::Tagged,
            counts: v::FilterCounts { visible: 1, tagged: 2, untagged: 1, all: 3 },
            center: [46.0, 7.0],
            area: None,
            settled: false,
            count_ms: 0.5,
        },
        active_location: Some(7),
        location_drag: Some(v::LocationDragState { id: 7, handle: v::Handle::Radius, at: v::Point { x: 520.0, y: 260.0 } }),
        search: v::SearchState {
            query: "Paris".into(),
            hits: vec![hit.clone()],
            error: None,
            pin: Some(hit),
            place_names: v::PlaceNamesState { downloading: false, can_download: true },
        },
        search_pin_at: Some(v::Point { x: 610.0, y: 310.0 }),
        hover_photo: Some(ids[1]),
        hover_card: Some(v::HoverCard {
            ids: vec![ids[0], ids[1]],
            index: 1,
            at: v::Point { x: 300.0, y: 220.0 },
            keep: lightcraft_workspace_api::geometry::Rect::new(200.0, 100.0, 400.0, 300.0),
            held: true,
        }),
        strip_hover: Some((ids[0], v::Point { x: 320.0, y: 220.0 })),
    };
    (ids, snapshot)
}

#[test]
fn map_state_reports_the_snapshot_surface() {
    let mut s = Session::with_demo();
    let (ids, snapshot) = demo_snapshot(&mut s);
    let state = map_view::state(&s, &snapshot);
    assert_eq!(state["shown"], true);
    assert_eq!(state["canvas"]["width"], 800.0);
    assert_eq!(state["pins"][0]["ids"], json!([ids[0], ids[1]]));
    assert_eq!(state["pins"][0]["selected"], 1);
    assert_eq!(state["clusterCount"], 1);
    assert_eq!(state["movingPin"]["id"], ids[0]);
    assert_eq!(state["drop"]["count"], 2);
    assert_eq!(state["locationFilter"]["mode"], "tagged");
    assert_eq!(state["locationDrag"]["handle"], "radius");
    assert_eq!(state["search"]["pin"]["x"], 610.0);
    assert_eq!(state["hoverCard"]["index"], 1);
    assert_eq!(state["stripHover"]["id"], ids[0]);
    assert_eq!(state["hoverPhoto"], ids[1]);
}

fn command(s: &Session, library: u64, action: v::IntentAction) -> Result<Vec<map_view::Command>, String> {
    map_view::intent(s, &v::Intent { library, action })
}

#[test]
fn selection_and_placement_intents_map_to_registered_commands() {
    let mut s = Session::with_demo();
    let library = s.library_generation();
    let (ids, snapshot) = demo_snapshot(&mut s);
    let first = command(&s, library, v::IntentAction::Select { ids: Arc::from([ids[0], ids[1]]), add: true }).unwrap();
    assert_eq!(first[0].0, "library.select");
    assert_eq!(first[0].1, json!({"ids": [ids[0], ids[1]], "active": ids[0], "mode": "add"}));

    let detail = command(&s, library, v::IntentAction::OpenDetail { photo: ids[1] }).unwrap();
    assert_eq!(detail.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["library.select", "view.detail"]);
    assert_eq!(detail[0].1["active"], ids[1]);

    let current = snapshot.view;
    let at = v::Point { x: 420.0, y: 330.0 };
    let placed = command(&s, library, v::IntentAction::Place { ids: Arc::from([ids[0]]), view: current, at }).unwrap();
    let [lat, lon] = map_view::coordinate(current, at);
    assert_eq!(placed[0].0, "photo.setGps");
    assert_eq!(placed[0].1["ids"], json!([ids[0]]));
    assert!((placed[0].1["lat"].as_f64().unwrap() - lat).abs() < 1e-12 && (placed[0].1["lon"].as_f64().unwrap() - lon).abs() < 1e-12);

    assert_eq!(command(&s, library, v::IntentAction::RemoveGps { ids: Arc::from([ids[0], ids[1]]) }).unwrap()[0].0, "photo.removeGps");
    let add = command(&s, library, v::IntentAction::AddGps { ids: Some(Arc::from([ids[0]])), lat: 10.0, lon: 20.0 }).unwrap();
    assert_eq!(add[0], ("photo.setGps", json!({"lat": 10.0, "lon": 20.0, "ids": [ids[0]]})));
    let paste = command(&s, library, v::IntentAction::PasteCoordinates { ids: None }).unwrap();
    assert_eq!(paste[0], ("map.pasteCoordinates", json!({})));
    assert_eq!(command(&s, library, v::IntentAction::CopyCoordinates { photo: ids[0] }).unwrap()[0], ("map.copyCoordinates", json!({"id": ids[0]})));
    assert_eq!(
        command(&s, library, v::IntentAction::CreateAlbum { ids: Arc::from([ids[0]]) }).unwrap()[0],
        ("dialog.newAlbum", json!({"includeSelected": true, "ids": [ids[0]]}))
    );
    assert!(command(&s, library, v::IntentAction::Select { ids: Arc::from([]), add: false }).is_err());
    assert!(command(&s, library, v::IntentAction::RemoveGps { ids: Arc::from([]) }).is_err());
}

#[test]
fn view_filter_and_search_intents_map_to_registered_commands() {
    let s = Session::with_demo();
    let library = s.library_generation();
    assert_eq!(command(&s, library, v::IntentAction::FitPhotos).unwrap()[0], ("map.fit", json!({})));
    assert_eq!(
        command(&s, library, v::IntentAction::SetView(v::SetView { lat: Some(45.0), lon: None, zoom: Some(8.0) })).unwrap()[0].0,
        "map.setView"
    );
    assert_eq!(command(&s, library, v::IntentAction::ZoomStep(1)).unwrap()[0].0, "map.zoomIn");
    assert_eq!(command(&s, library, v::IntentAction::ZoomStep(-1)).unwrap()[0].0, "map.zoomOut");
    assert!(command(&s, library, v::IntentAction::ZoomStep(0)).is_err());
    assert_eq!(command(&s, library, v::IntentAction::LocationFilter(v::Filter::Untagged)).unwrap()[0].1["mode"], "untagged");
    assert_eq!(command(&s, library, v::IntentAction::LockMarkers(Some(true))).unwrap()[0].1, json!({"on": true}));
    assert_eq!(command(&s, library, v::IntentAction::ShowPins(None)).unwrap()[0].1, json!({}));
    assert_eq!(command(&s, library, v::IntentAction::Find("Paris".into())).unwrap()[0], ("map.find", json!({"query": "Paris"})));
    assert_eq!(command(&s, library, v::IntentAction::OpenSettings).unwrap()[0], ("app.settings", json!({"tab": "map"})));
    assert_eq!(command(&s, library, v::IntentAction::DownloadPlaceNames).unwrap()[0], ("metadata.downloadPlaceNames", json!({})));
    let go = command(
        &s,
        library,
        v::IntentAction::GoTo { hit: v::SearchHit { label: "Far".into(), lat: 89.0, lon: 190.0, place: false }, max_zoom: 19.0 },
    )
    .unwrap();
    assert_eq!(go[0].0, "map.setView");
    assert!((go[0].1["lat"].as_f64().unwrap() - 85.051_128_78).abs() < 1e-6);
    assert_eq!(go[0].1["lon"], -170.0);
    assert_eq!(go[0].1["zoom"], 15.0);

    let stale = map_view::intent(&s, &v::Intent { library: library + 1, action: v::IntentAction::FitPhotos });
    assert!(stale.unwrap_err().contains("another library"));
    assert!(command(&s, library, v::IntentAction::AddGps { ids: None, lat: 91.0, lon: 0.0 }).is_err());
    assert!(command(&s, library, v::IntentAction::SetView(v::SetView { zoom: Some(99.0), ..Default::default() })).is_err());
    assert!(
        command(
            &s,
            library,
            v::IntentAction::GoTo { hit: v::SearchHit { label: "Bad".into(), lat: 0.0, lon: 0.0, place: false }, max_zoom: f64::NAN }
        )
        .is_err()
    );
}

#[test]
fn lock_markers_and_pin_menu_scope_targets_to_the_current_library_and_selection() {
    let mut s = Session::with_demo();
    let library = s.library_generation();
    let ids: Vec<u64> = s.visible_cloned().iter().take(3).map(|p| p.0).collect();
    s.execute("photo.removeGps", &json!({"ids": ids})).unwrap();
    s.execute("photo.setGps", &json!({"ids": [ids[0]], "lat": 40.0, "lon": -3.0})).unwrap();
    s.execute("library.select", &json!({"ids": ids})).unwrap();

    assert_eq!(map_view::gps_targets(&s, false), None);
    assert_eq!(map_view::gps_targets(&s, true), Some(vec![ids[1], ids[2]]));
    let locked = map_view::pin_menu(&s, library, &v::PinMenuAction::AddGps { lat: 10.5, lon: 20.5 }, true).unwrap();
    assert_eq!(locked.left_alone, 1);
    assert_eq!(locked.commands, [("photo.setGps", json!({"ids": [ids[1], ids[2]], "lat": 10.5, "lon": 20.5}))]);
    let unlocked = map_view::pin_menu(&s, library, &v::PinMenuAction::AddGps { lat: 10.5, lon: 20.5 }, false).unwrap();
    assert_eq!(unlocked.left_alone, 0);
    assert_eq!(unlocked.commands, [("photo.setGps", json!({"lat": 10.5, "lon": 20.5}))]);
    let paste = map_view::pin_menu(&s, library, &v::PinMenuAction::PasteCoordinates, true).unwrap();
    assert_eq!(paste.commands[0], ("map.pasteCoordinates", json!({"ids": [ids[1], ids[2]]})));
    assert_eq!(
        map_view::pin_menu(&s, library, &v::PinMenuAction::CopyCoordinates { photo: ids[0] }, true).unwrap().commands[0],
        ("map.copyCoordinates", json!({"id": ids[0]}))
    );
    assert_eq!(
        map_view::pin_menu(&s, library, &v::PinMenuAction::CreateAlbum { ids: Arc::from([ids[0]]) }, true).unwrap().commands[0],
        ("dialog.newAlbum", json!({"includeSelected": true, "ids": [ids[0]]}))
    );
    assert_eq!(
        map_view::pin_menu(&s, library, &v::PinMenuAction::RemoveGps { ids: Arc::from([ids[0], ids[1]]) }, true).unwrap().commands[0],
        ("photo.removeGps", json!({"ids": [ids[0], ids[1]]}))
    );
    assert!(map_view::pin_menu(&s, library, &v::PinMenuAction::RemoveGps { ids: Arc::from([]) }, true).is_err());

    s.execute("library.select", &json!({"ids": [ids[0]]})).unwrap();
    assert_eq!(
        map_view::pin_menu(&s, library, &v::PinMenuAction::AddGps { lat: 10.5, lon: 20.5 }, true).unwrap_err(),
        map_view::EVERY_SELECTED_PLACED
    );
    assert!(map_view::pin_menu(&s, library + 1, &v::PinMenuAction::PasteCoordinates, false).is_err());
}

#[test]
fn map_filter_count_cache_tracks_untagged_changes_while_placed_photos_stay_the_same() {
    let mut s = Session::with_demo();
    let all: Vec<u64> = s.visible_cloned().iter().map(|photo| photo.0).collect();
    assert!(all.len() >= 3);
    let every: Vec<u64> = s.catalog.photos().map(|photo| photo.id.0).collect();
    s.execute("photo.rate", &json!({"ids": every, "rating": 0})).unwrap();
    s.execute("photo.removeGps", &json!({"ids": all})).unwrap();
    s.execute("photo.setGps", &json!({"ids": [all[0]], "lat": 0.0, "lon": 0.0})).unwrap();
    for id in &all[..3] {
        s.execute("photo.rate", &json!({"ids": [id], "rating": 5})).unwrap();
    }
    s.execute("library.filter", &json!({"rating": 5, "ratingOp": "atLeast"})).unwrap();
    let mut points = Points::default();
    points.refresh(&mut s);
    let mut cache = map_view::Cache::default();
    let current = v::View { center: [0.0, 0.0], zoom: 8.0, size: [800.0, 600.0] };
    assert_eq!(cache.counts(&points, current), [1, 1, 2, 3]);
    s.execute("photo.rate", &json!({"ids": [all[2]], "rating": 1})).unwrap();
    points.refresh(&mut s);
    assert_eq!(cache.counts(&points, current), [1, 1, 1, 2]);
}

#[test]
fn fit_to_photos_keeps_the_positions_between_the_bars_and_respects_the_zoom_cap() {
    let mut s = Session::with_demo();
    let ids: Vec<u64> = s.visible_cloned().iter().take(2).map(|photo| photo.0).collect();
    s.execute("photo.setGps", &json!({"ids": [ids[0]], "lat": 60.0, "lon": 10.0})).unwrap();
    s.execute("photo.setGps", &json!({"ids": [ids[1]], "lat": 40.0, "lon": 10.0})).unwrap();
    let mut points = Points::default();
    points.refresh(&mut s);
    let current = v::View { center: [0.0, 0.0], zoom: 1.0, size: [800.0, 600.0] };
    let fitted = map_view::fit(&points, current, 50.0, 36.0, 19.0).expect("two placed photos");
    assert!(fitted.zoom > current.zoom && fitted.zoom <= v::FIT_MAX_ZOOM);
    let projected = map_view::viewport(fitted);
    for point in &points.points {
        let screen = projected.to_screen(point.pos);
        assert!(screen.y >= 50.0 && screen.y <= 564.0, "{screen:?} is outside the free map area");
    }
    let capped = map_view::fit(&points, current, 0.0, 0.0, 8.0).expect("capped fit");
    assert!(capped.zoom <= 8.0);
    assert!(map_view::fit(&Points::default(), current, 0.0, 0.0, 19.0).is_none());
}
