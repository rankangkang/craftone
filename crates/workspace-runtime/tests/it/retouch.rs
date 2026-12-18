//! Crop/Geometry, Remove, Red Eye and shared Tool Overlay runtime boundaries.
use std::sync::Arc;

use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    PhotoRef,
    crop::{
        ASPECT_PRESETS, Action as CropAction, AspectValue, CropEdit, CropGeometry, CropOverlay, CropStyle, GeometryControl, Upright, aspect_label,
        custom_aspect_bounds, parse_custom_aspect,
    },
    edit::EditPhase,
    red_eye::{self as eye_api, Action as EyeAction, Field as EyeField},
    remove::{Action as RemoveAction, Mode as RemoveMode, SpotEdit, SpotMode, THRESHOLD_SPEC},
    tool_overlay::{Action as OverlayAction, Mode as OverlayMode},
};
use lightcraft_workspace_runtime::{
    crop::{self as crop_runtime, Cache as CropCache},
    photos,
    red_eye::{self as eye_runtime, Cache as EyeCache},
    remove::{self as remove_runtime, Cache as RemoveCache},
    tool_overlay::{self as overlay_runtime, Cache as OverlayCache},
};
use serde_json::json;

fn photo_ref(s: &Session) -> PhotoRef {
    PhotoRef { library: s.library_generation(), id: s.active().unwrap().0 }
}

fn foreign_library(photo: PhotoRef) -> PhotoRef {
    PhotoRef { library: photo.library + 1, ..photo }
}

fn run_commands(s: &mut Session, commands: &[(&'static str, serde_json::Value)]) {
    for (id, params) in commands {
        s.execute(id, params).unwrap_or_else(|e| panic!("{id} failed: {e}"));
    }
}

#[test]
fn aspect_helpers_cover_presets_orientations_custom_values_and_bounds() {
    assert_eq!(aspect_label(None, Some(1.5)), "Free");
    assert_eq!(aspect_label(Some((0, 100)), Some(1.5)), "Free");
    assert_eq!(aspect_label(Some((300, 200)), Some(1.5)), "Original");
    assert_eq!(aspect_label(Some((200, 300)), Some(1.5)), "Original", "Original matches a swapped-axes photo");
    assert_eq!(aspect_label(Some((1600, 900)), Some(1.5)), "16 × 9");
    assert_eq!(aspect_label(Some((900, 1600)), Some(1.5)), "16 × 9", "presets match in either orientation");
    assert_eq!(aspect_label(Some((400, 300)), Some(1.5)), "4 × 3");
    assert_eq!(aspect_label(Some((137, 100)), None), "1.37 : 1");
    assert_eq!(aspect_label(Some((100, 250)), None), "2.50 : 1");
    assert_eq!(ASPECT_PRESETS.len(), 10, "Free, Original and the eight locked presets");
    assert!(ASPECT_PRESETS.iter().any(|(label, key)| *label == "16 × 10" && *key == "16x10"));
    for (label, key) in ASPECT_PRESETS.iter().filter(|(_, key)| !matches!(*key, "free" | "original")) {
        let (width, height) = key.split_once('x').unwrap();
        let width = (width.parse::<f64>().unwrap() * 100.0).round() as u32;
        let height = (height.parse::<f64>().unwrap() * 100.0).round() as u32;
        assert_eq!(aspect_label(Some((width, height)), None), *label, "preset {key} formats as its menu label");
    }

    assert_eq!(parse_custom_aspect(" 0,05 ", "1"), Some([0.05, 1.0]));
    assert_eq!(parse_custom_aspect("1000", "50"), Some([1000.0, 50.0]));
    assert_eq!(parse_custom_aspect("50", "1000"), Some([50.0, 1000.0]));
    for (w, h) in [("0", "2"), ("-1", "2"), ("text", "2"), ("NaN", "2"), ("inf", "2"), ("1001", "1000"), ("21", "1"), ("1", "21"), ("", "2")] {
        assert_eq!(parse_custom_aspect(w, h), None, "{w} × {h} must be rejected");
    }
    assert!(custom_aspect_bounds(0.001, 0.001), "parser accepts values the engine later refuses for hundredths precision");
    assert!(!custom_aspect_bounds(0.0, 1.0));
    assert!(!custom_aspect_bounds(f64::NAN, 1.0));
}

#[test]
fn crop_and_geometry_cache_reuses_and_invalidates_per_photo_state_and_settings() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    let photo = photo_ref(&s);
    let other = PhotoRef { id: ids[1].0, ..photo };
    let mut cache = CropCache::default();
    let state = crop_runtime::State::default();
    let first = cache.read(&s, photo, state.clone()).unwrap();
    assert_eq!(first.photo, photo);
    assert_eq!(first.aspect_label, "Free");
    assert_eq!(first.angle.parameter.id, "crop.angle");
    assert_eq!(first.geometry_rows.len(), 7, "the Geometry section excludes crop.angle");
    assert!(first.geometry_rows.iter().all(|row| row.parameter.id != "crop.angle"));
    assert!(Arc::ptr_eq(&first, &cache.read(&s, photo, state.clone()).unwrap()));
    assert!(cache.read(&s, foreign_library(photo), state.clone()).is_none());
    assert!(cache.read(&s, PhotoRef { id: 999_999, ..photo }, state.clone()).is_none());

    let presented = crop_runtime::State {
        aspect: Some((160, 90)),
        size: Some("1600 × 900".into()),
        overlay: CropOverlay::Triangle,
        overlay_orientation: 1,
        style: CropStyle::Lightroom,
        straighten_active: true,
        drawing_guides: true,
    };
    let state_view = cache.read(&s, photo, presented.clone()).unwrap();
    assert!(!Arc::ptr_eq(&first, &state_view));
    assert_eq!(state_view.aspect_label, "16 × 9");
    assert_eq!(state_view.size.as_deref(), Some("1600 × 900"));
    assert_eq!((state_view.overlay, state_view.overlay_orientation, state_view.style), (CropOverlay::Triangle, 1, CropStyle::Lightroom));
    assert!(state_view.straighten_active && state_view.drawing_guides);
    assert!(Arc::ptr_eq(&state_view, &cache.read(&s, photo, presented.clone()).unwrap()));

    run_commands(&mut s, &[("crop.straighten", json!({"angle": 4.5}))]);
    let straightened = cache.read(&s, photo, presented.clone()).unwrap();
    assert!(!Arc::ptr_eq(&state_view, &straightened));
    assert!((straightened.angle.parameter.value - 4.5).abs() < 1e-9);
    assert!((straightened.geometry.angle - 4.5).abs() < 1e-9);

    run_commands(&mut s, &[("develop.set", json!({"control": "geometry.vertical", "value": 12.0}))]);
    let geometry = cache.read(&s, photo, presented.clone()).unwrap();
    assert!(!Arc::ptr_eq(&straightened, &geometry));
    assert!((geometry.geometry_rows.iter().find(|r| r.parameter.id == "geometry.vertical").unwrap().parameter.value - 12.0).abs() < 1e-9);

    run_commands(&mut s, &[("crop.aspect", json!({"aspect": "16x9"}))]);
    let aspect = cache.read(&s, photo, presented.clone()).unwrap();
    assert!(!Arc::ptr_eq(&geometry, &aspect));
    assert_eq!(aspect.aspect, Some((160, 90)));
    assert_eq!(aspect.aspect_label, "16 × 9");

    s.execute("library.select", &json!({"ids":[ids[1]],"active":ids[1]})).unwrap();
    let switched = cache.read(&s, photo, presented.clone()).unwrap();
    assert!(!Arc::ptr_eq(&aspect, &switched), "changing the active photo rebuilds the snapshot");
    assert!(!switched.active);
    let other_view = cache.read(&s, other, presented.clone()).unwrap();
    assert_eq!(other_view.photo, other);
    assert!(other_view.active);
    assert!(!Arc::ptr_eq(&switched, &other_view));
    assert!(cache.read(&s, foreign_library(other), presented).is_none());
}

#[test]
fn crop_commands_cover_registered_mappings_and_straighten_from_geometry() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    let photo = photo_ref(&s);
    let run = |s: &Session, action: CropAction| crop_runtime::commands(s, &action).unwrap();

    assert_eq!(run(&s, CropAction::Aspect { photo, aspect: AspectValue::Preset("16x9") }), vec![("crop.aspect", json!({"aspect":"16x9"}))]);
    assert_eq!(run(&s, CropAction::Aspect { photo, aspect: AspectValue::Free }), vec![("crop.aspect", json!({"aspect":"free"}))]);
    assert_eq!(run(&s, CropAction::Aspect { photo, aspect: AspectValue::Original }), vec![("crop.aspect", json!({"aspect":"original"}))]);
    assert_eq!(run(&s, CropAction::Aspect { photo, aspect: AspectValue::Toggle }), vec![("crop.aspect", json!({"aspect":"toggle"}))]);
    assert_eq!(
        run(&s, CropAction::Aspect { photo, aspect: AspectValue::Custom { width: 2.5, height: 1.0 } }),
        vec![("crop.aspect", json!({"aspect":[2.5,1.0]}))]
    );
    assert!(crop_runtime::commands(&s, &CropAction::Aspect { photo, aspect: AspectValue::Preset("bogus") }).is_err());
    assert!(crop_runtime::commands(&s, &CropAction::Aspect { photo, aspect: AspectValue::Custom { width: 21.0, height: 1.0 } }).is_err());
    assert!(crop_runtime::commands(&s, &CropAction::Aspect { photo: foreign_library(photo), aspect: AspectValue::Free }).is_err());

    for (action, command) in [
        (CropAction::RotateLeft { photo }, "photo.rotateLeft"),
        (CropAction::RotateRight { photo }, "photo.rotateRight"),
        (CropAction::FlipHorizontal { photo }, "photo.flipHorizontal"),
        (CropAction::FlipVertical { photo }, "photo.flipVertical"),
        (CropAction::SwapAspect { photo }, "crop.rotateAspect"),
        (CropAction::Reset { photo }, "crop.reset"),
        (CropAction::AutoStraighten { photo }, "crop.autoStraighten"),
        (CropAction::FlipOverlay { photo }, "view.cropOverlayOrientation"),
    ] {
        assert_eq!(run(&s, action), vec![(command, json!({}))]);
    }
    for action in [
        CropAction::ToggleStraightenTool { photo, active: true },
        CropAction::SetOverlay { photo, overlay: CropOverlay::Spiral },
        CropAction::SetStyle { photo, style: CropStyle::Lightroom },
        CropAction::ToggleGuides { photo, drawing: true },
    ] {
        assert!(run(&s, action).is_empty(), "UI-only crop actions validate the photo and emit no command");
    }
    assert_eq!(run(&s, CropAction::SetUpright { photo, mode: Upright::Guided }), vec![("geometry.upright", json!({"mode":"guided"}))]);
    assert_eq!(run(&s, CropAction::UpdateUpright { photo }), vec![("geometry.upright", json!({"mode":"off"}))]);
    assert_eq!(run(&s, CropAction::ClearGuides { photo }), vec![("geometry.guides", json!({"guides":[]}))]);
    assert_eq!(
        run(&s, CropAction::SetConstrainCrop { photo, on: true }),
        vec![("develop.merge", json!({"settings":{"geometry":{"constrain_crop":true}},"label":"Constrain Crop"}))]
    );
    assert!(crop_runtime::commands(&s, &CropAction::RotateLeft { photo: foreign_library(photo) }).is_err());
}

#[test]
fn crop_straighten_preserves_from_geometry_and_validates_interactions() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    let photo = photo_ref(&s);

    let slider_set = CropEdit::slider(photo, GeometryControl::Vertical, EditPhase::Set, 120.0);
    let cmds = crop_runtime::commands(&s, &CropAction::Geometry(slider_set)).unwrap();
    assert_eq!(
        cmds,
        vec![
            ("develop.beginInteraction", json!({"label":"Vertical"})),
            ("develop.set", json!({"control":"geometry.vertical","value":100.0})),
            ("develop.endInteraction", json!({})),
        ]
    );
    assert!(crop_runtime::commands(&s, &CropAction::Geometry(CropEdit::slider(photo, GeometryControl::Angle, EditPhase::Set, 1.0))).is_err());
    assert!(
        crop_runtime::commands(&s, &CropAction::Geometry(CropEdit::slider(photo, GeometryControl::Vertical, EditPhase::Direct, f64::NAN))).is_err()
    );

    let from = CropGeometry { rect: [0.2, 0.3, 0.8, 0.7], angle: 1.5 };
    let begin = CropEdit::slider(photo, GeometryControl::Angle, EditPhase::Begin, 0.0);
    let begin_commands = crop_runtime::commands(&s, &CropAction::Straighten(begin)).unwrap();
    run_commands(&mut s, &begin_commands);
    let serial = s.interaction_serial().unwrap();
    let live = CropEdit::slider(photo, GeometryControl::Angle, EditPhase::Live, 2.346).from(Some(from)).interaction(Some(serial));
    assert_eq!(
        crop_runtime::commands(&s, &CropAction::Straighten(live)).unwrap(),
        vec![("crop.straighten", json!({"angle": 2.35, "from": {"rect":[0.2,0.3,0.8,0.7],"angle":1.5}}))]
    );
    let commit = CropEdit::slider(photo, GeometryControl::Angle, EditPhase::Commit, 60.0).from(Some(from)).interaction(Some(serial));
    assert_eq!(
        crop_runtime::commands(&s, &CropAction::Straighten(commit)).unwrap(),
        vec![("crop.straighten", json!({"angle": 45.0, "from": {"rect":[0.2,0.3,0.8,0.7],"angle":1.5}})), ("develop.endInteraction", json!({})),]
    );
    let cancel = CropEdit::slider(photo, GeometryControl::Angle, EditPhase::Cancel, 0.0).interaction(Some(serial));
    assert_eq!(crop_runtime::commands(&s, &CropAction::Straighten(cancel)).unwrap(), vec![("develop.cancelInteraction", json!({}))]);
    s.execute("develop.cancelInteraction", &json!({})).unwrap();
    assert!(
        crop_runtime::commands(&s, &CropAction::Straighten(CropEdit::slider(photo, GeometryControl::Angle, EditPhase::Cancel, 0.0)))
            .unwrap()
            .is_empty()
    );

    let typed = CropEdit::field(photo, EditPhase::Direct, 2.5);
    assert_eq!(crop_runtime::commands(&s, &CropAction::Straighten(typed)).unwrap(), vec![("crop.straighten", json!({"angle":2.5}))]);
    assert!(crop_runtime::commands(&s, &CropAction::Straighten(typed.from(Some(from)))).is_err());
    let whole = CropEdit::field(photo, EditPhase::Set, 2.5);
    assert_eq!(
        crop_runtime::commands(&s, &CropAction::Straighten(whole)).unwrap(),
        vec![
            ("develop.beginInteraction", json!({"label":"Straighten"})),
            ("crop.straighten", json!({"angle":2.5})),
            ("develop.endInteraction", json!({})),
        ]
    );
    assert!(crop_runtime::commands(&s, &CropAction::Straighten(CropEdit::field(photo, EditPhase::Direct, f64::NAN))).is_err());

    s.execute("library.select", &json!({"ids":[ids[1]],"active":ids[1]})).unwrap();
    assert!(crop_runtime::commands(&s, &CropAction::Reset { photo }).is_err(), "a stale active photo is refused");
    assert!(crop_runtime::commands(&s, &CropAction::Straighten(CropEdit::field(photo, EditPhase::Direct, 1.0))).is_err());
}

fn remove_state() -> remove_runtime::State {
    remove_runtime::State {
        mode: RemoveMode::Heal,
        brush: [0.02, 37.0, 91.0],
        visualize_spots: true,
        threshold: 50.0,
        tool_overlay: OverlayMode::Always,
        mask_pins: true,
    }
}

fn add_spots(s: &mut Session) {
    for (x, mode, size, feather, opacity) in [(0.3, "heal", 0.02, 37.0, 91.0), (0.6, "clone", 0.03, 53.0, 87.0)] {
        s.execute("spot.add", &json!({"points":[[x,0.5]], "mode": mode, "size": size, "feather": feather, "opacity": opacity})).unwrap();
    }
}

#[test]
fn remove_cache_and_commands_track_photo_spot_settings_and_gestures() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    add_spots(&mut s);
    let photo = photo_ref(&s);
    let state = remove_state();
    let mut cache = RemoveCache::default();

    let first = cache.read(&s, photo, state).unwrap();
    assert_eq!((first.photo, first.spots, first.mode), (photo, 2, RemoveMode::Heal));
    assert_eq!(first.selected.as_ref().map(|spot| spot.index), Some(1), "the latest added spot is selected");
    assert!((first.size.parameter.value - 30.0).abs() < 1e-9, "size is shown as stored fraction × 1000");
    assert!((first.feather.parameter.value - 53.0).abs() < 1e-9);
    assert!((first.opacity.parameter.value - 87.0).abs() < 1e-9);
    assert!(first.threshold.parameter.enabled);
    assert!(Arc::ptr_eq(&first, &cache.read(&s, photo, state).unwrap()));
    assert!(cache.read(&s, foreign_library(photo), state).is_none());

    let presented = remove_runtime::State { mode: RemoveMode::Clone, brush: [0.04, 20.0, 60.0], visualize_spots: false, ..state };
    let changed_state = cache.read(&s, photo, presented).unwrap();
    assert!(!Arc::ptr_eq(&first, &changed_state));
    assert_eq!(changed_state.mode, RemoveMode::Clone);
    assert!(!changed_state.threshold.parameter.enabled);

    s.execute("spot.select", &json!({"index": 0})).unwrap();
    let selected = cache.read(&s, photo, presented).unwrap();
    assert!(!Arc::ptr_eq(&changed_state, &selected));
    assert_eq!(selected.selected.as_ref().map(|spot| spot.index), Some(0));
    assert_eq!(selected.selected.as_ref().map(|spot| spot.mode), Some(SpotMode::Heal));
    assert!((selected.size.parameter.value - 20.0).abs() < 1e-9);

    run_commands(&mut s, &[("spot.update", json!({"feather": 64.0}))]);
    let updated = cache.read(&s, photo, presented).unwrap();
    assert!(!Arc::ptr_eq(&selected, &updated));
    assert!((updated.feather.parameter.value - 64.0).abs() < 1e-9);
    assert!(updated.threshold.parameter.id == THRESHOLD_SPEC.id);

    s.execute("spot.delete", &json!({})).unwrap();
    let after_delete = cache.read(&s, photo, presented).unwrap();
    assert!(after_delete.selected.is_none() && after_delete.spots == 1);
}

#[test]
fn remove_commands_validate_spot_owner_and_edit_interactions() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    add_spots(&mut s);
    s.execute("spot.select", &json!({"index": 0})).unwrap();
    let photo = photo_ref(&s);

    let commands = remove_runtime::commands;
    for action in [
        RemoveAction::SetMode { photo, mode: RemoveMode::Fill },
        RemoveAction::SetBrush { photo, field: lightcraft_workspace_api::edit::SpotField::Size, value: 25.0 },
        RemoveAction::SetVisualizeSpots { photo, on: true },
        RemoveAction::SetThreshold { photo, value: 70.0 },
    ] {
        assert!(commands(&s, &action).unwrap().is_empty(), "UI-only preferences validate the active photo");
    }
    assert_eq!(commands(&s, &RemoveAction::FindDust { photo }).unwrap(), vec![("spot.findDust", json!({}))]);
    assert_eq!(commands(&s, &RemoveAction::RefreshSource { photo, index: 0 }).unwrap(), vec![("spot.refreshSource", json!({}))]);
    assert!(commands(&s, &RemoveAction::RefreshSource { photo, index: 1 }).is_err(), "a non-selected spot cannot refresh");
    assert!(commands(&s, &RemoveAction::DeleteSpot { photo, index: 1 }).is_err(), "a non-selected spot cannot delete");
    assert_eq!(commands(&s, &RemoveAction::DeleteSpot { photo, index: 0 }).unwrap(), vec![("spot.delete", json!({}))]);
    assert_eq!(
        commands(&s, &RemoveAction::DeleteAll { photo }).unwrap(),
        vec![("spot.delete", json!({"index":1})), ("spot.delete", json!({"index":0}))],
        "delete-all stays reverse-indexed"
    );
    assert_eq!(
        commands(&s, &RemoveAction::ToolOverlay(OverlayAction { photo, masking: false, mask_pins: true, mode: OverlayMode::Selected })).unwrap(),
        vec![("view.toolOverlay", json!({"mode":"selected"}))]
    );

    let edit = |phase, field, value, interaction| SpotEdit { photo, spot: 0, field, phase, value, interaction };
    let begin = commands(&s, &RemoveAction::Edit(edit(EditPhase::Begin, lightcraft_workspace_api::edit::SpotField::Feather, 64.0, None))).unwrap();
    assert_eq!(begin, vec![("develop.beginInteraction", json!({"label":"Feather"}))]);
    run_commands(&mut s, &begin);
    let serial = s.interaction_serial().unwrap();
    assert_eq!(
        commands(&s, &RemoveAction::Edit(edit(EditPhase::Live, lightcraft_workspace_api::edit::SpotField::Feather, 70.0, Some(serial)))).unwrap(),
        vec![("spot.update", json!({"feather":70.0}))]
    );
    assert_eq!(
        commands(&s, &RemoveAction::Edit(edit(EditPhase::Commit, lightcraft_workspace_api::edit::SpotField::Size, 125.0, Some(serial)))).unwrap(),
        vec![("spot.update", json!({"size":0.125})), ("develop.endInteraction", json!({}))]
    );
    assert_eq!(
        commands(&s, &RemoveAction::Edit(edit(EditPhase::Set, lightcraft_workspace_api::edit::SpotField::Opacity, 44.0, None))).unwrap(),
        vec![
            ("develop.beginInteraction", json!({"label":"Opacity"})),
            ("spot.update", json!({"opacity":44.0})),
            ("develop.endInteraction", json!({})),
        ]
    );
    assert_eq!(
        commands(&s, &RemoveAction::Edit(edit(EditPhase::Direct, lightcraft_workspace_api::edit::SpotField::Size, 999.0, None))).unwrap(),
        vec![("spot.update", json!({"size":0.25}))],
        "display values clamp to the slider range before conversion"
    );
    let stale_spot = SpotEdit { spot: 1, ..edit(EditPhase::Begin, lightcraft_workspace_api::edit::SpotField::Feather, 20.0, None) };
    assert!(commands(&s, &RemoveAction::Edit(stale_spot)).is_err(), "an edit for a non-selected spot is refused");
    let wrong_serial =
        SpotEdit { interaction: Some(serial + 99), ..edit(EditPhase::Commit, lightcraft_workspace_api::edit::SpotField::Feather, 20.0, None) };
    assert!(commands(&s, &RemoveAction::Edit(wrong_serial)).is_err());
    let cancel = SpotEdit { interaction: Some(serial), ..edit(EditPhase::Cancel, lightcraft_workspace_api::edit::SpotField::Feather, 20.0, None) };
    assert_eq!(commands(&s, &RemoveAction::Edit(cancel)).unwrap(), vec![("develop.cancelInteraction", json!({}))]);
    s.execute("develop.cancelInteraction", &json!({})).unwrap();
    assert!(commands(&s, &RemoveAction::Edit(stale_spot)).is_err());

    assert!(remove_runtime::commands(&s, &RemoveAction::FindDust { photo: foreign_library(photo) }).is_err());
    s.execute("spot.delete", &json!({})).unwrap();
    assert!(commands(&s, &RemoveAction::Edit(edit(EditPhase::Direct, lightcraft_workspace_api::edit::SpotField::Feather, 20.0, None))).is_err());
}

fn add_eyes(s: &mut Session) {
    for (x, pet) in [(0.25, false), (0.65, true)] {
        s.execute("redeye.add", &json!({"center":[x,0.4],"rx":0.03,"ry":0.02,"pet":pet})).unwrap();
    }
}

fn eye_state(selected: usize) -> eye_runtime::State {
    eye_runtime::State { pet_mode: false, selected }
}

#[test]
fn red_eye_cache_tracks_owner_geometry_catchlight_and_staleness() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    add_eyes(&mut s);
    let photo = photo_ref(&s);
    let mut cache = EyeCache::default();
    let state = eye_state(1);

    let first = cache.read(&s, photo, state).unwrap();
    assert_eq!((first.photo, first.count, first.selected.as_ref().map(|s| s.owner.index)), (photo, 2, Some(1)));
    let selected = first.selected.as_ref().unwrap();
    assert!(selected.owner.pet);
    assert!(!selected.catchlight);
    assert_eq!(selected.pupil.parameter.id, "redEye.pupilSize");
    assert_eq!(selected.pupil.control.as_deref(), Some("redEye.1.pupilSize"));
    assert_eq!(selected.darken.parameter.id, "redEye.darken");
    assert_eq!(selected.darken.control.as_deref(), Some("redEye.1.darken"));
    assert!(Arc::ptr_eq(&first, &cache.read(&s, photo, state).unwrap()));
    assert!(cache.read(&s, foreign_library(photo), state).is_none());

    let other_eye = cache.read(&s, photo, eye_state(0)).unwrap();
    assert!(!Arc::ptr_eq(&first, &other_eye));
    assert!(!other_eye.selected.as_ref().unwrap().owner.pet);
    assert_eq!(other_eye.selected.as_ref().unwrap().pupil.control.as_deref(), Some("redEye.0.pupilSize"));

    run_commands(&mut s, &[("redeye.catchlight", json!({"index":1,"on":true}))]);
    let caught = cache.read(&s, photo, state).unwrap();
    assert!(!Arc::ptr_eq(&first, &caught));
    assert!(caught.selected.as_ref().unwrap().catchlight);

    s.execute("redeye.add", &json!({"center":[0.8,0.5],"rx":0.02,"ry":0.02,"pet":true})).unwrap();
    let updated = cache.read(&s, photo, state).unwrap();
    assert_eq!(updated.count, 3);
    assert!(!Arc::ptr_eq(&caught, &updated));

    s.execute("library.select", &json!({"ids":[ids[1]],"active":ids[1]})).unwrap();
    let inactive = cache.read(&s, photo, state).unwrap();
    assert!(!inactive.active, "a retained snapshot marks the inactive photo");
    assert!(cache.read(&s, foreign_library(photo), state).is_none());
}

#[test]
fn red_eye_commands_index_fields_interactions_catchlight_and_deletes() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    add_eyes(&mut s);
    let photo = photo_ref(&s);
    let mut cache = EyeCache::default();
    let first = cache.read(&s, photo, eye_state(1)).unwrap();
    let owner = first.selected.as_ref().unwrap().owner;

    let commands = eye_runtime::commands;
    assert!(commands(&s, &EyeAction::SetPet { photo, pet: true }).unwrap().is_empty());
    let edit = |phase, field, value, interaction| eye_api::Edit { photo, owner, field, phase, value, interaction };
    assert_eq!(
        commands(&s, &EyeAction::Edit(edit(EditPhase::Set, EyeField::PupilSize, 83.0, None))).unwrap(),
        vec![
            ("develop.beginInteraction", json!({"label":"Pupil Size"})),
            ("develop.set", json!({"control":"redEye.1.pupilSize","value":83.0})),
            ("develop.endInteraction", json!({})),
        ]
    );
    assert_eq!(
        commands(&s, &EyeAction::Edit(edit(EditPhase::Direct, EyeField::Darken, 44.0, None))).unwrap(),
        vec![("develop.set", json!({"control":"redEye.1.darken","value":44.0}))]
    );
    let begin = commands(&s, &EyeAction::Edit(edit(EditPhase::Begin, EyeField::PupilSize, 50.0, None))).unwrap();
    assert_eq!(begin, vec![("develop.beginInteraction", json!({"label":"Pupil Size"}))]);
    run_commands(&mut s, &begin);
    let serial = s.interaction_serial().unwrap();
    assert_eq!(
        commands(&s, &EyeAction::Edit(edit(EditPhase::Live, EyeField::PupilSize, 71.0, Some(serial)))).unwrap(),
        vec![("develop.set", json!({"control":"redEye.1.pupilSize","value":71.0}))]
    );
    assert_eq!(
        commands(&s, &EyeAction::Edit(edit(EditPhase::Commit, EyeField::PupilSize, 72.0, Some(serial)))).unwrap(),
        vec![("develop.set", json!({"control":"redEye.1.pupilSize","value":72.0})), ("develop.endInteraction", json!({})),]
    );
    assert_eq!(
        commands(&s, &EyeAction::Edit(edit(EditPhase::End, EyeField::PupilSize, 50.0, Some(serial)))).unwrap(),
        vec![("develop.endInteraction", json!({}))]
    );
    assert_eq!(
        commands(&s, &EyeAction::Edit(edit(EditPhase::Cancel, EyeField::PupilSize, 50.0, Some(serial)))).unwrap(),
        vec![("develop.cancelInteraction", json!({}))]
    );
    s.execute("develop.cancelInteraction", &json!({})).unwrap();
    assert!(commands(&s, &EyeAction::Edit(edit(EditPhase::Commit, EyeField::PupilSize, 72.0, Some(serial)))).is_err());

    assert_eq!(
        commands(&s, &EyeAction::SetCatchlight { photo, index: 1, pet: true, on: false }).unwrap(),
        vec![("redeye.catchlight", json!({"index":1,"on":false}))]
    );
    assert!(commands(&s, &EyeAction::SetCatchlight { photo, index: 1, pet: false, on: false }).is_err());
    assert!(commands(&s, &EyeAction::SetCatchlight { photo, index: 0, pet: true, on: false }).is_err());
    assert_eq!(commands(&s, &EyeAction::Delete { photo, index: 1 }).unwrap(), vec![("redeye.delete", json!({"index":1}))]);
    assert!(commands(&s, &EyeAction::Delete { photo, index: 2 }).is_err());
    assert_eq!(
        commands(&s, &EyeAction::DeleteAll { photo }).unwrap(),
        vec![("redeye.delete", json!({"index":1})), ("redeye.delete", json!({"index":0}))],
        "delete-all stays reverse-indexed"
    );
}

#[test]
fn red_eye_commands_reject_stale_owner_and_library_selection() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    add_eyes(&mut s);
    let photo = photo_ref(&s);
    let mut cache = EyeCache::default();
    let state = eye_state(1);
    let first = cache.read(&s, photo, state).unwrap();
    let owner = first.selected.as_ref().unwrap().owner;
    let edit = |phase, field, value, interaction| eye_api::Edit { photo, owner, field, phase, value, interaction };
    let commands = eye_runtime::commands;
    s.execute("redeye.add", &json!({"center":[0.8,0.5],"rx":0.02,"ry":0.02,"pet":true})).unwrap();
    assert!(commands(&s, &EyeAction::Edit(edit(EditPhase::Direct, EyeField::Darken, 30.0, None))).is_err(), "count changes stale the owner");

    s.execute("library.select", &json!({"ids":[ids[1]],"active":ids[1]})).unwrap();
    assert!(commands(&s, &EyeAction::SetPet { photo, pet: true }).is_err());
    assert!(commands(&s, &EyeAction::Edit(edit(EditPhase::Direct, EyeField::Darken, 30.0, None))).is_err());
    let inactive = cache.read(&s, photo, state).unwrap();
    assert!(!inactive.active, "a retained snapshot marks the inactive photo");
    assert!(cache.read(&s, foreign_library(photo), state).is_none());
}

#[test]
fn tool_overlay_cache_validates_owner_parent_and_command_boundaries() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    let photo = photo_ref(&s);
    let mut cache = OverlayCache::default();
    let state = overlay_runtime::State { owner: Some(photo), masking: false, mask_pins: false, mode: OverlayMode::Auto };

    let first = cache.read(&s, state).unwrap();
    assert_eq!((first.owner, first.mode, first.masking, first.mask_pins), (Some(photo), OverlayMode::Auto, false, false));
    assert!(first.eligible());
    assert!(Arc::ptr_eq(&first, &cache.read(&s, state).unwrap()));

    let masked_off = overlay_runtime::State { masking: true, mask_pins: false, mode: OverlayMode::Always, ..state };
    let masked_view = cache.read(&s, masked_off).unwrap();
    assert!(!Arc::ptr_eq(&first, &masked_view));
    assert!(!masked_view.eligible(), "Masking without pins disables the shared overlay preference");
    let masked_on = overlay_runtime::State { mask_pins: true, ..masked_off };
    assert!(cache.read(&s, masked_on).unwrap().eligible());

    let no_owner = overlay_runtime::State { owner: None, ..state };
    assert!(cache.read(&s, no_owner).is_none(), "a selected photo owns no ownerless overlay state");
    let other = PhotoRef { id: ids[1].0, ..photo };
    let inactive_owner = overlay_runtime::State { owner: Some(other), ..state };
    assert!(cache.read(&s, inactive_owner).is_none());
    assert!(overlay_runtime::read(&s, overlay_runtime::State { owner: Some(foreign_library(photo)), ..state }).is_none());

    for mode in OverlayMode::ALL {
        assert_eq!(OverlayMode::parse(mode.name()), Some(mode));
        assert_eq!(mode.next().next().next().next(), mode);
    }
    assert_eq!(OverlayMode::parse(" ALWAYS "), Some(OverlayMode::Always));
    assert_eq!(OverlayMode::parse("bogus"), None);
    let action = |masking, mask_pins, mode| OverlayAction { photo, masking, mask_pins, mode };
    for mode in OverlayMode::ALL {
        assert_eq!(
            overlay_runtime::commands(&s, &action(false, false, mode)).unwrap(),
            vec![("view.toolOverlay", json!({"mode": mode.name()}))],
            "Remove allows every explicit mode"
        );
        assert_eq!(
            overlay_runtime::commands(&s, &action(true, true, mode)).unwrap(),
            vec![("view.toolOverlay", json!({"mode": mode.name()}))],
            "Masking with pins allows every explicit mode"
        );
    }
    assert!(overlay_runtime::commands(&s, &action(true, false, OverlayMode::Auto)).is_err());
    assert!(overlay_runtime::commands(&s, &OverlayAction { photo: foreign_library(photo), ..action(false, false, OverlayMode::Auto) }).is_err());
    s.execute("library.select", &json!({"ids":[ids[1]],"active":ids[1]})).unwrap();
    assert!(overlay_runtime::commands(&s, &action(false, false, OverlayMode::Never)).is_err(), "a stale photo cannot change the preference");
    assert!(cache.read(&s, state).is_none(), "moving the active photo invalidates the owner");
}

#[test]
fn retouch_commands_reject_foreign_libraries_across_all_four_surfaces() {
    let mut s = Session::with_demo();
    add_spots(&mut s);
    add_eyes(&mut s);
    let photo = photo_ref(&s);
    let foreign = foreign_library(photo);

    assert!(crop_runtime::commands(&s, &CropAction::Reset { photo: foreign }).is_err());
    assert!(eye_runtime::commands(&s, &EyeAction::SetPet { photo: foreign, pet: true }).is_err());
    assert!(remove_runtime::commands(&s, &RemoveAction::FindDust { photo: foreign }).is_err());
    assert!(overlay_runtime::commands(&s, &OverlayAction { photo: foreign, masking: false, mask_pins: true, mode: OverlayMode::Never }).is_err());

    let other = Session::with_demo();
    let other_photo = photos::key(&other, other.active().unwrap());
    assert_ne!(other_photo.library, photo.library);
    assert!(crop_runtime::commands(&other, &CropAction::Reset { photo }).is_err());
    assert!(eye_runtime::commands(&other, &EyeAction::SetPet { photo, pet: true }).is_err());
    assert!(remove_runtime::commands(&other, &RemoveAction::FindDust { photo }).is_err());
    assert!(overlay_runtime::commands(&other, &OverlayAction { photo, masking: false, mask_pins: true, mode: OverlayMode::Never }).is_err());
}
