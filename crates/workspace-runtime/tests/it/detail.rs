//! Detail canvas snapshots, identity checks and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::{Session, catalog::Op};
use lightcraft_workspace_api::{
    Flag, PhotoRef,
    crop::{CropGeometry, CropOverlay, CropStyle},
    detail::{
        Bounds, InteractionOwner, Point,
        brush::{BrushKind, Intent as BrushIntent, WheelDelta},
        crop::{CropState, CropTool, Guide, Intent as CropIntent},
        info::{InfoSnapshot, InfoState, Intent as InfoIntent, selected_lines},
        lens_blur::{BrushMode, BrushSettings, FocusEllipse, Intent as LensIntent},
        masks::{
            BrushStroke, EditableShape, GradientGeometry, GradientKind, Intent as MaskIntent, MaskOp, MaskShape, Orientation, RegionIntent,
            RegionKind,
        },
        point_pick::{Intent as PickIntent, POINT_PICKERS, Picker, Space, initial_cursor, step_cursor, visible_bounds},
        retouch::{Intent as RetouchIntent, SpotMode, SpotUpdate},
    },
    geometry::Rect,
    settings::{InfoOverlay as LoupeOverlay, LoupeInfo, LoupeInfoField},
};
use lightcraft_workspace_runtime::detail::{
    brush as brush_runtime,
    crop::{self as crop_runtime, Cache as CropCache},
    info as info_runtime, lens_blur as lens_runtime, masks as masks_runtime, point_pick as pick_runtime, retouch as retouch_runtime,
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

fn regions_session() -> (Session, PhotoRef, PhotoRef) {
    let (mut s, photo, other) = selected_pair();
    let id = s.active().expect("active photo");
    let mut meta = s.catalog.photo(id).expect("catalog photo").meta.clone();
    meta.regions = serde_json::from_value(json!([
        {"rect":{"x0":0.1,"y0":0.2,"x1":0.3,"y1":0.4},"kind":"Face","name":"Ana","description":null},
        {"rect":{"x0":0.5,"y0":0.2,"x1":0.7,"y1":0.5},"kind":"Pet","name":"Rex","description":"dog"},
        {"rect":{"x0":0.2,"y0":0.6,"x1":0.4,"y1":0.8},"kind":"Focus","name":null,"description":null}
    ]))
    .expect("regions");
    meta.focus = serde_json::from_value(json!({
        "rect":{"x0":0.4,"y0":0.4,"x1":0.5,"y1":0.5},
        "mode":"AF-C"
    }))
    .expect("focus");
    s.commit("setup regions", Op::SetMeta { id, meta: Box::new(meta) }).unwrap();
    (s, photo, other)
}

#[test]
fn detail_regions_snapshot_tracks_orientation_and_rejects_stale_photos() {
    let (s, photo, _) = regions_session();
    let id = s.active().expect("active photo");
    let regions = masks_runtime::read_regions(&s, photo, true).expect("region snapshot");
    assert_eq!(regions.photo, photo);
    assert_eq!(regions.library_generation, s.library_generation());
    assert_eq!(regions.revision, s.catalog.revision);
    assert_eq!(regions.orientation, Orientation::Normal);
    assert_eq!(regions.regions.iter().map(|r| r.kind).collect::<Vec<_>>(), [RegionKind::Face, RegionKind::Pet, RegionKind::Focus]);
    assert_eq!(regions.regions[0].name.as_deref(), Some("Ana"));
    assert_eq!(regions.regions[1].description.as_deref(), Some("dog"));
    assert_eq!(regions.regions[1].rect, Bounds::new(0.5, 0.2, 0.7, 0.5));
    assert_eq!(regions.focus_box, Some(Bounds::new(0.4, 0.4, 0.5, 0.5)));
    assert!(regions.movable);
    let rotated = masks_runtime::regions_for(&s, s.catalog.photo(id).expect("catalog photo"), lightcraft_geom::Orientation::Rotate90, false);
    assert_eq!(rotated.orientation, Orientation::Rotate90);
    assert!(!rotated.movable);
    assert!(masks_runtime::read_regions(&s, foreign_library(photo), true).is_none());
    assert!(masks_runtime::read_regions(&s, PhotoRef { id: 999_999, ..photo }, true).is_none());
}

#[test]
fn detail_region_commands_map_and_reject_stale_photos() {
    let (s, photo, other) = regions_session();
    assert_eq!(
        masks_runtime::region_commands(&s, &RegionIntent::Remove { photo, index: 1 }).unwrap(),
        vec![("photo.removeRegion", json!({"id": photo.id, "index": 1}))]
    );
    assert_eq!(
        masks_runtime::region_commands(&s, &RegionIntent::Resize { photo, index: 2, rect: Bounds::new(0.2, 0.3, 0.5, 0.6) }).unwrap(),
        vec![("photo.setRegion", json!({"id": photo.id, "index": 2, "rect": {"x0":0.2,"y0":0.3,"x1":0.5,"y1":0.6}}))]
    );
    assert_eq!(
        masks_runtime::region_commands(&s, &RegionIntent::Name { photo, index: 0, name: "Bea".into() }).unwrap(),
        vec![("faces.setName", json!({"id": photo.id, "index": 0, "name": "Bea"}))]
    );
    assert!(masks_runtime::region_commands(&s, &RegionIntent::SetUp { photo }).unwrap().is_empty());
    assert!(masks_runtime::region_commands(&s, &RegionIntent::Resize { photo, index: 0, rect: Bounds::new(f64::NAN, 0.0, 0.5, 0.5) }).is_err());
    assert!(masks_runtime::region_commands(&s, &RegionIntent::Remove { photo, index: 9 }).is_err());
    assert!(masks_runtime::region_commands(&s, &RegionIntent::Name { photo: other, index: 0, name: "X".into() }).is_err());
    assert!(masks_runtime::region_commands(&s, &RegionIntent::Name { photo: foreign_library(photo), index: 0, name: "X".into() }).is_err());
}

fn masks_session() -> (Session, PhotoRef, PhotoRef) {
    let (mut s, photo, other) = selected_pair();
    s.execute(
        "develop.merge",
        &json!({"settings": {"masks": [{
            "id": 7,
            "name": "Sky",
            "visible": true,
            "invert": false,
            "on_photo": true,
            "components": [
                {"name": "Line", "op": "add", "invert": false, "shape": {"kind": "linear", "start": {"x": 0.2, "y": 0.2}, "end": {"x": 0.2, "y": 0.8}}},
                {"name": "Sun", "op": "subtract", "invert": true, "shape": {"kind": "radial", "center": {"x": 0.7, "y": 0.3}, "rx": 0.1, "ry": 0.2, "angle": 15.0, "feather": 40.0, "invert": true}},
                {"name": "Brush", "op": "add", "invert": false, "shape": {"kind": "brush", "strokes": [{"points": [{"x": 0.4, "y": 0.4}, {"x": 0.5, "y": 0.5}], "size": 0.03, "feather": 50.0, "flow": 80.0, "density": 70.0, "erase": false, "auto_mask": true, "pressure": [0.5, 1.0]}]}},
                {"name": "Colour", "op": "add", "invert": false, "shape": {"kind": "colorRange", "samples": [[0.1, 0.2, 0.3]], "refine": 25.0}},
                {"name": "Object", "op": "add", "invert": false, "shape": {"kind": "object", "bounds": [0.1, 0.2, 0.6, 0.7], "hint": [{"x": 0.3, "y": 0.4}], "exclude": [{"x": 0.2, "y": 0.2}]}}
            ]
        }]}, "label": "Setup masks"})
    )
    .unwrap();
    (s, photo, other)
}

fn begin_mask_edit(s: &mut Session, photo: PhotoRef) -> InteractionOwner {
    let begin = masks_runtime::commands(s, &MaskIntent::BeginInteraction { photo, label: "Edit Mask" }).unwrap();
    assert_eq!(begin, vec![("develop.beginInteraction", json!({"label": "Edit Mask"}))]);
    let serial = run(s, begin)["interaction"].as_u64().expect("interaction serial");
    InteractionOwner { photo, serial }
}

#[test]
fn detail_masks_snapshot_maps_shapes_and_rejects_stale_photos() {
    let (s, photo, _) = masks_session();
    let masks = masks_runtime::read_masks(&s, photo).expect("mask snapshot");
    assert_eq!(masks.photo, photo);
    assert_eq!(masks.library_generation, s.library_generation());
    assert_eq!(masks.revision, s.catalog.revision);
    assert_eq!(masks.active, None);
    assert_eq!(masks.pending, None);
    assert_eq!(masks.masks.len(), 1);
    assert_eq!(masks.masks[0].id, 7);
    assert_eq!(masks.masks[0].components.len(), 5);
    assert_eq!(masks.masks[0].components[0].op, MaskOp::Add);
    assert_eq!(masks.masks[0].components[1].op, MaskOp::Subtract);
    assert!(masks.masks[0].components[1].invert);
    assert_eq!(masks.masks[0].components[0].shape, MaskShape::Linear { start: Point::new(0.2, 0.2), end: Point::new(0.2, 0.8) });
    assert!(
        matches!(masks.masks[0].components[1].shape, MaskShape::Radial { rx, ry, angle, .. } if (rx - 0.1).abs() < 1e-12 && (ry - 0.2).abs() < 1e-12 && (angle - 15.0).abs() < 1e-12)
    );
    assert!(matches!(&masks.masks[0].components[2].shape, MaskShape::Brush { strokes } if strokes.len() == 1 && strokes[0].pressure == [0.5, 1.0]));
    assert!(
        matches!(&masks.masks[0].components[3].shape, MaskShape::ColorRange { samples, refine } if samples.len() == 1 && (*refine - 25.0).abs() < 1e-12)
    );
    assert!(matches!(
        &masks.masks[0].components[4].shape,
        MaskShape::Object { bounds: Some(b), hint, exclude, .. }
            if *b == Bounds::new(0.1, 0.2, 0.6, 0.7) && hint == &[Point::new(0.3, 0.4)] && exclude == &[Point::new(0.2, 0.2)]
    ));
    assert!(masks_runtime::read_masks(&s, foreign_library(photo)).is_none());
}

#[test]
fn detail_mask_select_and_shape_update_validate_owner() {
    let (mut s, photo, other) = masks_session();
    assert_eq!(masks_runtime::commands(&s, &MaskIntent::Select { photo, id: Some(7) }).unwrap(), vec![("mask.select", json!({"id": 7}))]);
    assert!(masks_runtime::commands(&s, &MaskIntent::Select { photo, id: Some(99) }).is_err());
    assert!(masks_runtime::commands(&s, &MaskIntent::Select { photo: foreign_library(photo), id: Some(7) }).is_err());
    let select = masks_runtime::commands(&s, &MaskIntent::Select { photo, id: Some(7) }).unwrap();
    run(&mut s, select);

    let owner = begin_mask_edit(&mut s, photo);
    let serial = owner.serial;
    let shape = EditableShape::Radial { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.15, angle: 12.0, feather: 40.0, invert: false };
    let update =
        masks_runtime::commands(&s, &MaskIntent::UpdateShape { photo, owner: Some(owner), mask: 7, component: 1, shape: shape.clone() }).unwrap();
    assert_eq!(update.len(), 1);
    assert_eq!(update[0].0, "mask.update");
    assert_eq!(update[0].1["id"], json!(7));
    assert_eq!(update[0].1["component"], json!(1));
    assert_eq!(update[0].1["interaction"], json!(serial));
    assert_eq!(update[0].1["shape"]["kind"], json!("radial"));
    assert_eq!(update[0].1["shape"]["center"], json!({"x": 0.5, "y": 0.5}));
    run(&mut s, update);
    assert!(matches!(
        masks_runtime::read_masks(&s, photo).unwrap().masks[0].components[1].shape,
        MaskShape::Radial { rx, ry, angle, .. } if (rx - 0.2).abs() < 1e-12 && (ry - 0.15).abs() < 1e-12 && (angle - 12.0).abs() < 1e-12
    ));
    assert!(
        masks_runtime::commands(
            &s,
            &MaskIntent::UpdateShape {
                photo,
                owner: Some(InteractionOwner { serial: serial + 1, ..owner }),
                mask: 7,
                component: 1,
                shape: shape.clone(),
            }
        )
        .is_err()
    );
    assert!(
        masks_runtime::commands(&s, &MaskIntent::UpdateShape { photo: other, owner: Some(owner), mask: 7, component: 1, shape: shape.clone() })
            .is_err()
    );
    assert!(
        masks_runtime::commands(
            &s,
            &MaskIntent::UpdateShape {
                photo,
                owner: Some(owner),
                mask: 7,
                component: 1,
                shape: EditableShape::Linear { start: Point::new(f64::NAN, 0.0), end: Point::new(1.0, 1.0) },
            }
        )
        .is_err()
    );
}

#[test]
fn detail_mask_gradients_map_commands_and_reject_invalid_geometry() {
    let (mut s, photo, _) = masks_session();
    let owner = begin_mask_edit(&mut s, photo);
    let serial = owner.serial;
    let gradient = masks_runtime::commands(
        &s,
        &MaskIntent::DrawGradient {
            photo,
            owner: Some(owner),
            mask: Some(7),
            component: Some(0),
            kind: GradientKind::Linear,
            op: Some("subtract"),
            geometry: Some(GradientGeometry::Linear { start: Point::new(0.1, 0.2), end: Point::new(0.1, 0.8) }),
        },
    )
    .unwrap();
    assert_eq!(gradient[0].0, "mask.addComponent");
    assert_eq!(gradient[0].1["id"], json!(7));
    assert_eq!(gradient[0].1["op"], json!("subtract"));
    assert_eq!(gradient[0].1["kind"], json!("linear"));
    assert_eq!(gradient[0].1["start"], json!([0.1, 0.2]));
    assert_eq!(gradient[0].1["end"], json!([0.1, 0.8]));
    assert_eq!(gradient[0].1["interaction"], json!(serial));
    let new_gradient = masks_runtime::commands(
        &s,
        &MaskIntent::DrawGradient {
            photo,
            owner: Some(owner),
            mask: None,
            component: None,
            kind: GradientKind::Radial,
            op: None,
            geometry: Some(GradientGeometry::Radial { center: Point::new(0.4, 0.5), rx: 0.2, ry: 0.1 }),
        },
    )
    .unwrap();
    assert_eq!(new_gradient[0].0, "mask.add");
    assert_eq!(new_gradient[0].1["kind"], json!("radial"));
    assert_eq!(new_gradient[0].1["center"], json!([0.4, 0.5]));
    assert_eq!(new_gradient[0].1["rx"], json!(0.2));
    assert_eq!(new_gradient[0].1["ry"], json!(0.1));
    assert!(
        masks_runtime::commands(
            &s,
            &MaskIntent::DrawGradient {
                photo,
                owner: Some(owner),
                mask: Some(7),
                component: Some(0),
                kind: GradientKind::Radial,
                op: Some("multiply"),
                geometry: None,
            }
        )
        .is_err()
    );
    assert!(
        masks_runtime::commands(
            &s,
            &MaskIntent::DrawGradient {
                photo,
                owner: Some(owner),
                mask: Some(7),
                component: Some(0),
                kind: GradientKind::Radial,
                op: Some("add"),
                geometry: Some(GradientGeometry::Radial { center: Point::new(0.5, 0.5), rx: 0.0, ry: 0.1 }),
            }
        )
        .is_err()
    );
}

#[test]
fn detail_mask_brush_strokes_map_commands_and_reject_bad_pressure() {
    let (mut s, photo, _) = masks_session();
    let owner = begin_mask_edit(&mut s, photo);
    let serial = owner.serial;
    let stroke = BrushStroke {
        points: vec![Point::new(0.2, 0.3), Point::new(0.4, 0.5)],
        size: 0.03,
        feather: 50.0,
        flow: 80.0,
        density: 70.0,
        erase: false,
        auto_mask: true,
        pressure: vec![0.5, 1.0],
    };
    let brush = masks_runtime::commands(
        &s,
        &MaskIntent::BrushStroke {
            photo,
            owner: Some(owner),
            mask: Some(7),
            component: Some(0),
            stroke: stroke.clone(),
            connect: true,
            continue_stroke: false,
        },
    )
    .unwrap();
    assert_eq!(brush[0].0, "mask.brushStroke");
    assert_eq!(brush[0].1["id"], json!(7));
    assert_eq!(brush[0].1["component"], json!(0));
    assert_eq!(brush[0].1["points"], json!([[0.2, 0.3], [0.4, 0.5]]));
    assert_eq!(brush[0].1["autoMask"], json!(true));
    assert_eq!(brush[0].1["pressure"], json!([0.5, 1.0]));
    assert_eq!(brush[0].1["connect"], json!(true));
    assert_eq!(brush[0].1["continue"], json!(false));
    assert_eq!(brush[0].1["interaction"], json!(serial));
    assert!(
        masks_runtime::commands(
            &s,
            &MaskIntent::BrushStroke {
                photo,
                owner: Some(owner),
                mask: Some(7),
                component: Some(0),
                stroke: BrushStroke { points: Vec::new(), ..stroke.clone() },
                connect: false,
                continue_stroke: false,
            }
        )
        .is_err()
    );
    assert!(
        masks_runtime::commands(
            &s,
            &MaskIntent::BrushStroke {
                photo,
                owner: Some(owner),
                mask: Some(7),
                component: Some(0),
                stroke: BrushStroke { pressure: vec![0.5, 1.0, 1.0], ..stroke },
                connect: false,
                continue_stroke: false,
            }
        )
        .is_err()
    );
}

#[test]
fn detail_mask_color_range_object_and_end_commands_validate_inputs() {
    let (mut s, photo, _) = masks_session();
    let owner = begin_mask_edit(&mut s, photo);
    let serial = owner.serial;
    assert_eq!(
        masks_runtime::commands(&s, &MaskIntent::SampleColor { photo, mask: Some(7), component: Some(0), point: Point::new(0.25, 0.75), add: true })
            .unwrap(),
        vec![("mask.sampleColor", json!({"x": 0.25, "y": 0.75, "add": true, "id": 7, "component": 0}))]
    );
    assert!(
        masks_runtime::commands(&s, &MaskIntent::SampleColor { photo, mask: Some(7), component: Some(0), point: Point::new(1.1, 0.5), add: false })
            .is_err()
    );
    assert_eq!(
        masks_runtime::commands(&s, &MaskIntent::ObjectPoint { photo, mask: Some(7), point: Point::new(0.4, 0.6), exclude: true }).unwrap(),
        vec![("mask.objectPoint", json!({"x": 0.4, "y": 0.6, "exclude": true, "id": 7}))]
    );
    assert!(masks_runtime::commands(&s, &MaskIntent::ObjectPoint { photo, mask: Some(7), point: Point::new(-0.1, 0.6), exclude: false }).is_err());
    assert_eq!(
        masks_runtime::commands(&s, &MaskIntent::ObjectBox { photo, mask: Some(7), component: Some(3), bounds: Bounds::new(0.1, 0.2, 0.6, 0.7) })
            .unwrap(),
        vec![("mask.objectBox", json!({"bounds": [0.1, 0.2, 0.6, 0.7], "id": 7, "component": 3}))]
    );
    assert!(
        masks_runtime::commands(&s, &MaskIntent::ObjectBox { photo, mask: Some(7), component: None, bounds: Bounds::new(0.0, 0.0, 1.1, 0.5) })
            .is_err()
    );

    let end = masks_runtime::commands(&s, &MaskIntent::EndInteraction { photo, owner: Some(owner) }).unwrap();
    assert_eq!(end, vec![("develop.endInteraction", json!({"interaction": serial}))]);
    run(&mut s, end);
    assert!(s.interaction_serial().is_none());
    let shape = EditableShape::Radial { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.15, angle: 12.0, feather: 40.0, invert: false };
    assert!(masks_runtime::commands(&s, &MaskIntent::UpdateShape { photo, owner: Some(owner), mask: 7, component: 1, shape }).is_err());
}

#[test]
fn detail_remove_spots_snapshot_and_selection_validate_photo_identity() {
    let (mut s, photo, other) = selected_pair();
    let added = s
        .execute("spot.add", &json!({"mode": "heal", "points": [[0.4, 0.5]], "size": 0.02, "feather": 40.0, "opacity": 90.0, "source": [0.1, 0.0]}))
        .unwrap();
    assert_eq!(added["index"], json!(0));

    let spots = retouch_runtime::read_spots(&s, photo).expect("spot snapshot");
    assert_eq!(spots.photo, photo);
    assert_eq!(spots.library_generation, s.library_generation());
    assert_eq!(spots.revision, s.catalog.revision);
    assert_eq!(spots.active, Some(0));
    assert_eq!(spots.spots.len(), 1);
    assert_eq!(spots.spots[0].mode, SpotMode::Heal);
    assert_eq!(spots.spots[0].points, [Point::new(0.4, 0.5)]);
    assert_eq!(spots.spots[0].source_offset, Some(Point::new(0.1, 0.0)));
    assert!((spots.spots[0].feather - 40.0).abs() < 1e-12);
    assert!(retouch_runtime::read_spots(&s, foreign_library(photo)).is_none());

    assert_eq!(
        retouch_runtime::commands(
            &s,
            &RetouchIntent::AddSpot { photo, mode: SpotMode::Fill, points: vec![Point::new(0.6, 0.6)], size: 0.03, feather: 25.0, opacity: 80.0 }
        )
        .unwrap(),
        vec![("spot.add", json!({"mode": "fill", "points": [[0.6, 0.6]], "size": 0.03, "feather": 25.0, "opacity": 80.0}))]
    );
    assert!(
        retouch_runtime::commands(
            &s,
            &RetouchIntent::AddSpot { photo, mode: SpotMode::Remove, points: Vec::new(), size: 0.02, feather: 50.0, opacity: 100.0 }
        )
        .is_err()
    );
    assert_eq!(
        retouch_runtime::commands(&s, &RetouchIntent::SelectSpot { photo, index: None }).unwrap(),
        vec![("spot.select", json!({"index": null}))]
    );
    let clear = retouch_runtime::commands(&s, &RetouchIntent::SelectSpot { photo, index: None }).unwrap();
    run(&mut s, clear);
    assert_eq!(retouch_runtime::read_spots(&s, photo).unwrap().active, None);
    assert!(retouch_runtime::commands(&s, &RetouchIntent::SelectSpot { photo, index: Some(9) }).is_err());
    assert!(retouch_runtime::commands(&s, &RetouchIntent::SelectSpot { photo: other, index: Some(0) }).is_err());
    assert!(retouch_runtime::commands(&s, &RetouchIntent::SelectSpot { photo: foreign_library(photo), index: Some(0) }).is_err());
}

#[test]
fn detail_remove_spot_updates_validate_owner_and_end() {
    let (mut s, photo, _) = selected_pair();
    s.execute("spot.add", &json!({"mode": "heal", "points": [[0.4, 0.5]], "size": 0.02, "feather": 40.0, "opacity": 90.0, "source": [0.1, 0.0]}))
        .unwrap();
    let begin = retouch_runtime::commands(&s, &RetouchIntent::BeginSpotEdit { photo, index: 0 }).unwrap();
    assert_eq!(begin, vec![("develop.beginInteraction", json!({"label": "Edit Spot"}))]);
    let serial = run(&mut s, begin)["interaction"].as_u64().expect("interaction serial");
    let owner = InteractionOwner { photo, serial };
    let update = retouch_runtime::commands(
        &s,
        &RetouchIntent::UpdateSpot {
            photo,
            owner: Some(owner),
            index: 0,
            update: SpotUpdate { move_by: Some((0.05, -0.02)), size: Some(0.04), feather: Some(25.0), ..Default::default() },
        },
    )
    .unwrap();
    assert_eq!(update, vec![("spot.update", json!({"index": 0, "move": [0.05, -0.02], "size": 0.04, "feather": 25.0, "interaction": serial}))]);
    run(&mut s, update);
    let moved = retouch_runtime::read_spots(&s, photo).unwrap();
    assert!((moved.spots[0].points[0].x - 0.45).abs() < 1e-12 && (moved.spots[0].points[0].y - 0.48).abs() < 1e-12);
    assert!((moved.spots[0].size - 0.04).abs() < 1e-12 && (moved.spots[0].feather - 25.0).abs() < 1e-12);

    let full_update = retouch_runtime::commands(
        &s,
        &RetouchIntent::UpdateSpot {
            photo,
            owner: Some(owner),
            index: 0,
            update: SpotUpdate {
                move_source: Some((0.01, 0.02)),
                source: Some((0.2, -0.1)),
                opacity: Some(70.0),
                mode: Some(SpotMode::Clone),
                ..Default::default()
            },
        },
    )
    .unwrap();
    assert_eq!(
        full_update,
        vec![(
            "spot.update",
            json!({"index": 0, "source": [0.2, -0.1], "moveSource": [0.01, 0.02], "opacity": 70.0, "mode": "clone", "interaction": serial})
        )]
    );
    assert!(
        retouch_runtime::commands(&s, &RetouchIntent::UpdateSpot { photo, owner: Some(owner), index: 0, update: SpotUpdate::default() }).is_err()
    );
    assert!(
        retouch_runtime::commands(
            &s,
            &RetouchIntent::UpdateSpot {
                photo,
                owner: Some(InteractionOwner { serial: serial + 1, ..owner }),
                index: 0,
                update: SpotUpdate { size: Some(0.03), ..Default::default() },
            }
        )
        .is_err()
    );
    assert!(
        retouch_runtime::commands(
            &s,
            &RetouchIntent::UpdateSpot {
                photo: foreign_library(photo),
                owner: None,
                index: 0,
                update: SpotUpdate { size: Some(0.03), ..Default::default() },
            }
        )
        .is_err()
    );
    let end = retouch_runtime::commands(&s, &RetouchIntent::EndSpotEdit { photo, owner: Some(owner) }).unwrap();
    assert_eq!(end, vec![("develop.endInteraction", json!({"interaction": serial}))]);
    run(&mut s, end);
    assert!(s.interaction_serial().is_none());
    assert!(
        retouch_runtime::commands(
            &s,
            &RetouchIntent::UpdateSpot { photo, owner: Some(owner), index: 0, update: SpotUpdate { size: Some(0.03), ..Default::default() } }
        )
        .is_err()
    );
}

#[test]
fn detail_red_eye_snapshot_and_commands_validate_owners() {
    let (mut s, photo, other) = selected_pair();
    let eye = retouch_runtime::commands(&s, &RetouchIntent::AddEye { photo, center: Point::new(0.3, 0.4), rx: 0.03, ry: 0.02, pet: true }).unwrap();
    assert_eq!(eye, vec![("redeye.add", json!({"center": [0.3, 0.4], "rx": 0.03, "ry": 0.02, "pet": true}))]);
    let added_eye = run(&mut s, eye);
    assert_eq!(added_eye["index"], json!(0));
    let eyes = retouch_runtime::read_eyes(&s, photo, 0, true).expect("eye snapshot");
    assert_eq!(eyes.photo, photo);
    assert_eq!(eyes.library_generation, s.library_generation());
    assert_eq!(eyes.revision, s.catalog.revision);
    assert_eq!(eyes.selected, Some(0));
    assert!(eyes.pet);
    assert_eq!(eyes.eyes[0].center, Point::new(0.3, 0.4));
    assert!(retouch_runtime::read_eyes(&s, foreign_library(photo), 0, false).is_none());
    assert_eq!(retouch_runtime::read_eyes(&s, photo, 99, false).unwrap().selected, None);
    assert!(retouch_runtime::commands(&s, &RetouchIntent::SelectEye { photo, index: 0 }).unwrap().is_empty());
    assert!(retouch_runtime::commands(&s, &RetouchIntent::SelectEye { photo, index: 9 }).is_err());
    assert!(retouch_runtime::commands(&s, &RetouchIntent::SelectEye { photo: other, index: 0 }).is_err());

    assert_eq!(
        retouch_runtime::commands(&s, &RetouchIntent::BeginEyeEdit { photo, index: 0 }).unwrap(),
        vec![("develop.beginInteraction", json!({"label": "Move Red Eye"}))]
    );
    let begin_eye = retouch_runtime::commands(&s, &RetouchIntent::BeginEyeEdit { photo, index: 0 }).unwrap();
    let eye_serial = run(&mut s, begin_eye)["interaction"].as_u64().expect("eye interaction serial");
    let eye_owner = InteractionOwner { photo, serial: eye_serial };
    let moved_eye =
        retouch_runtime::commands(&s, &RetouchIntent::MoveEye { photo, owner: Some(eye_owner), index: 0, center: Point::new(0.6, 0.45) }).unwrap();
    assert_eq!(moved_eye[0].0, "develop.merge");
    assert_eq!(moved_eye[0].1["label"], json!("Move Red Eye"));
    assert_eq!(moved_eye[0].1["interaction"], json!(eye_serial));
    assert_eq!(moved_eye[0].1["settings"]["red_eye"][0]["center"], json!({"x": 0.6, "y": 0.45}));
    run(&mut s, moved_eye);
    assert_eq!(retouch_runtime::read_eyes(&s, photo, 0, false).unwrap().eyes[0].center, Point::new(0.6, 0.45));
    assert!(
        retouch_runtime::commands(
            &s,
            &RetouchIntent::MoveEye {
                photo,
                owner: Some(InteractionOwner { serial: eye_serial + 1, ..eye_owner }),
                index: 0,
                center: Point::new(0.5, 0.5),
            }
        )
        .is_err()
    );
    assert!(
        retouch_runtime::commands(&s, &RetouchIntent::MoveEye { photo: foreign_library(photo), owner: None, index: 0, center: Point::new(0.5, 0.5) })
            .is_err()
    );
    let end_eye = retouch_runtime::commands(&s, &RetouchIntent::EndEyeEdit { photo, owner: Some(eye_owner) }).unwrap();
    assert_eq!(end_eye, vec![("develop.endInteraction", json!({"interaction": eye_serial}))]);
    run(&mut s, end_eye);
    assert!(
        retouch_runtime::commands(&s, &RetouchIntent::MoveEye { photo, owner: Some(eye_owner), index: 0, center: Point::new(0.5, 0.5) }).is_err()
    );
    let delete = retouch_runtime::commands(&s, &RetouchIntent::DeleteEye { photo, index: 0 }).unwrap();
    assert_eq!(delete, vec![("redeye.delete", json!({"index": 0}))]);
    run(&mut s, delete);
    assert!(retouch_runtime::read_eyes(&s, photo, 0, false).unwrap().eyes.is_empty());
    assert!(retouch_runtime::commands(&s, &RetouchIntent::DeleteEye { photo, index: 0 }).is_err());
}

#[test]
fn detail_lens_blur_shape_snapshot_and_commands_validate_owners() {
    let (mut s, photo, other) = selected_pair();
    s.execute("develop.merge", &json!({"settings": {"lens_blur": {"shape": "wide"}}, "label": "Wide"})).unwrap();

    let shape = lens_runtime::read_shape(&s, photo).expect("shape snapshot");
    assert_eq!(shape.photo, photo);
    assert_eq!(shape.library_generation, s.library_generation());
    assert_eq!(shape.revision, s.catalog.revision);
    let area = shape.area.expect("wide focus shape");
    assert!(area.rx > area.ry && area.rx > 0.0 && area.ry > 0.0);
    assert!(lens_runtime::read_shape(&s, foreign_library(photo)).is_none());

    assert_eq!(
        lens_runtime::commands(&s, &LensIntent::BeginShape { photo }).unwrap(),
        vec![("develop.beginInteraction", json!({"label": "Lens Blur Shape"}))]
    );
    let begin = lens_runtime::commands(&s, &LensIntent::BeginShape { photo }).unwrap();
    let serial = run(&mut s, begin)["interaction"].as_u64().expect("interaction serial");
    let owner = InteractionOwner { photo, serial };
    let moved = FocusEllipse { center: Point::new(0.4, 0.5), rx: 0.001, ry: 2.0 };
    let update = lens_runtime::commands(&s, &LensIntent::UpdateShape { photo, owner: Some(owner), area: moved }).unwrap();
    assert_eq!(update[0].0, "develop.merge");
    assert_eq!(update[0].1["label"], json!("Lens Blur Shape"));
    assert_eq!(update[0].1["interaction"], json!(serial));
    assert_eq!(update[0].1["settings"]["lens_blur"]["area"]["center"], json!({"x": 0.4, "y": 0.5}));
    assert_eq!(update[0].1["settings"]["lens_blur"]["area"]["rx"], json!(0.02));
    assert_eq!(update[0].1["settings"]["lens_blur"]["area"]["ry"], json!(1.0));
    run(&mut s, update);
    let updated = lens_runtime::read_shape(&s, photo).unwrap().area.expect("updated shape");
    assert!((updated.rx - 0.02).abs() < 1e-12 && (updated.ry - 1.0).abs() < 1e-12);
    assert!(
        lens_runtime::commands(
            &s,
            &LensIntent::UpdateShape { photo, owner: Some(owner), area: FocusEllipse { center: Point::new(f64::NAN, 0.5), rx: 0.2, ry: 0.2 } }
        )
        .is_err()
    );
    assert!(
        lens_runtime::commands(
            &s,
            &LensIntent::UpdateShape {
                photo,
                owner: Some(InteractionOwner { serial: serial + 1, ..owner }),
                area: FocusEllipse { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.2 },
            }
        )
        .is_err()
    );
    assert!(
        lens_runtime::commands(
            &s,
            &LensIntent::UpdateShape {
                photo: foreign_library(photo),
                owner: None,
                area: FocusEllipse { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.2 },
            }
        )
        .is_err()
    );
    assert!(
        lens_runtime::commands(
            &s,
            &LensIntent::UpdateShape { photo: other, owner: None, area: FocusEllipse { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.2 } }
        )
        .is_err()
    );
    let end = lens_runtime::commands(&s, &LensIntent::EndShape { photo, owner: Some(owner) }).unwrap();
    assert_eq!(end, vec![("develop.endInteraction", json!({"interaction": serial}))]);
    run(&mut s, end);
    assert!(
        lens_runtime::commands(
            &s,
            &LensIntent::UpdateShape { photo, owner: Some(owner), area: FocusEllipse { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.2 } }
        )
        .is_err()
    );
}

#[test]
fn detail_lens_blur_brush_snapshot_and_stroke_commands_validate_inputs() {
    let (mut s, photo, _) = selected_pair();
    s.execute("develop.merge", &json!({"settings": {"lens_blur": {"shape": "wide"}}, "label": "Wide"})).unwrap();
    let settings = BrushSettings { mode: BrushMode::Focus, size: 0.04, feather: 25.0, flow: 70.0, amount: 80.0, auto_mask: true, pressure: true };
    let brush = lens_runtime::read_brush(&s, photo, settings).expect("brush snapshot");
    assert_eq!(brush.photo, photo);
    assert_eq!(brush.library_generation, s.library_generation());
    assert_eq!(brush.revision, s.catalog.revision);
    assert_eq!((brush.mode, brush.size, brush.feather, brush.flow, brush.amount), (BrushMode::Focus, 0.04, 25.0, 70.0, 80.0));
    assert!(brush.auto_mask && brush.pressure);
    assert!(lens_runtime::read_brush(&s, foreign_library(photo), settings).is_none());

    let stroke = LensIntent::BrushStroke {
        photo,
        owner: None,
        mode: BrushMode::Focus,
        points: vec![Point::new(0.3, 0.4), Point::new(0.5, 0.6)],
        size: 0.05,
        feather: 30.0,
        flow: 60.0,
        amount: 70.0,
        erase: false,
        auto_mask: true,
        pressure: vec![0.5, 1.0],
    };
    let command = lens_runtime::commands(&s, &stroke).unwrap();
    assert_eq!(command[0].0, "lensBlur.brushStroke");
    assert_eq!(command[0].1["mode"], json!("focus"));
    assert_eq!(command[0].1["points"], json!([[0.3, 0.4], [0.5, 0.6]]));
    assert_eq!(command[0].1["amount"], json!(70.0));
    assert_eq!(command[0].1["autoMask"], json!(true));
    assert_eq!(command[0].1["pressure"], json!([0.5, 1.0]));
    run(&mut s, command);
    assert_eq!(s.develop_of(s.active().unwrap()).unwrap().lens_blur.focus_strokes.len(), 1);
    assert!(
        lens_runtime::commands(
            &s,
            &LensIntent::BrushStroke {
                photo,
                owner: None,
                mode: BrushMode::Focus,
                points: Vec::new(),
                size: 0.05,
                feather: 30.0,
                flow: 60.0,
                amount: 70.0,
                erase: false,
                auto_mask: true,
                pressure: Vec::new(),
            }
        )
        .is_err()
    );
    assert!(
        lens_runtime::commands(
            &s,
            &LensIntent::BrushStroke {
                photo,
                owner: None,
                mode: BrushMode::Focus,
                points: vec![Point::new(0.3, 0.4), Point::new(0.5, 0.6)],
                size: 0.05,
                feather: 30.0,
                flow: 60.0,
                amount: 70.0,
                erase: false,
                auto_mask: true,
                pressure: vec![0.5, 1.0, 1.0],
            }
        )
        .is_err()
    );
    assert!(
        lens_runtime::commands(
            &s,
            &LensIntent::BrushStroke {
                photo: foreign_library(photo),
                owner: None,
                mode: BrushMode::Focus,
                points: vec![Point::new(0.3, 0.4)],
                size: 0.05,
                feather: 30.0,
                flow: 60.0,
                amount: 70.0,
                erase: false,
                auto_mask: true,
                pressure: vec![1.0],
            }
        )
        .is_err()
    );
}

#[test]
fn detail_brush_wheel_snapshot_maps_spot_and_brush_updates_with_bounds() {
    let (mut s, photo, other) = selected_pair();
    s.execute("spot.add", &json!({"mode": "fill", "points": [[0.4, 0.5]], "size": 0.02, "feather": 50.0})).unwrap();

    let wheel = brush_runtime::read(&s, photo).expect("wheel snapshot");
    assert_eq!(wheel.photo, photo);
    assert_eq!(wheel.library_generation, s.library_generation());
    assert_eq!(wheel.revision, s.catalog.revision);
    assert_eq!(wheel.active_spot, Some(0));
    assert_eq!(wheel.spots.len(), 1);
    assert_eq!(wheel.spots[0].index, 0);
    assert_eq!(wheel.spots[0].mode, SpotMode::Fill);
    assert!(wheel.spots[0].grab_radius(1000.0) > 20.0);
    assert!(brush_runtime::read(&s, foreign_library(photo)).is_none());

    assert_eq!(brush_runtime::commands(&s, &BrushIntent::SelectSpot { photo, index: Some(0) }).unwrap(), vec![("spot.select", json!({"index": 0}))]);
    assert_eq!(brush_runtime::commands(&s, &BrushIntent::SelectSpot { photo, index: None }).unwrap(), vec![("spot.select", json!({"index": null}))]);
    assert!(brush_runtime::commands(&s, &BrushIntent::SelectSpot { photo, index: Some(4) }).is_err());
    assert!(brush_runtime::commands(&s, &BrushIntent::SelectSpot { photo: other, index: Some(0) }).is_err());
    assert!(brush_runtime::commands(&s, &BrushIntent::SelectSpot { photo: foreign_library(photo), index: Some(0) }).is_err());

    let begin = brush_runtime::commands(&s, &BrushIntent::BeginSpotEdit { photo, index: 0 }).unwrap();
    assert_eq!(begin, vec![("develop.beginInteraction", json!({"label": "Edit Spot"}))]);
    let serial = run(&mut s, begin)["interaction"].as_u64().expect("interaction serial");
    let owner = InteractionOwner { photo, serial };
    let update =
        brush_runtime::commands(&s, &BrushIntent::UpdateSpot { photo, owner: Some(owner), index: 0, size: Some(0.03), feather: Some(35.0) }).unwrap();
    assert_eq!(update, vec![("spot.update", json!({"index": 0, "size": 0.03, "feather": 35.0, "interaction": serial}))]);
    run(&mut s, update);
    let changed = s.develop_of(s.active().unwrap()).unwrap().spots[0].clone();
    assert!((changed.size - 0.03).abs() < 1e-12 && (changed.feather - 35.0).abs() < 1e-12);
    assert!(brush_runtime::commands(&s, &BrushIntent::UpdateSpot { photo, owner: Some(owner), index: 0, size: None, feather: None }).is_err());
    assert!(
        brush_runtime::commands(
            &s,
            &BrushIntent::UpdateSpot {
                photo,
                owner: Some(InteractionOwner { serial: serial + 1, ..owner }),
                index: 0,
                size: Some(0.04),
                feather: None,
            }
        )
        .is_err()
    );
    assert!(brush_runtime::commands(&s, &BrushIntent::UpdateSpot { photo: other, owner: None, index: 0, size: Some(0.04), feather: None }).is_err());
    let end = brush_runtime::commands(&s, &BrushIntent::EndSpotEdit { photo, owner: Some(owner) }).unwrap();
    assert_eq!(end, vec![("develop.endInteraction", json!({"interaction": serial}))]);
    run(&mut s, end);
    assert!(s.interaction_serial().is_none());
    assert!(brush_runtime::commands(&s, &BrushIntent::UpdateSpot { photo, owner: Some(owner), index: 0, size: Some(0.04), feather: None }).is_err());

    for kind in [BrushKind::Remove, BrushKind::Mask] {
        let (min, max) = kind.size_bounds();
        for (size, feather) in [(min, 0.0), (max, 100.0)] {
            assert!(
                brush_runtime::commands(&s, &BrushIntent::ResizeBrush { photo, kind, size, feather, delta: WheelDelta { size: 1.0, feather: 0.0 } })
                    .unwrap()
                    .is_empty()
            );
        }
        for (size, feather) in [(min - 0.001, 50.0), (max + 0.001, 50.0), (f64::NAN, 50.0), (0.05, -1.0), (0.05, 101.0)] {
            assert!(
                brush_runtime::commands(&s, &BrushIntent::ResizeBrush { photo, kind, size, feather, delta: WheelDelta { size: 1.0, feather: 0.0 } })
                    .is_err(),
                "{kind:?} {size} {feather}"
            );
        }
    }
    assert!(
        brush_runtime::commands(
            &s,
            &BrushIntent::ResizeBrush {
                photo: foreign_library(photo),
                kind: BrushKind::Mask,
                size: 0.05,
                feather: 50.0,
                delta: WheelDelta::default(),
            }
        )
        .is_err()
    );
}
