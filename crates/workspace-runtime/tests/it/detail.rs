//! Detail canvas snapshots, identity checks and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    Flag, PhotoRef,
    crop::{CropGeometry, CropOverlay, CropStyle},
    detail::{
        InteractionOwner, Point,
        crop::{CropState, CropTool, Guide, Intent as CropIntent},
        info::{InfoSnapshot, InfoState, Intent as InfoIntent, selected_lines},
        point_pick::{Intent as PickIntent, POINT_PICKERS, Picker, Space, initial_cursor, step_cursor, visible_bounds},
    },
    geometry::Rect,
    settings::{InfoOverlay as LoupeOverlay, LoupeInfo, LoupeInfoField},
};
use lightcraft_workspace_runtime::detail::{
    crop::{self as crop_runtime, Cache as CropCache},
    info as info_runtime, point_pick as pick_runtime,
};
use serde_json::{Value, json};

fn active(s: &Session) -> PhotoRef {
    let id = s.active().expect("an active photo");
    PhotoRef { library: s.library_generation(), id: id.0 }
}

fn selected_pair() -> (Session, PhotoRef, PhotoRef) {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).expect("two photos selected");
    let library = s.library_generation();
    (s, PhotoRef { library, id: ids[0].0 }, PhotoRef { library, id: ids[1].0 })
}

fn foreign_library(photo: PhotoRef) -> PhotoRef {
    PhotoRef { library: photo.library + 1, ..photo }
}

fn run(s: &mut Session, commands: Vec<(&'static str, Value)>) -> Value {
    let mut result = Value::Null;
    for (id, params) in commands {
        result = s.execute(id, &params).unwrap_or_else(|e| panic!("{id} failed: {e}"));
    }
    result
}

#[test]
fn detail_crop_snapshots_cache_and_identity_rejections() {
    let (mut s, photo, other) = selected_pair();
    let preview = CropGeometry { rect: [0.1, 0.2, 0.8, 0.7], angle: 4.25 };
    let state = CropState {
        tool: CropTool::Crop,
        style: CropStyle::Lightroom,
        overlay: CropOverlay::Grid,
        overlay_orientation: 2,
        pan: [0.125, -0.25],
        selected_guide: Some(9),
        preview: Some(preview),
        size: Some("123 × 456 px".into()),
    };
    let snapshot = crop_runtime::read(&s, photo, state.clone()).expect("crop snapshot");
    assert_eq!(snapshot.photo, photo);
    assert_eq!(snapshot.library_generation, s.library_generation());
    assert_eq!(snapshot.revision, s.catalog.revision);
    assert_eq!(snapshot.geometry, preview);
    assert_ne!(snapshot.stored_geometry, preview, "the preview is not the stored crop");
    assert_eq!(
        (snapshot.tool, snapshot.style, snapshot.overlay, snapshot.overlay_orientation),
        (CropTool::Crop, CropStyle::Lightroom, CropOverlay::Grid, 2)
    );
    assert_eq!(snapshot.pan, state.pan);
    assert_eq!(snapshot.selected_guide, None, "a stale guide index is not exposed");
    assert_eq!(snapshot.size.as_deref(), Some("123 × 456 px"));
    assert_eq!(snapshot.angle_label, "+4.25°");

    let mut cache = CropCache::default();
    let cached = cache.read(&s, photo, state.clone()).expect("cached crop");
    assert!(Arc::ptr_eq(&cached, &cache.read(&s, photo, state.clone()).expect("cache hit")));
    assert!(cache.read(&s, foreign_library(photo), state.clone()).is_none());
    assert!(crop_runtime::read(&s, foreign_library(photo), state.clone()).is_none());
    assert!(crop_runtime::read(&s, PhotoRef { id: 999_999, ..photo }, state.clone()).is_none());

    let switched = CropState { tool: CropTool::Straighten, ..state.clone() };
    let rebuilt = cache.read(&s, photo, switched).expect("state change rebuilds");
    assert!(!Arc::ptr_eq(&cached, &rebuilt));
    assert_eq!(rebuilt.tool, CropTool::Straighten);

    let before = cache.read(&s, photo, state.clone()).expect("current snapshot");
    s.execute("crop.straighten", &json!({"angle": 3.5})).expect("angle change");
    let after = cache.read(&s, photo, state).expect("revision rebuilds");
    assert!(!Arc::ptr_eq(&before, &after));
    assert!((after.stored_geometry.angle - 3.5).abs() < 1e-9);

    let stray = crop_runtime::read(&s, other, CropState::default()).expect("another catalog photo still resolves");
    assert_eq!(stray.photo, other);
}

#[test]
fn detail_crop_and_guided_upright_commands_validate_the_live_gesture() {
    let (mut s, photo, other) = selected_pair();
    let start = CropGeometry { rect: [0.2, 0.3, 0.8, 0.7], angle: 2.5 };

    assert_eq!(
        crop_runtime::commands(&s, &CropIntent::Begin { photo, label: "Crop" }).expect("begin"),
        vec![("develop.beginInteraction", json!({"label":"Crop"}))]
    );
    assert!(crop_runtime::commands(&s, &CropIntent::Begin { photo, label: "Other" }).is_err());
    assert!(crop_runtime::commands(&s, &CropIntent::Begin { photo: foreign_library(photo), label: "Crop" }).is_err());
    let begin = crop_runtime::commands(&s, &CropIntent::Begin { photo, label: "Crop" }).expect("begin");
    let serial = run(&mut s, begin).get("interaction").and_then(Value::as_u64).expect("serial");
    let owner = InteractionOwner { photo, serial };

    assert_eq!(
        crop_runtime::commands(
            &s,
            &CropIntent::Drag { photo, owner, handle: 8, from: Point::new(0.5, 0.5), to: Point::new(0.4, 0.55), start, keep_ratio: true }
        )
        .expect("drag"),
        vec![("crop.drag", json!({"handle":8,"from":[0.5,0.5],"to":[0.4,0.55],"start":[0.2,0.3,0.8,0.7],"keepRatio":true,"interaction":serial}))]
    );
    assert_eq!(
        crop_runtime::commands(&s, &CropIntent::NewBox { photo, owner, from: Point::new(0.2, 0.2), to: Point::new(0.7, 0.7), keep_ratio: false })
            .expect("new box"),
        vec![("crop.box", json!({"from":[0.2,0.2],"to":[0.7,0.7],"keepRatio":false,"interaction":serial}))]
    );
    assert_eq!(
        crop_runtime::commands(&s, &CropIntent::Straighten { photo, owner, angle: 12.346, from: start }).expect("straighten"),
        vec![("crop.straighten", json!({"angle":12.35,"from":{"rect":[0.2,0.3,0.8,0.7],"angle":2.5},"interaction":serial}))]
    );
    assert!(
        crop_runtime::commands(
            &s,
            &CropIntent::Drag { photo, owner, handle: 9, from: Point::new(0.5, 0.5), to: Point::new(0.4, 0.5), start, keep_ratio: false }
        )
        .is_err()
    );
    assert!(
        crop_runtime::commands(
            &s,
            &CropIntent::Drag { photo, owner, handle: 0, from: Point::new(f64::NAN, 0.5), to: Point::new(0.4, 0.5), start, keep_ratio: false }
        )
        .is_err()
    );
    assert!(
        crop_runtime::commands(
            &s,
            &CropIntent::NewBox { photo: other, owner, from: Point::new(0.2, 0.2), to: Point::new(0.7, 0.7), keep_ratio: false }
        )
        .is_err()
    );
    assert!(
        crop_runtime::commands(&s, &CropIntent::Straighten { photo, owner: InteractionOwner { photo: other, serial }, angle: 1.0, from: start })
            .is_err()
    );

    assert_eq!(
        crop_runtime::commands(&s, &CropIntent::End { photo, owner }).expect("end"),
        vec![("develop.endInteraction", json!({"interaction":serial}))]
    );
    let end = crop_runtime::commands(&s, &CropIntent::End { photo, owner }).expect("end");
    run(&mut s, end);
    assert!(
        crop_runtime::commands(
            &s,
            &CropIntent::Drag { photo, owner, handle: 0, from: Point::new(0.5, 0.5), to: Point::new(0.6, 0.6), start, keep_ratio: false }
        )
        .is_err()
    );
    assert!(crop_runtime::commands(&s, &CropIntent::End { photo, owner }).is_err());

    let begin = crop_runtime::commands(&s, &CropIntent::Begin { photo, label: "Crop" }).expect("begin");
    let first = run(&mut s, begin).get("interaction").and_then(Value::as_u64).expect("serial");
    let first_owner = InteractionOwner { photo, serial: first };
    s.execute("develop.beginInteraction", &json!({"label":"Other"})).expect("replacement");
    assert!(
        crop_runtime::commands(
            &s,
            &CropIntent::Drag {
                photo,
                owner: first_owner,
                handle: 0,
                from: Point::new(0.5, 0.5),
                to: Point::new(0.6, 0.6),
                start,
                keep_ratio: false
            }
        )
        .is_err()
    );
    assert!(crop_runtime::commands(&s, &CropIntent::End { photo, owner: first_owner }).is_err());
    assert!(crop_runtime::commands(&s, &CropIntent::Cancel { photo, owner: first_owner }).is_err());

    let current = InteractionOwner { photo, serial: s.interaction_serial().expect("replacement serial") };
    assert_eq!(
        crop_runtime::commands(&s, &CropIntent::Cancel { photo, owner: current }).expect("cancel"),
        vec![("develop.cancelInteraction", json!({"interaction":current.serial}))]
    );
    let cancel = crop_runtime::commands(&s, &CropIntent::Cancel { photo, owner: current }).expect("cancel");
    run(&mut s, cancel);

    assert_eq!(
        crop_runtime::commands(&s, &CropIntent::StraightenLine { photo, angle: -12.346 }).expect("straighten line"),
        vec![("crop.straighten", json!({"angle":-12.35}))]
    );
    assert!(crop_runtime::commands(&s, &CropIntent::StraightenLine { photo: foreign_library(photo), angle: 1.0 }).is_err());
    assert_eq!(crop_runtime::commands(&s, &CropIntent::AutoStraighten { photo }).expect("auto"), vec![("crop.autoStraighten", json!({}))]);
    assert_eq!(crop_runtime::commands(&s, &CropIntent::Confirm { photo }).expect("confirm"), vec![("tool.done", json!({}))]);
    assert!(crop_runtime::commands(&s, &CropIntent::Confirm { photo: other }).is_err());
    assert_eq!(crop_runtime::commands(&s, &CropIntent::CycleRotationPointer { photo }).expect("pointer"), Vec::new());
    assert!(crop_runtime::commands(&s, &CropIntent::CycleRotationPointer { photo: foreign_library(photo) }).is_err());
}

#[test]
fn detail_guided_upright_snapshots_and_guide_commands() {
    let (mut s, photo, other) = selected_pair();
    let guide_a = Guide::new(Point::new(0.2, 0.3), Point::new(0.8, 0.3));
    let guide_b = Guide::new(Point::new(0.2, 0.7), Point::new(0.8, 0.7));
    assert!(crop_runtime::commands(&s, &CropIntent::SelectGuide { photo, index: Some(0) }).is_err(), "no guide exists yet");
    assert_eq!(
        crop_runtime::commands(&s, &CropIntent::SetGuides { photo, guides: vec![guide_a, guide_b], add: false }).expect("set guides"),
        vec![("geometry.guides", json!({"guides":[[0.2,0.3,0.8,0.3],[0.2,0.7,0.8,0.7]]}))]
    );
    let set_guides = crop_runtime::commands(&s, &CropIntent::SetGuides { photo, guides: vec![guide_a, guide_b], add: false }).expect("set guides");
    run(&mut s, set_guides);
    assert!(
        crop_runtime::commands(
            &s,
            &CropIntent::SetGuides { photo, guides: vec![Guide::new(Point::new(f64::NAN, 0.0), Point::new(1.0, 1.0))], add: false }
        )
        .is_err()
    );
    assert!(crop_runtime::commands(&s, &CropIntent::SetGuides { photo: other, guides: vec![guide_a], add: true }).is_err());

    assert_eq!(crop_runtime::commands(&s, &CropIntent::SelectGuide { photo, index: Some(1) }).expect("valid guide"), Vec::new());
    assert!(crop_runtime::commands(&s, &CropIntent::SelectGuide { photo, index: Some(2) }).is_err());
    let moved = Guide::new(Point::new(0.25, 0.35), Point::new(0.75, 0.35));
    assert_eq!(
        crop_runtime::commands(&s, &CropIntent::MoveGuide { photo, index: 0, end: 1, guide: moved }).expect("move guide"),
        vec![("geometry.guides", json!({"guides":[[0.25,0.35,0.75,0.35],[0.2,0.7,0.8,0.7]]}))]
    );
    assert!(crop_runtime::commands(&s, &CropIntent::MoveGuide { photo, index: 2, end: 0, guide: moved }).is_err());
    assert!(crop_runtime::commands(&s, &CropIntent::MoveGuide { photo, index: 0, end: 2, guide: moved }).is_err());
    assert!(
        crop_runtime::commands(
            &s,
            &CropIntent::MoveGuide { photo, index: 0, end: 0, guide: Guide::new(Point::new(0.0, f64::INFINITY), Point::new(1.0, 1.0)) }
        )
        .is_err()
    );
    assert_eq!(
        crop_runtime::commands(&s, &CropIntent::DeleteGuide { photo, index: 0 }).expect("delete guide"),
        vec![("geometry.guides", json!({"guides":[[0.2,0.7,0.8,0.7]]}))]
    );
    assert!(crop_runtime::commands(&s, &CropIntent::DeleteGuide { photo, index: 3 }).is_err());
    assert!(crop_runtime::commands(&s, &CropIntent::DeleteGuide { photo: other, index: 0 }).is_err());

    let added = Guide::new(Point::new(0.1, 0.5), Point::new(0.9, 0.5));
    assert_eq!(
        crop_runtime::commands(&s, &CropIntent::SetGuides { photo, guides: vec![added], add: true }).expect("add guide"),
        vec![("geometry.guides", json!({"guides":[[0.1,0.5,0.9,0.5]],"add":true}))]
    );
    let state = CropState { tool: CropTool::GuidedUpright, selected_guide: Some(1), ..Default::default() };
    let snapshot = crop_runtime::read(&s, photo, state).expect("guided snapshot");
    assert_eq!(snapshot.tool, CropTool::GuidedUpright);
    assert_eq!(snapshot.guides, vec![guide_a, guide_b]);
    assert_eq!(snapshot.selected_guide, Some(1));
    assert_eq!(crop_runtime::guided_tool(), CropTool::GuidedUpright);
    assert!((crop_runtime::shown_angle(&CropGeometry { rect: [0.0; 4], angle: 4.0 }, true, false) + 4.0).abs() < 1e-9);
}

#[test]
fn detail_info_focus_point_and_readout_snapshots() {
    let mut s = Session::with_demo();
    let focus_id = s.catalog.photos().find(|p| p.meta.focus.is_some()).map(|p| p.id).expect("a demo photo has a focus point");
    let other_id = s.catalog.photos().map(|p| p.id).find(|id| *id != focus_id).expect("a second photo");
    s.execute("library.select", &json!({"ids":[focus_id]})).expect("focus photo selected");
    let photo = active(&s);
    let catalog_photo = s.catalog.photo(focus_id).expect("photo").as_ref().clone();
    let state = InfoState {
        overlay: LoupeOverlay::Basic,
        loupe: LoupeInfo {
            info1: [LoupeInfoField::FileName, LoupeInfoField::Dimensions, LoupeInfoField::Exposure],
            info2: [LoupeInfoField::CaptureDate, LoupeInfoField::CameraAndLens, LoupeInfoField::None],
            briefly: LoupeOverlay::Exposure,
        },
        soft_proof: true,
        ..Default::default()
    };
    let snapshot = assert_info_snapshot(&s, &catalog_photo, photo, &state);
    assert_updated_info_snapshot(&mut s, focus_id, &catalog_photo, photo, &state);

    let mut brief = state.clone();
    brief.overlay = LoupeOverlay::Off;
    brief.brief_shown = true;
    assert_eq!(selected_lines(&snapshot, &brief), snapshot.info2);
    assert!(selected_lines(&snapshot, &InfoState::default()).is_empty());

    assert_info_commands(&s, photo, other_id, &state);
}

fn assert_info_snapshot(s: &Session, catalog_photo: &lightcraft_engine::catalog::Photo, photo: PhotoRef, state: &InfoState) -> InfoSnapshot {
    let snapshot = info_runtime::snapshot(s, photo, state).expect("info snapshot");
    assert_eq!(snapshot.photo, photo);
    assert_eq!(snapshot.library_generation, s.library_generation());
    assert_eq!(snapshot.revision, s.catalog.revision);
    assert_eq!(snapshot.file_name, catalog_photo.file_name);
    assert_eq!(snapshot.format, catalog_photo.format.trim());
    assert_eq!(snapshot.camera, catalog_photo.meta.camera);
    assert_eq!(snapshot.camera_name, catalog_photo.meta.camera_name().unwrap_or_default());
    assert!(snapshot.exposure_parts.iter().any(|p| p.ends_with(" s")));
    assert!(snapshot.info1.iter().any(|line| line.contains('×')));
    assert_eq!(snapshot.rating, catalog_photo.rating);
    assert_eq!(
        snapshot.flag,
        match catalog_photo.flag {
            lightcraft_engine::catalog::Flag::Pick => Flag::Pick,
            lightcraft_engine::catalog::Flag::Reject => Flag::Reject,
            lightcraft_engine::catalog::Flag::None => Flag::None,
        }
    );
    assert!(snapshot.soft_proof);
    assert!(!snapshot.vignette);
    let focus = snapshot.focus_box.expect("catalog focus point");
    assert!(focus.width() > 0.0 && focus.height() > 0.0);
    assert!(focus.contains(focus.center()));
    assert_eq!(Some(focus), info_runtime::focus_box(catalog_photo));
    assert!(snapshot.info2.len() <= 2);
    snapshot
}

fn assert_updated_info_snapshot(
    s: &mut Session,
    focus_id: lightcraft_engine::catalog::PhotoId,
    catalog_photo: &lightcraft_engine::catalog::Photo,
    photo: PhotoRef,
    state: &InfoState,
) {
    s.execute("develop.set", &json!({"control":"vignette.amount","value":-24.0})).expect("vignette");
    s.execute("library.filter", &json!({"text":"x"})).expect("filter");
    let updated = info_runtime::snapshot(s, photo, state).expect("updated snapshot");
    assert!(updated.vignette);
    assert!(!updated.filters.is_empty(), "the active filter is represented");
    let develop = s.develop_of(focus_id).expect("develop settings");
    let mut altered = catalog_photo.clone();
    altered.rating = 5;
    altered.flag = lightcraft_engine::catalog::Flag::Reject;
    altered.preview_only = Some("Nikon High Efficiency NEF (test)".into());
    let from_photo = info_runtime::snapshot_for(s, &altered, &develop, state).expect("host snapshot");
    assert_eq!(from_photo.rating, 5);
    assert_eq!(from_photo.flag, Flag::Reject);
    assert_eq!(from_photo.preview_only.as_deref(), Some("Nikon High Efficiency NEF (test)"));
    assert_eq!(from_photo.file_name, altered.file_name);
}

fn assert_info_commands(s: &Session, photo: PhotoRef, other_id: lightcraft_engine::catalog::PhotoId, state: &InfoState) {
    assert_eq!(
        info_runtime::commands(s, &InfoIntent::ClearFilters { library: s.library_generation() }).expect("clear"),
        vec![("library.clearFilter", json!({}))]
    );
    assert!(info_runtime::commands(s, &InfoIntent::ClearFilters { library: s.library_generation() + 1 }).is_err());
    assert_eq!(info_runtime::commands(s, &InfoIntent::OpenCameraInfo { photo }).expect("camera"), Vec::new());
    assert!(info_runtime::commands(s, &InfoIntent::OpenCameraInfo { photo: foreign_library(photo) }).is_err());
    let other = PhotoRef { library: s.library_generation(), id: other_id.0 };
    assert!(info_runtime::commands(s, &InfoIntent::OpenCameraInfo { photo: other }).is_err());
    assert!(info_runtime::snapshot(s, foreign_library(photo), state).is_none());
}

#[test]
fn detail_point_pickers_metadata_bounds_and_commands_validate_identity() {
    assert_picker_metadata();
    assert_picker_bounds();
    let (s, photo, other) = selected_pair();
    assert_picker_snapshot(&s, photo);
    assert_picker_commands(&s, photo, other);
    assert_picker_results();
}

fn assert_picker_metadata() {
    assert_eq!(
        POINT_PICKERS.map(|m| (m.picker, m.tool, m.button, m.button_id, m.cursor, m.space)),
        [
            (Picker::WhiteBalance, "wbPicker", "wbPicker", "icon:wbPicker", "White Balance selector point", Space::Photo),
            (Picker::MixerNeutral, "mixerPicker", "mixerPicker", "icon:mixerPicker", "Channel Mixer neutral pick point", Space::Photo),
            (Picker::PointColor, "pointColor", "pointColorPicker", "icon:pointColorPicker", "Point Color sample point", Space::Corrected),
            (Picker::NegativeBase, "negBase", "negBase", "icon:negBase", "Film Base selector point", Space::Mask),
            (Picker::NegativeGray, "negGray", "negGray", "icon:negGray", "Gray Point selector point", Space::Mask),
        ]
    );
    for meta in POINT_PICKERS {
        assert_eq!(Picker::from_tool(meta.tool), Some(meta.picker));
        assert_eq!(meta.picker.tool(), meta.tool);
        assert_eq!(meta.picker.button(), meta.button);
        assert_eq!(meta.picker.button_id(), meta.button_id);
        assert_eq!(meta.picker.cursor(), meta.cursor);
        assert_eq!(meta.picker.space(), meta.space);
        assert_eq!(meta.picker.meta(), &meta);
    }
    assert_eq!(Picker::from_tool("unknown"), None);
}

fn assert_picker_bounds() {
    let shown = Rect::new(100.0, 50.0, 500.0, 350.0);
    let visible = Rect::new(100.0, 250.0, 500.0, 450.0);
    let bounds = visible_bounds(shown, visible).expect("visible intersection");
    assert!((bounds.min_x - 0.0).abs() < 1e-9 && (bounds.max_x - 1.0).abs() < 1e-9);
    assert!((bounds.min_y - 2.0 / 3.0).abs() < 1e-6 && (bounds.max_y - 1.0).abs() < 1e-9);
    let start = initial_cursor(shown, visible).expect("initial cursor");
    assert!((start.x - 0.5).abs() < 1e-9 && (start.y - 1.0).abs() < 1e-9, "the center is outside the visible part: {start:?}");
    let inside = Rect::new(200.0, 100.0, 400.0, 300.0);
    assert_eq!(initial_cursor(shown, inside), Some(Point::new(0.5, 0.5)));
    let clamped = step_cursor(Point::new(0.5, 0.5), (10.0, -10.0), bounds);
    assert!((clamped.x - 1.0).abs() < 1e-9 && (clamped.y - bounds.min_y).abs() < 1e-9);
    assert_eq!(step_cursor(Point::new(0.5, 0.9), (f64::NAN, 0.0), bounds), bounds.clamp(Point::new(0.5, 0.9)));
    assert_eq!(visible_bounds(Rect::ZERO, shown), None);
    assert_eq!(visible_bounds(shown, Rect::ZERO), None);
}

fn assert_picker_snapshot(s: &Session, photo: PhotoRef) {
    let picker_state = pick_runtime::read(s, Some(Picker::WhiteBalance)).expect("picker snapshot");
    assert_eq!(picker_state.photo, photo);
    assert_eq!(picker_state.library_generation, s.library_generation());
    assert_eq!(picker_state.revision, s.catalog.revision);
    assert_eq!(picker_state.picker, Some(Picker::WhiteBalance));
    assert_eq!(picker_state.point_colors, 0);
}

fn assert_picker_commands(s: &Session, photo: PhotoRef, other: PhotoRef) {
    let point = Point::new(0.25, 0.75);
    for (picker, command, params) in [
        (Picker::WhiteBalance, "develop.wbPick", json!({"x":0.25,"y":0.75})),
        (Picker::MixerNeutral, "develop.mixerNeutralPick", json!({"x":0.25,"y":0.75})),
        (Picker::PointColor, "pointColor.pick", json!({"x":0.25,"y":0.75})),
        (Picker::NegativeBase, "develop.negativePick", json!({"x":0.25,"y":0.75,"target":"base"})),
        (Picker::NegativeGray, "develop.negativePick", json!({"x":0.25,"y":0.75,"target":"gray"})),
    ] {
        assert_eq!(pick_runtime::commands(s, &PickIntent::Confirm { photo, picker, point }).expect("pick command"), vec![(command, params)]);
    }
    assert!(pick_runtime::commands(s, &PickIntent::Move { photo, picker: Picker::WhiteBalance, point }).expect("move").is_empty());
    assert!(pick_runtime::commands(s, &PickIntent::Cancel { photo, picker: Picker::WhiteBalance }).expect("cancel").is_empty());
    assert!(pick_runtime::commands(s, &PickIntent::Move { photo, picker: Picker::WhiteBalance, point: Point::new(f64::NAN, 0.5) }).is_err());
    assert!(pick_runtime::commands(s, &PickIntent::Confirm { photo, picker: Picker::WhiteBalance, point: Point::new(0.5, f64::INFINITY) }).is_err());
    assert!(pick_runtime::commands(s, &PickIntent::Confirm { photo: other, picker: Picker::WhiteBalance, point }).is_err());
    assert!(pick_runtime::commands(s, &PickIntent::Cancel { photo: foreign_library(photo), picker: Picker::WhiteBalance }).is_err());
}

fn assert_picker_results() {
    assert_eq!(pick_runtime::point_color_index(&json!({"index":2})), 2);
    assert_eq!(pick_runtime::point_color_index(&json!({})), 0);
    assert_eq!(pick_runtime::mixer_darker(&json!({"darker":0.25})), 0.25);
    assert!(pick_runtime::mixer_impossible(lightcraft_engine::pipeline::colorops::MIXER_IMPOSSIBLE_ERROR));
    assert!(!pick_runtime::mixer_impossible("another refusal"));
}
