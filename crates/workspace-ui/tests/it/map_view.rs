//! Map navigation, viewport adaptation and accessible controls without a real engine.
use super::import_forms::setup;
use egui::{Event, Key, Modifiers, MouseWheelSource, PointerButton, Pos2, Rect, TextureId, TouchPhase, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::map as v;
use lightcraft_workspace_ui::{labels::Labels, map, registry};
use std::sync::Arc;

fn pointer<S>(h: &mut Harness<'_, S>, at: Pos2, button: PointerButton, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

fn click_at<S>(h: &mut Harness<'_, S>, at: Pos2, button: PointerButton) {
    pointer(h, at, button, true);
    pointer(h, at, button, false);
    h.run_steps(1);
}

fn drag<S>(h: &mut Harness<'_, S>, from: Pos2, to: Pos2) {
    pointer(h, from, PointerButton::Primary, true);
    for i in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
        h.run_steps(1);
    }
    pointer(h, to, PointerButton::Primary, false);
    h.run_steps(1);
}

fn rect_of(rects: &[(String, Rect)], id: &str) -> Rect {
    rects.iter().find(|(name, _)| name == id).map_or_else(|| panic!("missing registered rect {id}"), |(_, rect)| *rect)
}
#[test]
fn narrow_map_controls_stay_inside_the_canvas_without_overlapping_each_other() {
    for width in [240., 450., 640., 1100.] {
        let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(width, 600.)).build_ui_state(
            |ui, rects: &mut Vec<(String, Rect)>| {
                let _ = registry::take_registries(ui.ctx());
                let canvas = Rect::from_min_size(pos2(0., 0.), vec2(width, 600.));
                let labels = Labels::default();
                map::filter_bar(ui, canvas, &v::FilterBar { filter: v::Filter::None, counts: [85000; 4], center: [45.57, -73.2] }, &labels);
                let model = v::Controls {
                    library: 1,
                    current: "osm".into(),
                    sources: vec![v::Source { id: "osm".into(), label: "OpenStreetMap".into() }],
                    max_zoom: 19.,
                    min_zoom: 1.,
                    credit: "Synthetic tile attribution".into(),
                    track: Default::default(),
                    can_load: true,
                };
                map::toolbar(ui, canvas, &model, &mut v::BarState { zoom: 12., show_pins: true, locked: false, toolbar_hidden: Vec::new() }, &labels);
                *rects = registry::take_registries(ui.ctx()).0;
            },
            Vec::new(),
        );
        h.run_steps(3);
        let controls: Vec<_> = h
            .state()
            .iter()
            .filter(|(id, _)| {
                id.starts_with("map:filter:")
                    || matches!(id.as_str(), "dropdown:map:style" | "map:tracklog" | "map:fit" | "map:hidePins" | "map:lockMarkers")
            })
            .collect();
        let canvas = Rect::from_min_size(pos2(0., 0.), vec2(width, 600.));
        for (i, (id, r)) in controls.iter().enumerate() {
            assert!(canvas.contains_rect(*r), "{width}: {id} outside canvas: {r:?}");
            for (other, rect) in controls.iter().skip(i + 1) {
                assert!(!r.shrink(0.5).intersects(*rect), "{width}: {id} overlaps {other}")
            }
        }
    }
}

/// Pin arrows own focus; the same key must never also navigate the application's photo list.
#[test]
fn map_pin_keys_move_real_focus_and_activate_only_the_focused_pin() {
    use lightcraft_workspace_ui::{map_view as view, places};
    use std::sync::Arc;
    #[derive(Default)]
    struct State {
        gestures: view::Gestures,
        clicks: Vec<Arc<[u64]>>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(640., 480.)).build_ui_state(
        |ui, s: &mut State| {
            let model = v::Pins {
                library: 42,
                rows: Arc::from([
                    v::Pin { ids: Arc::from([1]), center: v::Point { x: 140., y: 220. }, position: [0., 0.] },
                    v::Pin { ids: Arc::from([2]), center: v::Point { x: 320., y: 220. }, position: [0., 1.] },
                ]),
                selected: Arc::from([0, 0]),
                with_gps: 2,
                without_gps: 0,
                cluster_ms: 0.,
            };
            let circles = v::Circles { library: 42, revision: 1, rows: vec![] };
            let current = v::View { center: [0., 0.], zoom: 10., size: [640., 480.] };
            let canvas = view::canvas(ui, Rect::from_min_size(pos2(0., 0.), vec2(640., 480.)), false);
            let _ = view::navigate(
                ui,
                &canvas,
                view::NavigationModel {
                    pins: &model,
                    circles: &circles,
                    view: current,
                    max_zoom: 19.,
                    locked: false,
                    carrying: false,
                    blocked: None,
                    wheel_over: false,
                },
                &mut s.gestures,
            );
            let out = view::pins(
                ui,
                ui.painter(),
                &model,
                &canvas,
                view::PinOptions { busy: false, moving: None, locked: false, zoom: 10., blocked: None },
                &Labels::default(),
            );
            if let Some((ids, _)) = out.clicked {
                s.clicks.push(ids)
            }
        },
        State::default(),
    );
    h.ctx.memory_mut(|m| m.request_focus(places::pin_focus_id(1)));
    h.run_steps(2);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(places::pin_focus_id(2)));
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().clicks.len(), 1);
    assert_eq!(h.state().clicks[0].as_ref(), [2]);
}

#[test]
fn saved_location_keyboard_movement_is_one_scoped_request() {
    use egui_kittest::kittest::Queryable;
    use lightcraft_workspace_ui::map_view as view;
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(640., 480.)).build_ui_state(
        |ui, actions: &mut Vec<v::Request>| {
            let rect = Rect::from_min_size(pos2(0., 0.), vec2(640., 480.));
            let model = v::Circles {
                library: 42,
                revision: 7,
                rows: vec![v::Circle {
                    id: 1,
                    name: "Synthetic".into(),
                    private: false,
                    center: v::Point { x: 300., y: 220. },
                    radius: 50.,
                    position: [0., 0.],
                    radius_m: 100.,
                    active: true,
                }],
            };
            let out = view::circles(
                ui,
                ui.painter(),
                rect,
                &model,
                view::CircleOptions { locked: false, view: v::View { center: [0., 0.], zoom: 10., size: [640., 480.] } },
                &Labels::default(),
            );
            actions.extend(out.operation);
        },
        Vec::new(),
    );
    h.get_by_label("Synthetic: Resize saved location").focus();
    h.run_steps(2);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(h.state().len(), 1);
    let r = &h.state()[0];
    assert_eq!(r.library, 42);
    let v::Operation::MoveLocation { revision, movement, .. } = &r.operation else { panic!("location move") };
    assert_eq!(*revision, 7);
    assert_eq!(movement.handle, v::Handle::Radius);
    assert!(movement.at.x > 350.);
}

#[test]
fn map_search_field_emits_typed_intents_and_offline_download_controls() {
    use lightcraft_workspace_ui::{map_view as view, text_field};
    #[derive(Default)]
    struct State {
        search: v::SearchState,
        intents: Vec<v::SearchIntent>,
        rects: Vec<(String, Rect)>,
    }
    let paris = v::SearchHit { label: "Paris, France".into(), lat: 48.8566, lon: 2.3522, place: true };
    let lyon = v::SearchHit { label: "Lyon, France".into(), lat: 45.764, lon: 4.836, place: true };
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(800., 480.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let canvas = Rect::from_min_size(pos2(0., 0.), vec2(800., 480.));
            s.intents.extend(view::search_field(ui, canvas, 0., false, &mut s.search, &Labels::default()));
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        State::default(),
    );
    h.run_steps(2);
    text_field::focus(&h.ctx, "map:search");
    h.run_steps(2);
    assert!(text_field::focused(&h.ctx, "map:search"));
    h.event(Event::Text("Paris".into()));
    h.run_steps(2);
    assert_eq!(h.state().search.query, "Paris");
    assert!(h.state().intents.iter().any(|intent| intent == &v::SearchIntent::QueryChanged("Paris".into())));

    h.state_mut().intents.clear();
    h.state_mut().search.hits = vec![paris.clone(), lyon.clone()];
    h.run_steps(2);
    assert!(h.state().rects.iter().any(|(id, _)| id == "map:search:hit:0"));
    let lyon_at = rect_of(&h.state().rects, "map:search:hit:1").center();
    click_at(&mut h, lyon_at, PointerButton::Primary);
    assert!(h.state().intents.contains(&v::SearchIntent::Choose(lyon.clone())));

    h.state_mut().intents.clear();
    h.state_mut().search.hits.clear();
    h.state_mut().search.error = None;
    text_field::focus(&h.ctx, "map:search");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().intents.contains(&v::SearchIntent::Submit("Paris".into())));

    h.state_mut().intents.clear();
    h.state_mut().search.hits = vec![paris.clone(), lyon.clone()];
    text_field::focus(&h.ctx, "map:search");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().intents.contains(&v::SearchIntent::Choose(paris.clone())));

    h.state_mut().intents.clear();
    h.state_mut().search.pin = Some(paris.clone());
    text_field::focus(&h.ctx, "map:search");
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().search.is_open() && h.state().search.pin.is_none() && h.state().search.query.is_empty());
    assert!(h.state().intents.contains(&v::SearchIntent::Clear));

    h.state_mut().intents.clear();
    h.state_mut().search = v::SearchState {
        query: "Paris".into(),
        error: Some("map.search: download the place names first".into()),
        place_names: v::PlaceNamesState { downloading: false, can_download: true },
        ..Default::default()
    };
    h.run_steps(2);
    h.get_by_label("Search by name needs the place names (coordinates work without them).");
    let download = rect_of(&h.state().rects, "map:search:download").center();
    click_at(&mut h, download, PointerButton::Primary);
    assert!(h.state().intents.contains(&v::SearchIntent::DownloadPlaceNames));

    h.state_mut().intents.clear();
    h.state_mut().search.place_names.can_download = false;
    h.run_steps(2);
    assert!(!h.state().rects.iter().any(|(id, _)| id == "map:search:download"), "the web build cannot download place names");
    assert!(!h.state().intents.contains(&v::SearchIntent::DownloadPlaceNames));

    h.state_mut().intents.clear();
    h.state_mut().search = v::SearchState { query: "Paris".into(), hits: vec![paris.clone()], ..Default::default() };
    h.run_steps(2);
    text_field::focus(&h.ctx, "map:search");
    h.run_steps(2);
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert_eq!(h.state().search.hits.len(), 1, "Tab keeps the result list for keyboard reach");
    assert!(h.state().rects.iter().any(|(id, _)| id == "map:search:hit:0"));
    assert!(!h.state().intents.contains(&v::SearchIntent::Dismiss));
}

#[test]
fn map_filter_toolbar_and_canvas_keep_the_overlays_out_of_the_map_zone() {
    use lightcraft_workspace_ui::map_view as view;
    struct State {
        filter: Option<v::Filter>,
        actions: Vec<v::Action>,
        bar: v::BarState,
        zone: Option<Rect>,
        rects: Vec<(String, Rect)>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(760., 420.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let canvas = Rect::from_min_size(pos2(0., 0.), vec2(760., 420.));
            let labels = Labels::default();
            let widget = view::canvas(ui, canvas, true);
            s.zone = Some(widget.zone);
            if let Some(filter) =
                map::filter_bar(ui, canvas, &v::FilterBar { filter: v::Filter::Tagged, counts: [4, 7, 2, 9], center: [46.5, 7.2] }, &labels)
            {
                s.filter = Some(filter);
            }
            let controls = v::Controls {
                library: 7,
                current: "osm".into(),
                sources: vec![v::Source { id: "osm".into(), label: "OpenStreetMap".into() }],
                max_zoom: 19.,
                min_zoom: 1.,
                credit: "Synthetic tile attribution".into(),
                track: Arc::new(v::TrackMenu::default()),
                can_load: false,
            };
            s.actions.extend(map::toolbar(ui, canvas, &controls, &mut s.bar, &labels));
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        State {
            filter: None,
            actions: Vec::new(),
            bar: v::BarState { zoom: 9., show_pins: true, locked: false, toolbar_hidden: Vec::new() },
            zone: None,
            rects: Vec::new(),
        },
    );
    h.run_steps(2);
    let zone = h.state().zone.expect("canvas zone");
    assert!(zone.top() >= 102. && zone.bottom() <= 348., "filter bar and toolbar are excluded: {zone:?}");
    for id in [
        "map:filterBar",
        "map:filter:visible",
        "map:filter:tagged",
        "map:filter:untagged",
        "map:filter:none",
        "map:fit",
        "map:hidePins",
        "map:lockMarkers",
    ] {
        assert!(h.state().rects.iter().any(|(name, _)| name == id), "missing {id}");
    }
    let visible = rect_of(&h.state().rects, "map:filter:visible").center();
    click_at(&mut h, visible, PointerButton::Primary);
    assert_eq!(h.state().filter, Some(v::Filter::Visible));

    h.state_mut().filter = None;
    let tagged = rect_of(&h.state().rects, "map:filter:tagged").center();
    click_at(&mut h, tagged, PointerButton::Primary);
    assert_eq!(h.state().filter, None, "the active filter does not repeat its intent");

    let fit = rect_of(&h.state().rects, "map:fit").center();
    click_at(&mut h, fit, PointerButton::Primary);
    assert!(h.state().actions.iter().any(|action| matches!(action, v::Action::FitPhotos)));
    let lock = rect_of(&h.state().rects, "map:lockMarkers").center();
    click_at(&mut h, lock, PointerButton::Primary);
    assert!(h.state().bar.locked);
    let hide = rect_of(&h.state().rects, "map:hidePins").center();
    click_at(&mut h, hide, PointerButton::Primary);
    assert!(!h.state().bar.show_pins);
}

#[test]
fn map_pins_clusters_drag_moves_and_context_menu_emit_typed_results() {
    use lightcraft_workspace_ui::map_view as view;
    struct State {
        pins: v::Pins,
        gestures: view::Gestures,
        intents: Vec<v::CanvasIntent>,
        operation: Option<v::Request>,
        moving: Option<u64>,
        menu_for: Vec<u64>,
        menu_at: Option<Pos2>,
        menu_action: Option<v::PinMenuAction>,
        rects: Vec<(String, Rect)>,
    }
    let pins = v::Pins {
        library: 7,
        rows: Arc::from([
            v::Pin { ids: Arc::from([1]), center: v::Point { x: 180., y: 260. }, position: [46., 7.] },
            v::Pin { ids: Arc::from([2, 3]), center: v::Point { x: 420., y: 260. }, position: [47., 8.] },
        ]),
        selected: Arc::from([0, 0]),
        with_gps: 3,
        without_gps: 0,
        cluster_ms: 0.,
    };
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(800., 600.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let canvas = view::canvas(ui, Rect::from_min_size(pos2(0., 0.), vec2(800., 600.)), false);
            let current = v::View { center: [0., 0.], zoom: 8., size: [800., 600.] };
            let circles = v::Circles { library: 7, revision: 1, rows: Vec::new() };
            let navigation = view::navigate(
                ui,
                &canvas,
                view::NavigationModel {
                    pins: &s.pins,
                    circles: &circles,
                    view: current,
                    max_zoom: 19.,
                    locked: false,
                    carrying: false,
                    blocked: None,
                    wheel_over: false,
                },
                &mut s.gestures,
            );
            if let Some(operation) = navigation.operation {
                s.operation = Some(operation);
            }
            s.intents.extend(navigation.intents);
            let moving = s.gestures.pin.map(|drag| drag.id);
            s.moving = moving;
            let pin_input = view::pins(
                ui,
                ui.painter(),
                &s.pins,
                &canvas,
                view::PinOptions { busy: moving.is_some(), moving, locked: false, zoom: 8., blocked: None },
                &Labels::default(),
            );
            s.intents.extend(pin_input.intents);
            if let Some((ids, at)) = view::pin_menu_target(&canvas.response, &s.pins, canvas.rect, false) {
                s.menu_for = ids;
                s.menu_at = Some(at);
            }
            if s.menu_at.is_some() {
                let context = v::PinMenuContext { ids: Arc::from(s.menu_for.as_slice()), lat: 46., lon: 7., selected: true, copied: true };
                let (action, open) = view::context_menu(ui, &canvas.response, &context, &Labels::default());
                if action.is_some() {
                    s.menu_action = action;
                }
                if s.menu_action.is_some() || !open {
                    s.menu_for.clear();
                    s.menu_at = None;
                }
            }
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        State {
            pins,
            gestures: view::Gestures::default(),
            intents: Vec::new(),
            operation: None,
            moving: None,
            menu_for: Vec::new(),
            menu_at: None,
            menu_action: None,
            rects: Vec::new(),
        },
    );
    h.run_steps(2);
    h.get_by_label("Photo pin");
    h.get_by_label("Group of 2 photos, 0 selected");
    assert!(h.state().rects.iter().any(|(id, _)| id == "map:pin:1"));
    assert!(h.state().rects.iter().any(|(id, _)| id == "map:pin:2"));

    click_at(&mut h, pos2(420., 260.), PointerButton::Primary);
    assert!(
        h.state()
            .intents
            .iter()
            .any(|intent| { matches!(intent, v::CanvasIntent::Select { library: 7, ids, add: false } if ids.as_ref() == [2, 3]) })
    );
    h.state_mut().intents.clear();
    h.state_mut().operation = None;

    pointer(&mut h, pos2(180., 260.), PointerButton::Primary, true);
    h.event(Event::PointerMoved(pos2(240., 290.)));
    h.run_steps(1);
    assert_eq!(h.state().moving, Some(1), "the single pin follows the drag");
    h.event(Event::PointerMoved(pos2(260., 310.)));
    h.run_steps(1);
    pointer(&mut h, pos2(260., 310.), PointerButton::Primary, false);
    let request = h.state_mut().operation.take().expect("a released pin move");
    assert_eq!(request.library, 7);
    let v::Operation::Place { ids, view, at } = request.operation else { panic!("expected a pin placement") };
    assert_eq!(ids.as_ref(), [1]);
    assert_eq!(view, v::View { center: [0., 0.], zoom: 8., size: [800., 600.] });
    assert!((at.x - 260.).abs() < 0.01 && (at.y - 310.).abs() < 0.01, "{at:?}");
    assert!(h.state().intents.iter().any(|intent| matches!(
        intent,
        v::CanvasIntent::MovePin { library: 7, id: 1, at, .. } if (at.x - 260.).abs() < 0.01 && (at.y - 310.).abs() < 0.01
    )));

    h.state_mut().intents.clear();
    click_at(&mut h, pos2(420., 260.), PointerButton::Secondary);
    h.run_steps(2);
    assert!(h.state().rects.iter().any(|(id, _)| id == "map:pinMenu:createAlbum"));
    assert!(h.state().rects.iter().any(|(id, _)| id == "map:pinMenu:removeGps"));
    let create = rect_of(&h.state().rects, "map:pinMenu:createAlbum").center();
    click_at(&mut h, create, PointerButton::Primary);
    assert_eq!(h.state().menu_action, Some(v::PinMenuAction::CreateAlbum { ids: Arc::from([2, 3]) }));
    assert!(!h.state().intents.iter().any(|intent| matches!(intent, v::CanvasIntent::Select { .. })));
}

#[test]
fn map_canvas_pan_wheel_double_click_and_drop_return_scoped_requests() {
    use lightcraft_workspace_ui::map_view as view;
    #[derive(Default)]
    struct State {
        gestures: view::Gestures,
        movements: Vec<v::Navigation>,
        intents: Vec<v::CanvasIntent>,
        operation: Option<v::Request>,
        drop: Option<(usize, Pos2, v::Point)>,
        carried: bool,
    }
    let pins = v::Pins { library: 42, rows: Arc::default(), selected: Arc::default(), with_gps: 0, without_gps: 0, cluster_ms: 0. };
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(800., 600.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, s: &mut State| {
            let canvas = view::canvas(ui, Rect::from_min_size(pos2(0., 0.), vec2(800., 600.)), true);
            let current = v::View { center: [0., 0.], zoom: 8., size: [800., 600.] };
            let circles = v::Circles { library: 42, revision: 1, rows: Vec::new() };
            let navigation = view::navigate(
                ui,
                &canvas,
                view::NavigationModel {
                    pins: &pins,
                    circles: &circles,
                    view: current,
                    max_zoom: 19.,
                    locked: false,
                    carrying: s.carried,
                    blocked: None,
                    wheel_over: false,
                },
                &mut s.gestures,
            );
            s.movements.extend(navigation.movement);
            s.intents.extend(navigation.intents);
            if let Some(operation) = navigation.operation {
                s.operation = Some(operation);
            }
            if s.carried
                && let Some((request, count, at, point)) = view::drop_photos(ui, &canvas, current, 42, &[1, 2])
            {
                s.drop = Some((count, at, point));
                if request.is_some() {
                    s.operation = request;
                    s.carried = false;
                }
            }
        },
        State::default(),
    );
    h.run_steps(2);
    drag(&mut h, pos2(300., 260.), pos2(350., 290.));
    assert!(h.state().movements.iter().any(|movement| matches!(movement, v::Navigation::Pan(d) if d.x > 0. && d.y > 0.)));
    assert!(h.state().intents.iter().any(|intent| matches!(intent, v::CanvasIntent::Pan { .. })));

    h.state_mut().movements.clear();
    h.state_mut().intents.clear();
    h.event(Event::PointerMoved(pos2(420., 300.)));
    h.run_steps(1);
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0., 80.),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(1);
    assert!(h.state().movements.iter().any(|movement| matches!(movement, v::Navigation::Zoom { zoom, .. } if *zoom > 8.)));
    assert!(h.state().intents.iter().any(|intent| matches!(intent, v::CanvasIntent::Wheel { delta, .. } if *delta > 0.)));

    h.state_mut().movements.clear();
    h.state_mut().intents.clear();
    click_at(&mut h, pos2(500., 300.), PointerButton::Primary);
    click_at(&mut h, pos2(500., 300.), PointerButton::Primary);
    assert!(h.state().intents.iter().any(|intent| matches!(intent, v::CanvasIntent::DoubleClick { photo: None })));
    assert!(h.state().movements.iter().any(|movement| matches!(movement, v::Navigation::Zoom { .. })));

    h.state_mut().intents.clear();
    h.state_mut().movements.clear();
    h.state_mut().carried = true;
    pointer(&mut h, pos2(100., 120.), PointerButton::Primary, true);
    h.event(Event::PointerMoved(pos2(300., 300.)));
    h.run_steps(1);
    pointer(&mut h, pos2(300., 300.), PointerButton::Primary, false);
    let (count, _, point) = h.state().drop.expect("drop preview");
    assert_eq!(count, 2);
    assert!((point.x - 300.).abs() < 0.01 && (point.y - 300.).abs() < 0.01, "{point:?}");
    let request = h.state().operation.clone().expect("drop request");
    assert_eq!(request.library, 42);
    let v::Operation::Place { ids, view, at } = request.operation else { panic!("expected placement") };
    assert_eq!(ids.as_ref(), [1, 2]);
    assert_eq!(view, v::View { center: [0., 0.], zoom: 8., size: [800., 600.] });
    assert!((at.x - 300.).abs() < 0.01 && (at.y - 300.).abs() < 0.01, "{at:?}");
}

#[test]
fn map_hover_card_steps_retains_the_pointer_and_blocks_the_map_underneath() {
    use lightcraft_workspace_ui::map_view as view;
    struct State {
        card: Option<v::HoverCard>,
        pins: Vec<v::PinSnapshot>,
        map_pins: v::Pins,
        gestures: view::Gestures,
        movements: Vec<v::Navigation>,
        intents: Vec<v::CanvasIntent>,
        texture_calls: Vec<u64>,
        shown: Option<u64>,
        closed: bool,
        focused: Option<(Vec<u64>, Pos2)>,
        step: i64,
        hidden: bool,
        map_hovered: Option<usize>,
        rects: Vec<(String, Rect)>,
    }
    let cluster = Arc::<[u64]>::from([1, 2, 3]);
    let single = Arc::<[u64]>::from([9]);
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(800., 600.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let canvas = Rect::from_min_size(pos2(0., 0.), vec2(800., 600.));
            let widget = view::canvas(ui, canvas, false);
            let blocked = s.card.as_ref().and_then(|card| view::hover_card_rect(canvas, false, card));
            let current = v::View { center: [0., 0.], zoom: 10., size: [800., 600.] };
            let circles = v::Circles { library: 7, revision: 1, rows: Vec::new() };
            let navigation = view::navigate(
                ui,
                &widget,
                view::NavigationModel {
                    pins: &s.map_pins,
                    circles: &circles,
                    view: current,
                    max_zoom: 19.,
                    locked: false,
                    carrying: false,
                    blocked,
                    wheel_over: false,
                },
                &mut s.gestures,
            );
            s.movements.extend(navigation.movement);
            s.intents.extend(navigation.intents);
            let pin_input = view::pins(
                ui,
                ui.painter(),
                &s.map_pins,
                &widget,
                view::PinOptions { busy: false, moving: None, locked: false, zoom: 10., blocked },
                &Labels::default(),
            );
            s.map_hovered = pin_input.hovered;
            s.intents.extend(pin_input.intents);
            let hovered = pin_input.hovered.and_then(|i| s.map_pins.rows.get(i).map(|pin| pin.ids.to_vec()));
            let hovered_at =
                pin_input.hovered.and_then(|i| s.map_pins.rows.get(i).map(|pin| canvas.min + vec2(pin.center.x as f32, pin.center.y as f32)));
            let mut calls = Vec::new();
            let output = view::hover_card(
                ui,
                canvas,
                false,
                view::HoverModel {
                    card: s.card.as_ref(),
                    pins: &s.pins,
                    hovered,
                    hovered_at,
                    focused: s.focused.clone(),
                    loupe_shown: None,
                    card_step: s.step,
                    hidden: s.hidden,
                    texture: &mut |id| {
                        calls.push(id);
                        Some((TextureId::User(7), [160, 100]))
                    },
                },
                &Labels::default(),
            );
            s.closed = output.closed;
            s.shown = output.shown_photo;
            s.card = output.card;
            s.texture_calls.extend(calls);
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        State {
            card: None,
            pins: vec![
                v::PinSnapshot { cluster: 0, ids: cluster.clone(), selected: 0, at: v::Point { x: 400., y: 300. }, position: [46., 7.] },
                v::PinSnapshot { cluster: 1, ids: single.clone(), selected: 0, at: v::Point { x: 400., y: 206. }, position: [47., 8.] },
            ],
            map_pins: v::Pins {
                library: 7,
                rows: Arc::from([
                    v::Pin { ids: cluster, center: v::Point { x: 400., y: 300. }, position: [46., 7.] },
                    v::Pin { ids: single, center: v::Point { x: 400., y: 206. }, position: [47., 8.] },
                ]),
                selected: Arc::from([0, 0]),
                with_gps: 4,
                without_gps: 0,
                cluster_ms: 0.,
            },
            gestures: view::Gestures::default(),
            movements: Vec::new(),
            intents: Vec::new(),
            texture_calls: Vec::new(),
            shown: None,
            closed: false,
            focused: None,
            step: 0,
            hidden: false,
            map_hovered: None,
            rects: Vec::new(),
        },
    );
    h.run_steps(2);
    h.event(Event::PointerMoved(pos2(400., 300.)));
    h.run_steps(2);
    assert_eq!(h.state().card.as_ref().map(|card| card.index), Some(0));
    assert_eq!(h.state().shown, Some(1));
    assert_eq!(h.state().texture_calls.last(), Some(&1));
    assert!(h.state().rects.iter().any(|(id, _)| id == "map:hoverThumb"));
    assert!(h.query_all_by_label("1 of 3 photos at this pin").next().is_some());
    assert!(h.query_all_by_label("Next photo").next().is_some());

    let card_rect = rect_of(&h.state().rects, "map:hoverThumb");
    h.event(Event::PointerMoved(card_rect.center()));
    h.run_steps(2);
    assert_eq!(h.state().card.as_ref().map(|card| card.index), Some(0), "the card stays while the pointer reaches it");
    assert_eq!(h.state().map_hovered, None, "the pin under the card isn't hovered");
    assert!(!h.state().closed);

    h.state_mut().movements.clear();
    h.state_mut().intents.clear();
    click_at(&mut h, card_rect.center(), PointerButton::Primary);
    assert!(h.state().movements.is_empty() && h.state().intents.is_empty(), "a card click is not a pin selection or pan");
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0., 80.),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
    assert!(h.state().movements.is_empty() && h.state().intents.is_empty(), "the wheel over the card doesn't zoom the map");

    h.state_mut().movements.clear();
    h.state_mut().intents.clear();
    let next = rect_of(&h.state().rects, "icon:map:hoverThumb:next").center();
    click_at(&mut h, next, PointerButton::Primary);
    assert_eq!(h.state().card.as_ref().map(|card| card.index), Some(1));
    assert_eq!(h.state().shown, Some(2));
    assert!(h.state().movements.is_empty() && h.state().intents.is_empty(), "the card's step button selects nothing");

    h.state_mut().focused = Some((vec![1, 2, 3], pos2(400., 300.)));
    h.state_mut().step = 1;
    h.event(Event::PointerMoved(pos2(20., 20.)));
    h.run_steps(1);
    assert_eq!(h.state().card.as_ref().map(|card| card.index), Some(2), "a focused group steps its own card");
    assert_eq!(h.state().shown, Some(3));

    h.state_mut().focused = None;
    h.state_mut().step = 0;
    h.run_steps(1);
    assert!(h.state().card.is_none() && h.state().closed && h.state().shown.is_none());

    h.state_mut().card = Some(v::HoverCard {
        ids: vec![1, 2, 3],
        index: 1,
        at: v::Point { x: 400., y: 300. },
        keep: lightcraft_workspace_api::geometry::Rect::new(0., 0., 0., 0.),
        held: true,
    });
    h.run_steps(2);
    assert!(h.state().card.as_ref().is_some_and(|card| card.held), "a held card survives without the pointer");
    assert_eq!(h.state().shown, Some(2));

    h.state_mut().texture_calls.clear();
    h.state_mut().hidden = true;
    h.run_steps(2);
    assert!(h.state().shown.is_none() && !h.state().closed);
    assert!(h.state().texture_calls.is_empty(), "hidden cards do not query host textures");
}

#[test]
fn map_surfaces_keep_sizing_and_measurement_passes_pure() {
    use lightcraft_workspace_ui::map_view as view;
    struct State {
        focus_anchor: bool,
        armed: bool,
        measured: bool,
        search: v::SearchState,
        card: v::HoverCard,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(800., 640.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let anchor = ui.interact(Rect::from_min_size(pos2(0., 0.), vec2(90., 20.)), egui::Id::unique("map-purity-anchor"), egui::Sense::click());
            anchor.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Purity anchor"));
            if s.focus_anchor {
                anchor.request_focus();
                s.focus_anchor = false;
            }
            if !s.armed {
                return;
            }
            s.armed = false;
            let ctx = ui.ctx().clone();
            let canvas = Rect::from_min_size(pos2(0., 40.), vec2(800., 600.));
            let before_focus = ctx.memory(|memory| memory.focused());
            let before_repaint = ctx.has_requested_repaint();
            let before_search = s.search.clone();
            let mut search = s.search.clone();
            let mut gestures =
                view::Gestures { pin: Some(view::PinDrag { library: 9, id: 1, grab: vec2(0., 0.), at: pos2(185., 300.) }), location: None };
            let before_gestures = gestures;
            let mut box_start = Some(pos2(260., 260.));
            let before_box = box_start;
            let mut bar = v::BarState { zoom: 9., show_pins: true, locked: false, toolbar_hidden: vec!["fit".into()] };
            let card = s.card.clone();
            let current = v::View { center: [0., 0.], zoom: 8., size: [800., 600.] };
            let pins = v::Pins {
                library: 9,
                rows: Arc::from([
                    v::Pin { ids: Arc::from([1]), center: v::Point { x: 180., y: 260. }, position: [46., 7.] },
                    v::Pin { ids: Arc::from([2, 3]), center: v::Point { x: 400., y: 300. }, position: [47., 8.] },
                ]),
                selected: Arc::from([0, 0]),
                with_gps: 3,
                without_gps: 0,
                cluster_ms: 0.,
            };
            let snapshots: Vec<v::PinSnapshot> = pins
                .rows
                .iter()
                .enumerate()
                .map(|(cluster, pin)| v::PinSnapshot { cluster, ids: pin.ids.clone(), selected: 0, at: pin.center, position: pin.position })
                .collect();
            let circles = v::Circles {
                library: 9,
                revision: 3,
                rows: vec![v::Circle {
                    id: 5,
                    name: "Synthetic".into(),
                    private: false,
                    center: v::Point { x: 300., y: 220. },
                    radius: 50.,
                    position: [46., 7.],
                    radius_m: 1000.,
                    active: true,
                }],
            };
            let labels = Labels::default();
            let controls = v::Controls {
                library: 9,
                current: "osm".into(),
                sources: vec![v::Source { id: "osm".into(), label: "OpenStreetMap".into() }],
                max_zoom: 19.,
                min_zoom: 1.,
                credit: "Synthetic".into(),
                track: Arc::new(v::TrackMenu::default()),
                can_load: false,
            };
            let mut texture_calls = 0usize;
            let mut clean = true;
            craft::ui::runtime::measure::run(&ctx, || {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                let widget = view::canvas(&mut child, canvas, true);
                let navigation = view::navigate(
                    &child,
                    &widget,
                    view::NavigationModel {
                        pins: &pins,
                        circles: &circles,
                        view: current,
                        max_zoom: 19.,
                        locked: false,
                        carrying: true,
                        blocked: None,
                        wheel_over: true,
                    },
                    &mut gestures,
                );
                clean &= navigation.movement.is_empty() && navigation.operation.is_none() && navigation.intents.is_empty();
                let pins_out = view::pins(
                    &child,
                    child.painter(),
                    &pins,
                    &widget,
                    view::PinOptions { busy: false, moving: None, locked: false, zoom: 8., blocked: None },
                    &labels,
                );
                clean &= pins_out.clicked.is_none()
                    && pins_out.double_clicked_photo.is_none()
                    && pins_out.zoom_target.is_none()
                    && pins_out.hovered.is_none()
                    && pins_out.focused.is_none()
                    && pins_out.card_step == 0
                    && pins_out.intents.is_empty()
                    && pins_out.drawn.is_empty();
                clean &= view::search_field(&mut child, canvas, 0., false, &mut search, &labels).is_empty();
                let mut texture = |_id| {
                    texture_calls += 1;
                    Some((TextureId::User(1), [64, 48]))
                };
                let hover = view::hover_card(
                    &mut child,
                    canvas,
                    false,
                    view::HoverModel {
                        card: Some(&card),
                        pins: &snapshots,
                        hovered: Some(vec![2, 3]),
                        hovered_at: Some(pos2(400., 300.)),
                        focused: None,
                        loupe_shown: None,
                        card_step: 1,
                        hidden: false,
                        texture: &mut texture,
                    },
                    &labels,
                );
                clean &= hover.shown_photo.is_none() && !hover.closed && hover.card.as_ref() == Some(&card);
                let filter = map::filter_bar(
                    &mut child,
                    canvas,
                    &v::FilterBar { filter: v::Filter::Tagged, counts: [1, 2, 3, 4], center: [46., 7.] },
                    &labels,
                );
                clean &= filter.is_none();
                clean &= map::toolbar(&mut child, canvas, &controls, &mut bar, &labels).is_empty();
                let circles_out =
                    view::circles(&child, child.painter(), canvas, &circles, view::CircleOptions { locked: false, view: current }, &labels);
                clean &= circles_out.operation.is_none() && circles_out.focused.is_none();
                let boxed = view::box_zoom(&child, &widget, &mut box_start, true);
                clean &= !boxed.active && boxed.rect.is_none() && boxed.stopped.is_none();
                clean &= view::drop_photos(&child, &widget, current, 9, &[1, 2]).is_none();
                clean &= !map::remove_gps(&mut child, 1, &labels);
            });
            clean &= search == before_search
                && gestures.pin == before_gestures.pin
                && gestures.location == before_gestures.location
                && box_start == before_box;
            clean &= bar.zoom == 9. && bar.show_pins && !bar.locked && bar.toolbar_hidden == ["fit"];
            clean &= texture_calls == 0;
            let (rects, hits) = registry::take_registries(&ctx);
            clean &= rects.is_empty() && hits.is_empty();
            clean &= before_focus.is_some() && before_focus == ctx.memory(|memory| memory.focused());
            clean &= before_repaint == ctx.has_requested_repaint();
            s.measured = clean;
        },
        State {
            focus_anchor: false,
            armed: false,
            measured: false,
            search: v::SearchState {
                query: "Paris".into(),
                error: Some("map.search: download the place names first".into()),
                place_names: v::PlaceNamesState { downloading: false, can_download: true },
                ..Default::default()
            },
            card: v::HoverCard {
                ids: vec![2, 3],
                index: 1,
                at: v::Point { x: 400., y: 300. },
                keep: lightcraft_workspace_api::geometry::Rect::new(280., 130., 520., 380.),
                held: false,
            },
        },
    );
    h.run_steps(2);
    h.state_mut().focus_anchor = true;
    h.run_steps(2);
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(egui::Id::unique("map-purity-anchor")));
    h.state_mut().armed = true;
    h.event(Event::PointerMoved(pos2(420., 310.)));
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0., 80.),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(1);
    assert!(h.state().measured, "sizing and measurement passes changed map state, focus, registry or callbacks");
}
