//! Color Mixer / Point Color snapshots, hidden-tool rules and command adaptation on a real session.
use std::sync::Arc;

use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    PhotoRef,
    mixer::{Action, Adjust, BAND_COLORS, Band, Group, MAX_POINT_COLORS, SPOKEN, Tab, Targeted, Tool},
};
use lightcraft_workspace_runtime::mixer::{self as runtime, Cache, State};
use serde_json::json;

fn photo_ref(s: &Session) -> PhotoRef {
    let id = s.active().unwrap();
    PhotoRef { library: s.library_generation(), id: id.0 }
}

fn add_samples(s: &mut Session) {
    s.execute(
        "develop.merge",
        &json!({"settings": {"point_colors": [
            {"lum": 0.72, "chroma": 0.14, "hue": 40.0, "hue_shift": 12.0, "range": 55.0},
            {"lum": 0.45, "chroma": 0.10, "hue": 250.0, "hue_shift": -8.0, "range": 42.0}
        ]}, "label": "Fixture samples"}),
    )
    .unwrap();
}

#[test]
fn cache_reuses_hsl_group_and_color_band_snapshots() {
    let s = Session::with_demo();
    let photo = photo_ref(&s);
    let mut cache = Cache::default();
    let initial = cache.read(&s, photo, State::default()).unwrap();
    assert_eq!(initial.photo, photo);
    assert!(!initial.bw);
    assert_eq!((initial.tab, initial.adjust, initial.group, initial.band), (Tab::Mixer, Adjust::Hsl, Group::Hue, Band::Red));
    assert_eq!(initial.band_colors, BAND_COLORS);
    assert_eq!(initial.max_point_colors, MAX_POINT_COLORS);
    assert!(initial.point_colors.is_empty());
    assert_eq!(initial.scalars.len(), Band::ALL.len());
    assert_eq!(initial.scalars[0].parameter.id, "mixer.red.hue");
    assert_eq!(initial.scalars[0].label, "Red");
    assert_eq!(initial.scalars[0].spoken, Some(SPOKEN[0][0]));
    assert_eq!(initial.scalars[4].parameter.id, "mixer.aqua.hue");
    assert_eq!((initial.scalars[4].label, initial.scalars[4].spoken), ("Aqua", Some(SPOKEN[4][0])));
    assert!(Arc::ptr_eq(&initial, &cache.read(&s, photo, State::default()).unwrap()));

    let all = cache.read(&s, photo, State { group: Group::All, ..State::default() }).unwrap();
    assert!(!Arc::ptr_eq(&initial, &all));
    assert_eq!(all.scalars.len(), Band::ALL.len() * 3);
    assert_eq!(all.scalars[0].parameter.id, "mixer.red.hue");
    assert_eq!(all.scalars[8].parameter.id, "mixer.red.sat");
    assert_eq!(all.scalars[16].parameter.id, "mixer.red.lum");
    assert_eq!(all.scalars[8].spoken, Some(SPOKEN[0][1]));
    assert!(Arc::ptr_eq(&all, &cache.read(&s, photo, State { group: Group::All, ..State::default() }).unwrap()));

    let color = cache.read(&s, photo, State { adjust: Adjust::Color, ..State::default() }).unwrap();
    assert_eq!(color.scalars.iter().map(|s| s.parameter.id).collect::<Vec<_>>(), ["mixer.red.hue", "mixer.red.sat", "mixer.red.lum"]);
    assert_eq!(color.scalars[0].label, "Red Hue");
    let blue = cache.read(&s, photo, State { adjust: Adjust::Color, band: Band::Blue, ..State::default() }).unwrap();
    assert_eq!(blue.scalars.iter().map(|s| s.parameter.id).collect::<Vec<_>>(), ["mixer.blue.hue", "mixer.blue.sat", "mixer.blue.lum"]);
    assert!(!Arc::ptr_eq(&color, &blue));
}

#[test]
fn cache_rebuilds_point_color_samples_selection_and_clamping() {
    let mut s = Session::with_demo();
    let photo = photo_ref(&s);
    let mut cache = Cache::default();
    let empty_point = cache.read(&s, photo, State { tab: Tab::Point, ..State::default() }).unwrap();
    assert!(empty_point.scalars.is_empty());
    assert!(empty_point.point_colors.is_empty());

    add_samples(&mut s);
    let samples = cache.read(&s, photo, State { tab: Tab::Point, ..State::default() }).unwrap();
    assert!(!Arc::ptr_eq(&empty_point, &samples));
    assert_eq!(samples.point_colors, [runtime::oklch_color(0.72, 0.14, 40.0), runtime::oklch_color(0.45, 0.10, 250.0)]);
    assert_eq!(samples.scalars.len(), 8);
    assert_eq!(samples.scalars[0].id.as_deref(), Some("pointColor.0.hueShift"));
    assert_eq!(samples.scalars[0].parameter.id, "pointColor.hueShift");
    assert_eq!(samples.scalars[0].label, "Hue");
    assert_eq!(samples.scalars[4].id.as_deref(), Some("pointColor.0.range"));
    let second = cache.read(&s, photo, State { tab: Tab::Point, point_color: 1, ..State::default() }).unwrap();
    assert!(!Arc::ptr_eq(&samples, &second));
    assert_eq!(second.point_color_index, 1);
    assert_eq!(second.scalars[0].id.as_deref(), Some("pointColor.1.hueShift"));
    assert_eq!(second.scalars[0].parameter.value, -8.0);
    let clamped = cache.read(&s, photo, State { tab: Tab::Point, point_color: 99, ..State::default() }).unwrap();
    assert_eq!(clamped.point_color_index, 1);
    assert_eq!(clamped.scalars[0].id.as_deref(), Some("pointColor.1.hueShift"));
}

#[test]
fn cache_invalidates_edits_treatment_photo_and_library_generation() {
    let mut s = Session::with_demo();
    let photo = photo_ref(&s);
    let mut cache = Cache::default();
    let initial = cache.read(&s, photo, State::default()).unwrap();
    s.execute("develop.set", &json!({"control": "mixer.red.hue", "value": 25.0})).unwrap();
    let edited = cache.read(&s, photo, State::default()).unwrap();
    assert!(!Arc::ptr_eq(&initial, &edited));
    assert_eq!(edited.scalars[0].parameter.value, 25.0);
    assert!(Arc::ptr_eq(&edited, &cache.read(&s, photo, State::default()).unwrap()));

    let bw = cache.read(&s, photo, State { band: Band::Green, ..State::default() });
    assert!(!bw.as_ref().is_some_and(|bw| bw.bw));
    s.execute("develop.merge", &json!({"settings": {"treatment": "bw"}})).unwrap();
    let bw = cache.read(&s, photo, State { band: Band::Green, ..State::default() }).unwrap();
    assert!(bw.bw);
    assert_eq!(bw.scalars.len(), 1);
    assert_eq!(bw.scalars[0].parameter.id, "bw.green");
    assert_eq!(bw.scalars[0].label, "Green");
    assert_eq!(bw.scalars[0].spoken, None);
    let bw_point = cache.read(&s, photo, State { tab: Tab::Point, band: Band::Blue, ..State::default() }).unwrap();
    assert_eq!(bw_point.scalars[0].parameter.id, "bw.blue");

    let ids = s.visible_shared().1;
    let other = ids.iter().copied().find(|id| Some(*id) != s.active()).unwrap();
    let other_photo = PhotoRef { library: photo.library, id: other.0 };
    let other_model = cache.read(&s, other_photo, State::default()).unwrap();
    assert_eq!(other_model.photo, other_photo);
    assert!(!Arc::ptr_eq(&bw_point, &other_model));
    assert!(cache.read(&s, PhotoRef { library: photo.library + 100, ..photo }, State::default()).is_none());
    let other_library = Session::with_demo();
    assert_ne!(other_library.library_generation(), photo.library);
    assert!(cache.read(&other_library, photo, State::default()).is_none());
    assert!(runtime::read(&s, PhotoRef { library: photo.library + 100, ..photo }, State::default()).is_none());
    assert_eq!(runtime::read(&s, photo, State::default()).unwrap().photo, photo);
}

#[test]
fn oklch_conversion_matches_color_meaning_and_quantizes_to_display_bytes() {
    let neutral = runtime::oklch_color(0.62, 0.0, 0.0);
    let spread = neutral.iter().max().unwrap() - neutral.iter().min().unwrap();
    assert!(spread <= 2, "a zero-chroma sample is neutral: {neutral:?}");
    assert!(neutral[0] > 80 && neutral[0] < 220, "mid-lightness stays visible: {neutral:?}");

    let warm = runtime::oklch_color(0.62, 0.18, 35.0);
    let cold = runtime::oklch_color(0.62, 0.18, 250.0);
    assert_ne!(warm, cold);
    assert!(warm[0] > warm[2], "35° sits on the warm side: {warm:?}");
    assert!(cold[2] > cold[0], "250° sits on the cool side: {cold:?}");

    for (l, c, h) in [(f64::NAN, 0.1, 0.0), (0.5, f64::INFINITY, 0.0), (0.5, 0.1, f64::NEG_INFINITY)] {
        assert_eq!(runtime::oklch_color(l, c, h), [0, 0, 0]);
    }
}

#[test]
fn hidden_tool_rules_follow_photo_treatment_tab_adjust_and_group() {
    use Targeted::{Hue, Lum, Sat};
    // Point Color's eyedropper lives on its own tab of a colour photo only.
    assert!(runtime::tool_visible(false, Tab::Point, Adjust::Hsl, Group::Hue, Tool::PointColor));
    assert!(!runtime::tool_visible(true, Tab::Point, Adjust::Hsl, Group::Hue, Tool::PointColor));
    assert!(!runtime::tool_visible(false, Tab::Mixer, Adjust::Color, Group::All, Tool::PointColor));

    // A B&W photo keeps only the B&W Mix's luminance tool, whatever the colour-mode UI state says.
    for tab in [Tab::Mixer, Tab::Point] {
        for adjust in [Adjust::Hsl, Adjust::Color] {
            for group in Group::ALL {
                assert!(runtime::tool_visible(true, tab, adjust, group, Tool::Targeted(Lum)));
                assert!(!runtime::tool_visible(true, tab, adjust, group, Tool::Targeted(Hue)));
                assert!(!runtime::tool_visible(true, tab, adjust, group, Tool::Targeted(Sat)));
            }
        }
    }

    // On a colour photo Point Color hides every targeted adjustment; Color mode shows all three.
    for target in [Hue, Sat, Lum] {
        assert!(!runtime::tool_visible(false, Tab::Point, Adjust::Color, Group::All, Tool::Targeted(target)));
        assert!(runtime::tool_visible(false, Tab::Mixer, Adjust::Color, Group::Hue, Tool::Targeted(target)));
    }
    // HSL shows the chosen group's tool, and All shows all three.
    for group in [Group::Hue, Group::Sat, Group::Lum] {
        for target in [Hue, Sat, Lum] {
            assert_eq!(
                runtime::tool_visible(false, Tab::Mixer, Adjust::Hsl, group, Tool::Targeted(target)),
                group == target.group(),
                "{group:?} vs {target:?}"
            );
        }
    }
    for target in [Hue, Sat, Lum] {
        assert!(runtime::tool_visible(false, Tab::Mixer, Adjust::Hsl, Group::All, Tool::Targeted(target)));
    }
}

#[test]
fn commands_map_registered_edits_and_refuse_stale_or_missing_targets() {
    let mut s = Session::with_demo();
    let photo = photo_ref(&s);
    add_samples(&mut s);
    let before_undo = s.undo.len();

    for action in [
        Action::SetTab { photo, tab: Tab::Point },
        Action::SetAdjust { photo, adjust: Adjust::Color },
        Action::SetGroup { photo, group: Group::All },
        Action::SetBand { photo, band: Band::Purple },
        Action::SelectPointColor { photo, index: 1 },
        Action::ToggleTargeted { photo, targeted: Targeted::Hue },
        Action::TogglePointColorPicker { photo },
        Action::SetVisualizeRange { photo, on: true },
        Action::SetTab { photo, tab: Tab::Mixer },
    ] {
        assert_eq!(runtime::command(&s, &action).unwrap(), None, "{action:?}");
    }
    assert!(runtime::command(&s, &Action::SelectPointColor { photo, index: 2 }).is_err());
    assert_eq!(s.undo.len(), before_undo, "UI-only choices never edit the photo");

    let auto = runtime::command(&s, &Action::AutoBwMix { photo }).unwrap();
    assert_eq!(auto, Some(("develop.autoBwMix", json!({}))));
    let (id, params) = auto.unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.develop_of(s.active().unwrap()).unwrap().treatment, lightcraft_engine::develop::Treatment::Bw);
    assert_eq!(s.undo.len(), before_undo + 1);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.undo.len(), before_undo);

    let delete = runtime::command(&s, &Action::DeletePointColor { photo, index: 0 }).unwrap();
    assert_eq!(delete, Some(("pointColor.delete", json!({"index": 0}))));
    assert!(runtime::command(&s, &Action::DeletePointColor { photo, index: 5 }).is_err());
    let (id, params) = delete.unwrap();
    s.execute(id, &params).unwrap();
    let remaining = &s.develop_of(s.active().unwrap()).unwrap().point_colors;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].hue, 250.0);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.develop_of(s.active().unwrap()).unwrap().point_colors.len(), 2);

    let ids = s.visible_shared().1;
    let other = ids.iter().copied().find(|id| Some(*id) != s.active()).unwrap();
    s.execute("library.select", &json!({"ids": [other.0]})).unwrap();
    let stale = [
        Action::SetTab { photo, tab: Tab::Point },
        Action::SelectPointColor { photo, index: 0 },
        Action::TogglePointColorPicker { photo },
        Action::AutoBwMix { photo },
        Action::DeletePointColor { photo, index: 0 },
        Action::AutoBwMix { photo: PhotoRef { library: photo.library + 1, ..photo } },
    ];
    for action in stale {
        assert!(runtime::command(&s, &action).is_err(), "{action:?}");
    }
    let wrong_library = PhotoRef { library: photo.library + 1, ..photo };
    assert!(runtime::command(&s, &Action::SetAdjust { photo: wrong_library, adjust: Adjust::Color }).is_err());
    assert!(runtime::command(&s, &Action::SetVisualizeRange { photo: wrong_library, on: true }).is_err());
}
