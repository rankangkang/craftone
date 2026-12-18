//! Color Grading snapshots and registered-command adaptation on a real synthetic session.
use std::sync::Arc;

use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    PhotoRef,
    grading::{Action, Mode, Wheel},
};
use lightcraft_workspace_runtime::grading::{self as runtime, Cache, State};
use serde_json::json;

fn photo_ref(s: &Session) -> PhotoRef {
    let id = s.active().unwrap();
    PhotoRef { library: s.library_generation(), id: id.0 }
}

fn seed_wheels(s: &mut Session) {
    s.execute(
        "develop.merge",
        &json!({"settings": {"grading": {
            "shadows": {"hue": 30.0, "sat": 40.0, "lum": 10.0},
            "midtones": {"hue": 120.0, "sat": 50.0, "lum": 5.0},
            "highlights": {"hue": 240.0, "sat": 60.0, "lum": -5.0},
            "blending": 55.0,
            "balance": -12.0
        }}, "label": "Fixture grading"}),
    )
    .unwrap();
}

fn scalar_ids(model: &lightcraft_workspace_api::grading::Grading) -> Vec<&str> {
    model.scalars.iter().map(|s| s.parameter.id).collect()
}

#[test]
fn cache_reuses_three_way_and_mode_snapshots() {
    let mut s = Session::with_demo();
    seed_wheels(&mut s);
    let photo = photo_ref(&s);
    let mut cache = Cache::default();
    let first = cache.read(&s, photo, State::default()).unwrap();
    assert_eq!((first.photo, first.mode), (photo, Mode::ThreeWay));
    assert_eq!(first.wheels.map(|w| (w.hue, w.sat, w.hidden)), [(30.0, 40.0, false), (120.0, 50.0, false), (240.0, 60.0, false)]);
    assert_eq!(scalar_ids(&first), ["grading.shadows.lum", "grading.midtones.lum", "grading.highlights.lum", "grading.blending", "grading.balance"]);
    assert_eq!(first.scalars.iter().map(|s| s.parameter.value).collect::<Vec<_>>(), [10.0, 5.0, -5.0, 55.0, -12.0]);
    assert!(Arc::ptr_eq(&first, &cache.read(&s, photo, State::default()).unwrap()));

    for (mode, expected) in [
        (Mode::Shadows, vec!["grading.shadows.hue", "grading.shadows.sat", "grading.shadows.lum", "grading.blending", "grading.balance"]),
        (Mode::Midtones, vec!["grading.midtones.hue", "grading.midtones.sat", "grading.midtones.lum", "grading.blending", "grading.balance"]),
        (Mode::Highlights, vec!["grading.highlights.hue", "grading.highlights.sat", "grading.highlights.lum", "grading.blending", "grading.balance"]),
        (Mode::ThreeWay, vec!["grading.shadows.lum", "grading.midtones.lum", "grading.highlights.lum", "grading.blending", "grading.balance"]),
    ] {
        let state = State { mode, ..State::default() };
        let model = cache.read(&s, photo, state).unwrap();
        assert_eq!(model.mode, mode);
        assert_eq!(scalar_ids(&model), expected, "{mode:?}");
        assert!(Arc::ptr_eq(&model, &cache.read(&s, photo, state).unwrap()));
        if mode != Mode::ThreeWay {
            assert!(!Arc::ptr_eq(&first, &model));
        }
    }
}

#[test]
fn cache_invalidates_hidden_settings_photo_and_library_generation() {
    let mut s = Session::with_demo();
    seed_wheels(&mut s);
    let photo = photo_ref(&s);
    let mut cache = Cache::default();
    let first = cache.read(&s, photo, State::default()).unwrap();
    let hidden_state = State { hidden: [true, false, true], ..State::default() };
    let hidden = cache.read(&s, photo, hidden_state).unwrap();
    assert!(!Arc::ptr_eq(&first, &hidden));
    assert_eq!(hidden.wheels.map(|w| w.hidden), [true, false, true]);
    assert!(Arc::ptr_eq(&hidden, &cache.read(&s, photo, hidden_state).unwrap()));

    s.execute("develop.set", &json!({"control": "grading.midtones.sat", "value": 72.0})).unwrap();
    let edited = cache.read(&s, photo, State::default()).unwrap();
    assert!(!Arc::ptr_eq(&first, &edited));
    assert_eq!(edited.wheels[1].sat, 72.0);
    s.execute("develop.set", &json!({"control": "light.exposure", "value": 0.4})).unwrap();
    let unrelated = cache.read(&s, photo, State::default()).unwrap();
    assert!(!Arc::ptr_eq(&edited, &unrelated));
    assert_eq!(unrelated.wheels[1].sat, 72.0);

    let ids = s.visible_shared().1;
    let other = ids.iter().copied().find(|id| Some(*id) != s.active()).unwrap();
    let other_photo = PhotoRef { library: photo.library, id: other.0 };
    let other_model = cache.read(&s, other_photo, State::default()).unwrap();
    assert_eq!(other_model.photo, other_photo);
    assert_eq!(other_model.wheels[0].sat, 0.0, "another photo keeps its own grading");
    assert!(cache.read(&s, PhotoRef { library: photo.library + 100, ..photo }, State::default()).is_none());
    let other_library = Session::with_demo();
    assert_ne!(other_library.library_generation(), photo.library);
    assert!(cache.read(&other_library, photo, State::default()).is_none());
    assert_eq!(runtime::read(&s, photo, State::default()).unwrap().photo, photo);
}

#[test]
fn commands_map_wheel_updates_and_resets_and_refuse_stale_or_invalid_requests() {
    let mut s = Session::with_demo();
    seed_wheels(&mut s);
    let photo = photo_ref(&s);
    let undo = s.undo.len();

    for action in [
        Action::SetMode { photo, mode: Mode::Shadows },
        Action::BeginDrag { photo, wheel: Wheel::Shadows },
        Action::EndDrag { photo, wheel: Wheel::Shadows },
        Action::CancelDrag { photo, wheel: Wheel::Shadows },
        Action::ToggleHidden { photo, wheel: Wheel::Midtones },
    ] {
        assert_eq!(runtime::command(&s, &action).unwrap(), None, "{action:?}");
    }
    assert_eq!(s.undo.len(), undo);

    let update = runtime::command(&s, &Action::UpdateDrag { photo, wheel: Wheel::Shadows, hue: 123.4, sat: 56.7 }).unwrap();
    assert_eq!(
        update,
        Some((
            "develop.set",
            json!({"values": {
                "grading.shadows.hue": (123.4_f32).round(),
                "grading.shadows.sat": (56.7_f32).round()
            }})
        ))
    );
    let (id, params) = update.unwrap();
    s.execute(id, &params).unwrap();
    let settings = s.develop_of(s.active().unwrap()).unwrap();
    assert_eq!((settings.grading.shadows.hue, settings.grading.shadows.sat), (123.0, 57.0));
    assert_eq!(s.undo.len(), undo + 1);

    let reset = runtime::command(&s, &Action::Reset { photo, wheel: Wheel::Shadows }).unwrap();
    assert_eq!(reset, Some(("develop.set", json!({"values": {"grading.shadows.hue": 0.0, "grading.shadows.sat": 0.0}}))));
    let (id, params) = reset.unwrap();
    s.execute(id, &params).unwrap();
    let settings = s.develop_of(s.active().unwrap()).unwrap();
    assert_eq!((settings.grading.shadows.hue, settings.grading.shadows.sat), (0.0, 0.0));
    assert_eq!(s.undo.len(), undo + 2);

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(runtime::command(&s, &Action::UpdateDrag { photo, wheel: Wheel::Highlights, hue: bad, sat: 50.0 }).is_err());
        assert!(runtime::command(&s, &Action::UpdateDrag { photo, wheel: Wheel::Highlights, hue: 50.0, sat: bad }).is_err());
    }

    let ids = s.visible_shared().1;
    let other = ids.iter().copied().find(|id| Some(*id) != s.active()).unwrap();
    s.execute("library.select", &json!({"ids": [other.0]})).unwrap();
    let stale = [
        Action::SetMode { photo, mode: Mode::Midtones },
        Action::BeginDrag { photo, wheel: Wheel::Midtones },
        Action::UpdateDrag { photo, wheel: Wheel::Midtones, hue: 90.0, sat: 50.0 },
        Action::EndDrag { photo, wheel: Wheel::Midtones },
        Action::CancelDrag { photo, wheel: Wheel::Midtones },
        Action::Reset { photo, wheel: Wheel::Midtones },
        Action::ToggleHidden { photo, wheel: Wheel::Midtones },
    ];
    for action in stale {
        assert!(runtime::command(&s, &action).is_err(), "{action:?}");
    }
    let wrong_library = PhotoRef { library: photo.library + 1, ..photo };
    for action in [
        Action::UpdateDrag { photo: wrong_library, wheel: Wheel::Highlights, hue: 10.0, sat: 20.0 },
        Action::Reset { photo: wrong_library, wheel: Wheel::Highlights },
        Action::ToggleHidden { photo: wrong_library, wheel: Wheel::Highlights },
    ] {
        assert!(runtime::command(&s, &action).is_err(), "{action:?}");
    }
}
