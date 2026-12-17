//! Map navigation, viewport adaptation and accessible controls without a real engine.
use super::import_forms::setup;
use egui::{Rect, pos2, vec2};
use egui_kittest::Harness;
use lightcraft_workspace_api::map as v;
use lightcraft_workspace_ui::{labels::Labels, map, registry};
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
