//! Edit panel snapshots, registered-command adaptation and target isolation on a real synthetic session.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::{MediaKind, Op, Photo, PhotoId, Source},
    develop::{DevelopSettings, Treatment, controls},
    media::SourceLevel,
    pipeline::{SourceInfo, local_tone::LocalTone},
};
use lightcraft_workspace_api::{
    PhotoRef,
    channel_mixer::{Action as ChannelMixerAction, Output},
    editor::{Action as EditorAction, Editor},
    header::{Action as HeaderAction, QuickView},
    light::Action as LightAction,
    white_balance::{Action as WhiteBalanceAction, TemperatureScale, WbMode},
    zones::Action as ZoneAction,
};
use lightcraft_workspace_runtime::{
    channel_mixer::{self, Cache as ChannelMixerCache, State as ChannelMixerState},
    color::{self, Cache as ColorCache},
    edit as edit_runtime, editor,
    header::{self, Cache as HeaderCache, State as HeaderState, quick_owner},
    light::{self, Cache as LightCache, State as LightState},
    white_balance::{self, Cache as WhiteBalanceCache, State as WhiteBalanceState},
    zones::{self, Cache as ZonesCache, State as ZonesState},
};
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    PhotoGrid,
    SquareGrid,
    Detail,
}

const RAW_CAMERA: &str = "SONY ILCE-7M3";

fn local_tone() -> Arc<LocalTone> {
    Arc::new(
        serde_json::from_value(json!({
            "map": {"points_v":1,"points_h":1,"points_n":1,"spacing_v":1.0,"spacing_h":1.0,
                "origin_v":0.0,"origin_h":0.0,"weights":[1.0,0.0,0.0,0.0,0.0],"gamma":1.0,"gains":[2.0]},
            "placement": {"rect":[0.0,0.0,1.0,1.0],"orientation":DevelopSettings::default().orientation}
        }))
        .unwrap(),
    )
}

fn file_photo(id: u64, name: &str, format: &str, raw: bool) -> Photo {
    let path = format!("/edit-fixture/{name}");
    let mut photo = Photo::new(PhotoId(id), Source::File { path }, name, format, 8, 8, "2026-12-18T00:00:00Z");
    if raw {
        photo.kind = MediaKind::Raw;
        photo.meta.make = "Sony".into();
        photo.meta.camera = RAW_CAMERA.into();
        photo.as_shot_wb = Some((4986.0, -2.0));
    }
    photo
}

/// A synthetic library with a Kelvin raw carrying a camera local tone map, a plain raw and a JPEG.
fn session() -> (Session, [PhotoRef; 3]) {
    let mut template_session = Session::with_demo();
    let demo = template_session.active().unwrap();
    let template = template_session.source_now(demo, SourceLevel::Thumb).unwrap();
    let tone = local_tone();
    let mut s = Session::new();
    s.clock = Box::new(|| "2026-12-18T00:00:00Z".into());
    s.media.file_loader = Some(Arc::new(move |path, _, _| {
        let raw = !path.ends_with(".jpg");
        let info = SourceInfo {
            raw,
            as_shot_temp: 5500.0,
            as_shot_tint: 0.0,
            local_tone: path.contains("tone").then(|| tone.clone()),
            ..Default::default()
        };
        Ok(((*template).clone(), info))
    }));
    let photos = [file_photo(1, "raw-tone.dng", "DNG", true), file_photo(2, "raw-plain.dng", "DNG", true), file_photo(3, "plain.jpg", "JPEG", false)];
    for photo in photos {
        s.commit("Edit fixture", Op::AddPhoto { photo: Box::new(photo) }).unwrap();
    }
    s.execute("library.select", &json!({"ids": [1], "active": 1})).unwrap();
    let library = s.library_generation();
    (s, [PhotoRef { library, id: 1 }, PhotoRef { library, id: 2 }, PhotoRef { library, id: 3 }])
}

fn wrong_library(photo: PhotoRef) -> PhotoRef {
    PhotoRef { library: photo.library.wrapping_add(1), ..photo }
}

#[test]
fn header_cache_reuses_and_invalidates_for_source_profile_treatment_and_hdr() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let mut cache = HeaderCache::default();
    let view = std::mem::discriminant(&View::PhotoGrid);
    let owner = quick_owner(&s, view);
    let state = HeaderState { workspace_controls: true, quick_view: Some(QuickView::PhotoGrid), quick_owner: Some(owner) };
    let first = cache.read(&s, raw, state).unwrap();
    assert_eq!(first.photo, raw);
    assert!(first.workspace_controls);
    assert!(!first.bw && !first.hdr);
    assert!(first.camera.is_none(), "workspace controls omit the camera line");
    assert!(first.quick.is_none(), "one selected photo has no Quick Develop grid");
    assert!(first.auto_sync.is_none());
    assert!(first.profile_amount.is_none(), "the default lc.color profile hides Profile Amount");
    assert!(first.camera_local_tone.is_none(), "the source has not been decoded yet");
    assert!(Arc::ptr_eq(&first, &cache.read(&s, raw, state).unwrap()));

    // Decoding the file learns its local tone map; the same settings and revision now hold another fact.
    s.source_now(PhotoId(raw.id), SourceLevel::Preview).unwrap();
    let decoded = cache.read(&s, raw, state).unwrap();
    assert!(!Arc::ptr_eq(&first, &decoded));
    assert_eq!(decoded.camera_local_tone, Some(false));

    // Standard mode shows the camera line; workspace mode does not.
    let standard = cache.read(&s, raw, HeaderState { workspace_controls: false, ..state }).unwrap();
    assert!(!Arc::ptr_eq(&decoded, &standard));
    assert!(standard.camera.is_some());
    assert!(!standard.workspace_controls);

    // Profile Amount appears for a non-default profile.
    s.execute("develop.merge", &json!({"settings": {"profile": {"id": "lc.vivid", "amount": 37.0}}})).unwrap();
    let profiled = cache.read(&s, raw, state).unwrap();
    assert!(!Arc::ptr_eq(&decoded, &profiled));
    let profile = profiled.profile_amount.as_ref().expect("Profile Amount for a chosen profile");
    assert_eq!(profile.parameter.id, "profile.amount");
    assert_eq!(profile.parameter.value, 37.0);

    // Treatment and HDR invalidate the header snapshot.
    s.execute("develop.treatment", &json!({"bw": true})).unwrap();
    let bw = cache.read(&s, raw, state).unwrap();
    assert!(!Arc::ptr_eq(&profiled, &bw));
    assert!(bw.bw);
    s.execute("develop.hdr", &json!({"enabled": true})).unwrap();
    let hdr = cache.read(&s, raw, state).unwrap();
    assert!(!Arc::ptr_eq(&bw, &hdr));
    assert!(hdr.hdr);
    s.execute("develop.treatment", &json!({"bw": false})).unwrap();
    s.execute("develop.hdr", &json!({"enabled": false})).unwrap();
    assert_eq!(header::read(&s, raw, state).unwrap().photo, raw);
}

#[test]
fn header_cache_tracks_multi_selection_auto_sync_and_quick_develop_grid() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let mut cache = HeaderCache::default();
    let view = std::mem::discriminant(&View::PhotoGrid);
    let owner = quick_owner(&s, view);
    let state = HeaderState { workspace_controls: true, quick_view: Some(QuickView::PhotoGrid), quick_owner: Some(owner) };
    let solo = cache.read(&s, raw, state).unwrap();

    // Multi-selection and Auto Sync populate Quick Develop and the Auto Sync notice.
    s.execute("library.select", &json!({"ids": [raw.id, photos[1].id], "active": raw.id})).unwrap();
    s.auto_sync = true;
    let owner = quick_owner(&s, view);
    let multi_state = HeaderState { quick_owner: Some(owner), ..state };
    let multi = cache.read(&s, raw, multi_state).unwrap();
    assert!(!Arc::ptr_eq(&solo, &multi));
    assert_eq!(multi.auto_sync, Some(2));
    let quick = multi.quick.as_ref().expect("Quick Develop for a multi-photo grid");
    assert_eq!((quick.photo, quick.owner, quick.view, quick.selected), (raw, owner, QuickView::PhotoGrid, 2));
    assert_eq!(quick.rows.len(), 9);
    assert!(Arc::ptr_eq(&multi, &cache.read(&s, raw, multi_state).unwrap()));

    // Changing the owning grid context invalidates the snapshot even with the same selection.
    let square_view = std::mem::discriminant(&View::SquareGrid);
    let square_owner = quick_owner(&s, square_view);
    assert_ne!(owner, square_owner);
    let square_state = HeaderState { quick_view: Some(QuickView::SquareGrid), quick_owner: Some(square_owner), ..multi_state };
    let square = cache.read(&s, raw, square_state).unwrap();
    assert!(!Arc::ptr_eq(&multi, &square));
    let quick = square.quick.as_ref().unwrap();
    assert_eq!((quick.owner, quick.view), (square_owner, QuickView::SquareGrid));
}

#[test]
fn header_cache_isolates_photos_libraries_and_sessions() {
    let (s, photos) = session();
    let raw = photos[0];
    let other = photos[2];
    let mut cache = HeaderCache::default();
    let view = std::mem::discriminant(&View::PhotoGrid);
    let owner = quick_owner(&s, view);
    let state = HeaderState { workspace_controls: true, quick_view: Some(QuickView::PhotoGrid), quick_owner: Some(owner) };
    cache.read(&s, raw, state).unwrap();
    // Another photo, another library or another session never reuses this snapshot.
    let other_model = cache.read(&s, other, state).unwrap();
    assert_eq!(other_model.photo, other);
    assert_ne!(other_model.photo, raw);
    assert!(cache.read(&s, wrong_library(raw), state).is_none());
    assert!(cache.read(&Session::new(), raw, state).is_none());
    assert_eq!(header::read(&s, raw, state).unwrap().photo, raw);
}

#[test]
fn header_commands_map_registered_edits_and_camera_local_tone() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let (cmd, params) = header::command(&s, &HeaderAction::SetTreatment { photo: raw, bw: true }, None, None).unwrap();
    assert_eq!(cmd, "develop.treatment");
    assert_eq!(params, json!({"bw": true}));
    s.execute(cmd, &params).unwrap();
    assert_eq!(s.develop_of(PhotoId(raw.id)).unwrap().treatment, Treatment::Bw);

    let (cmd, params) = header::command(&s, &HeaderAction::Auto { photo: raw, preserve: true }, None, None).unwrap();
    assert_eq!((cmd, params), ("develop.auto", json!({"colorPolicy": "preserve"})));
    let (cmd, params) = header::command(&s, &HeaderAction::Auto { photo: raw, preserve: false }, None, None).unwrap();
    assert_eq!((cmd, params), ("develop.auto", json!({})));

    let (cmd, params) = header::command(&s, &HeaderAction::Hdr { photo: raw, enabled: true }, None, None).unwrap();
    assert_eq!(cmd, "develop.hdr");
    assert_eq!(params, json!({"enabled": true}));
    s.execute(cmd, &params).unwrap();
    assert!(s.develop_of(PhotoId(raw.id)).unwrap().hdr.enabled);

    let (cmd, params) = header::command(&s, &HeaderAction::Reset { photo: raw }, None, None).unwrap();
    assert_eq!((cmd, &params), ("develop.reset", &json!({})));
    s.execute(cmd, &params).unwrap();
    assert_eq!(s.develop_of(PhotoId(raw.id)).unwrap().treatment, Treatment::Color);
    assert!(!s.develop_of(PhotoId(raw.id)).unwrap().hdr.enabled);

    let (cmd, params) = header::command(&s, &HeaderAction::AutoSync { photo: raw, on: true }, None, None).unwrap();
    assert_eq!(cmd, "develop.autoSync");
    assert_eq!(params, json!({"on": true}));
    s.execute(cmd, &params).unwrap();
    assert!(s.auto_sync);

    let (cmd, params) = header::command(&s, &HeaderAction::Reload { photo: raw }, None, None).unwrap();
    assert_eq!((cmd, params), ("photo.reload", json!({"ids": [raw.id]})));

    // Camera Local Tone Mapping is only available once the decoded source carries a map.
    assert!(header::command(&s, &HeaderAction::CameraLocalTone { photo: raw, on: true }, None, None).is_err());
    s.source_now(PhotoId(raw.id), SourceLevel::Preview).unwrap();
    let (cmd, params) = header::command(&s, &HeaderAction::CameraLocalTone { photo: raw, on: true }, None, None).unwrap();
    assert_eq!(cmd, "develop.merge");
    assert_eq!(params, json!({"settings": {"profile": {"camera_local_tone": true}}, "label": "Camera Local Tone Mapping"}));
    s.execute(cmd, &params).unwrap();
    assert!(s.develop_of(PhotoId(raw.id)).unwrap().profile.camera_local_tone);
    let plain = photos[1];
    s.source_now(PhotoId(plain.id), SourceLevel::Preview).unwrap();
    s.execute("library.select", &json!({"ids": [plain.id], "active": plain.id})).unwrap();
    assert!(header::command(&s, &HeaderAction::CameraLocalTone { photo: plain, on: true }, None, None).is_err());
}

#[test]
fn quick_develop_commands_bind_view_and_host_context() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let plain = photos[1];
    // Quick Develop binds its view and the host's full context hash.
    s.execute("library.select", &json!({"ids": [raw.id, plain.id], "active": raw.id})).unwrap();
    let view = std::mem::discriminant(&View::PhotoGrid);
    let owner = quick_owner(&s, view);
    let action = HeaderAction::QuickAdjust { photo: raw, owner, view: QuickView::PhotoGrid, control: "light.exposure", delta: 1.0 };
    let before = (s.develop_of(PhotoId(raw.id)).unwrap().light.exposure, s.develop_of(PhotoId(plain.id)).unwrap().light.exposure);
    let (cmd, params) = header::command(&s, &action, Some(QuickView::PhotoGrid), Some(owner)).unwrap();
    assert_eq!(cmd, "develop.quickAdjust");
    assert_eq!(params, json!({"control": "light.exposure", "delta": 1.0}));
    s.execute(cmd, &params).unwrap();
    assert!((s.develop_of(PhotoId(raw.id)).unwrap().light.exposure - (before.0 + 1.0)).abs() < 1e-6);
    assert!((s.develop_of(PhotoId(plain.id)).unwrap().light.exposure - (before.1 + 1.0)).abs() < 1e-6);
    assert!(header::command(&s, &action, Some(QuickView::SquareGrid), Some(owner)).is_err());
    assert!(header::command(&s, &action, Some(QuickView::PhotoGrid), Some(owner.wrapping_add(1))).is_err());
    let bad_step = HeaderAction::QuickAdjust { photo: raw, owner, view: QuickView::PhotoGrid, control: "light.exposure", delta: 0.5 };
    assert!(header::command(&s, &bad_step, Some(QuickView::PhotoGrid), Some(owner)).is_err());
    let library_view = std::mem::discriminant(&View::Detail);
    let stale_owner = quick_owner(&s, library_view);
    s.execute("library.select", &json!({"ids": [plain.id], "active": plain.id})).unwrap();
    assert!(header::command(&s, &action, Some(QuickView::PhotoGrid), Some(stale_owner)).is_err());
    assert!(header::command(&s, &action, Some(QuickView::PhotoGrid), Some(owner)).is_err());
}

#[test]
fn header_commands_refuse_stale_photos_and_foreign_libraries() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let active = photos[1];
    let view = std::mem::discriminant(&View::PhotoGrid);
    let owner = quick_owner(&s, view);
    s.execute("library.select", &json!({"ids": [active.id], "active": active.id})).unwrap();
    for action in [
        HeaderAction::SetTreatment { photo: raw, bw: true },
        HeaderAction::Auto { photo: raw, preserve: true },
        HeaderAction::Hdr { photo: raw, enabled: true },
        HeaderAction::Reset { photo: raw },
        HeaderAction::AutoSync { photo: raw, on: false },
        HeaderAction::QuickAdjust { photo: raw, owner, view: QuickView::PhotoGrid, control: "light.exposure", delta: 1.0 },
        HeaderAction::CameraLocalTone { photo: raw, on: false },
        HeaderAction::Reload { photo: raw },
    ] {
        assert!(header::command(&s, &action, Some(QuickView::PhotoGrid), Some(owner)).is_err(), "{action:?}");
    }
    for action in [
        HeaderAction::SetTreatment { photo: wrong_library(active), bw: true },
        HeaderAction::Auto { photo: wrong_library(active), preserve: false },
        HeaderAction::Hdr { photo: wrong_library(active), enabled: true },
        HeaderAction::Reset { photo: wrong_library(active) },
        HeaderAction::AutoSync { photo: wrong_library(active), on: true },
        HeaderAction::CameraLocalTone { photo: wrong_library(active), on: true },
        HeaderAction::Reload { photo: wrong_library(active) },
    ] {
        assert!(header::command(&s, &action, None, None).is_err(), "{action:?}");
    }
}

#[test]
fn white_balance_cache_preserves_kelvin_scales() {
    let (mut s, photos) = session();
    let raw = photos[0];
    s.execute("develop.wb", &json!({"mode": "custom", "temp": 8000.0, "tint": 12.0})).unwrap();
    let mut cache = WhiteBalanceCache::default();
    let lightroom = WhiteBalanceState { scale: TemperatureScale::Lightroom, picker: false };
    let first = cache.read(&s, raw, lightroom).unwrap();
    assert!(first.raw);
    assert_eq!(first.mode, WbMode::Custom);
    assert_eq!(first.scalars.iter().map(|s| s.parameter.id).collect::<Vec<_>>(), ["wb.temp", "wb.tint"]);
    assert_eq!(first.scalars[0].label, "Temp");
    assert_eq!(first.scalars[0].shown, "8000");
    assert!((first.scalars[0].parameter.value - 8000.0).abs() < 1e-9);
    assert!((first.scalars[1].parameter.value - 12.0).abs() < 1e-9);
    assert!(Arc::ptr_eq(&first, &cache.read(&s, raw, lightroom).unwrap()));

    // Every Kelvin scale changes the raw temperature position and invalidates the cached snapshot.
    let spec = controls::find("wb.temp").unwrap();
    let mut models = Vec::new();
    for scale in [TemperatureScale::Logarithmic, TemperatureScale::Mired] {
        let state = WhiteBalanceState { scale, ..lightroom };
        let model = cache.read(&s, raw, state).unwrap();
        assert!(!Arc::ptr_eq(&first, &model));
        assert_eq!(model.scale, scale);
        let expected = spec.position_on(8000.0, white_balance::engine_scale(scale));
        assert!((model.scalars[0].parameter.position - expected).abs() < 1e-12, "{scale:?}");
        assert!(Arc::ptr_eq(&model, &cache.read(&s, raw, state).unwrap()));
        models.push(model);
    }
    for scale in [TemperatureScale::Lightroom, TemperatureScale::Logarithmic, TemperatureScale::Mired] {
        assert_eq!(white_balance::api_scale(white_balance::engine_scale(scale)), scale);
        assert_eq!(
            white_balance::engine_scale(scale),
            match scale {
                TemperatureScale::Lightroom => lightcraft_engine::develop::KelvinScale::Lightroom,
                TemperatureScale::Logarithmic => lightcraft_engine::develop::KelvinScale::Logarithmic,
                TemperatureScale::Mired => lightcraft_engine::develop::KelvinScale::Mired,
            }
        );
    }
    assert_ne!(first.scalars[0].parameter.position, models[0].scalars[0].parameter.position);
    assert_ne!(models[0].scalars[0].parameter.position, models[1].scalars[0].parameter.position);

    // The picker state and edits invalidate the snapshot.
    let picked = cache.read(&s, raw, WhiteBalanceState { picker: true, ..lightroom }).unwrap();
    assert!(!Arc::ptr_eq(&first, &picked));
    assert!(picked.picker);
    s.execute("develop.set", &json!({"control": "wb.tint", "value": -20.0})).unwrap();
    let edited = cache.read(&s, raw, WhiteBalanceState { picker: true, ..lightroom }).unwrap();
    assert!(!Arc::ptr_eq(&picked, &edited));
    assert!((edited.scalars[1].parameter.value + 20.0).abs() < 1e-9);
    assert!(WhiteBalanceCache::default().read(&s, wrong_library(raw), lightroom).is_none());
    assert_eq!(white_balance::read(&s, raw, lightroom).unwrap().photo, raw);
}

#[test]
fn white_balance_cache_uses_relative_rows_for_rendered_files() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let jpeg = photos[2];
    let mut cache = WhiteBalanceCache::default();
    let lightroom = WhiteBalanceState { scale: TemperatureScale::Lightroom, picker: false };
    let raw_before = cache.read(&s, raw, lightroom).unwrap();
    assert!(raw_before.raw);

    // A rendered file uses the relative pair through the mired shift.
    s.execute("library.select", &json!({"ids": [jpeg.id], "active": jpeg.id})).unwrap();
    s.execute("develop.wb", &json!({"mode": "custom", "temp": 5500.0, "tint": 150.0})).unwrap();
    let relative = cache.read(&s, jpeg, lightroom).unwrap();
    assert!(!relative.raw);
    assert_eq!(relative.scalars.iter().map(|s| s.parameter.id).collect::<Vec<_>>(), ["wb.tempRel", "wb.tintRel"]);
    let expected_temp = edit_runtime::relative_temperature(5500.0);
    assert!((relative.scalars[0].parameter.value - expected_temp).abs() < 1e-9);
    assert!((relative.scalars[1].parameter.value - 100.0).abs() < 1e-9, "relative Tint clamps to the slider range");
    assert!(
        (relative.scalars[0].parameter.position
            - edit_runtime::REL_TEMP.position_on(expected_temp, lightcraft_engine::develop::KelvinScale::Lightroom))
        .abs()
            < 1e-12
    );
    assert!(Arc::ptr_eq(&relative, &cache.read(&s, jpeg, lightroom).unwrap()));

    // Switching back to the raw photo restores the Kelvin pair without reusing the rendered snapshot.
    let back = cache.read(&s, raw, lightroom).unwrap();
    assert!(back.raw);
    assert!(!Arc::ptr_eq(&raw_before, &back));
    assert!(!Arc::ptr_eq(&relative, &back));
    assert!(WhiteBalanceCache::default().read(&s, wrong_library(jpeg), lightroom).is_none());
    assert_eq!(white_balance::read(&s, raw, lightroom).unwrap().photo, raw);
}

#[test]
fn white_balance_commands_map_modes_picker_and_reject_invalid_targets() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let jpeg = photos[2];
    for mode in WbMode::SELECTABLE {
        let (cmd, params) = white_balance::command(&s, &WhiteBalanceAction::SetMode { photo: raw, mode }).unwrap().unwrap();
        assert_eq!(cmd, "develop.wb");
        assert_eq!(params, json!({"mode": mode.key()}));
    }
    assert!(white_balance::command(&s, &WhiteBalanceAction::SetMode { photo: raw, mode: WbMode::Custom }).is_err());
    let (cmd, params) = white_balance::command(&s, &WhiteBalanceAction::SetMode { photo: raw, mode: WbMode::Daylight }).unwrap().unwrap();
    s.execute(cmd, &params).unwrap();
    assert_eq!(s.develop_of(PhotoId(raw.id)).unwrap().wb.mode, lightcraft_engine::develop::WbMode::Daylight);

    let (cmd, params) = white_balance::command(&s, &WhiteBalanceAction::TogglePicker { photo: raw, active: false }).unwrap().unwrap();
    assert_eq!((cmd, params), ("tool.wbPicker", json!({})));
    assert_eq!(white_balance::command(&s, &WhiteBalanceAction::TogglePicker { photo: raw, active: true }).unwrap(), None);

    s.execute("library.select", &json!({"ids": [jpeg.id], "active": jpeg.id})).unwrap();
    assert!(white_balance::command(&s, &WhiteBalanceAction::SetMode { photo: raw, mode: WbMode::Cloudy }).is_err());
    assert!(white_balance::command(&s, &WhiteBalanceAction::TogglePicker { photo: raw, active: false }).is_err());
    assert!(white_balance::command(&s, &WhiteBalanceAction::SetMode { photo: wrong_library(jpeg), mode: WbMode::Cloudy }).is_err());
    assert!(white_balance::command(&s, &WhiteBalanceAction::TogglePicker { photo: wrong_library(jpeg), active: false }).is_err());
}

#[test]
fn light_cache_orders_hdr_light_and_sdr_rows_and_invalidates_state() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let mut cache = LightCache::default();
    let closed = LightState::default();
    let first = cache.read(&s, raw, closed).unwrap();
    assert!(!first.hdr);
    assert_eq!(first.hdr_max().unwrap().parameter.id, "hdr.maxEv");
    assert_eq!(
        first.light().iter().map(|s| s.parameter.id).collect::<Vec<_>>(),
        ["light.exposure", "light.contrast", "light.highlights", "light.shadows", "light.whites", "light.blacks"]
    );
    assert!(first.sdr().is_empty());
    assert!(Arc::ptr_eq(&first, &cache.read(&s, raw, closed).unwrap()));

    let open_without_hdr = cache.read(&s, raw, LightState { hdr_visualize: false, sdr_open: true }).unwrap();
    assert!(!open_without_hdr.hdr);
    assert!(!open_without_hdr.sdr_open, "SDR Rendition is hidden while HDR is off");
    assert!(open_without_hdr.sdr().is_empty());

    s.execute("develop.hdr", &json!({"enabled": true, "maxEv": 3.0})).unwrap();
    let hdr = cache.read(&s, raw, closed).unwrap();
    assert!(!Arc::ptr_eq(&first, &hdr));
    assert!(hdr.hdr);
    assert!((hdr.hdr_max().unwrap().parameter.value - 3.0).abs() < 1e-9);
    assert!(hdr.sdr().is_empty());

    let open = LightState { hdr_visualize: false, sdr_open: true };
    let sdr = cache.read(&s, raw, open).unwrap();
    assert!(!Arc::ptr_eq(&hdr, &sdr));
    assert!(sdr.sdr_open);
    assert_eq!(
        sdr.sdr().iter().map(|s| s.parameter.id).collect::<Vec<_>>(),
        ["hdr.sdrBrightness", "hdr.sdrContrast", "hdr.sdrHighlights", "hdr.sdrShadows", "hdr.sdrWhites", "hdr.sdrClarity"]
    );
    assert!(Arc::ptr_eq(&sdr, &cache.read(&s, raw, open).unwrap()));

    let visualized = LightState { hdr_visualize: true, sdr_open: true };
    let with_flag = cache.read(&s, raw, visualized).unwrap();
    assert!(!Arc::ptr_eq(&sdr, &with_flag));
    assert!(with_flag.hdr_visualize);

    s.execute("develop.set", &json!({"control": "light.exposure", "value": 0.5})).unwrap();
    let edited = cache.read(&s, raw, visualized).unwrap();
    assert!(!Arc::ptr_eq(&with_flag, &edited));
    assert!((edited.light()[0].parameter.value - 0.5).abs() < 1e-9);
    assert!(cache.read(&s, wrong_library(raw), visualized).is_none());
    assert_eq!(light::read(&s, raw, visualized).unwrap().photo, raw);
}

#[test]
fn light_commands_validate_target_and_hdr_eligibility() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let other = photos[2];
    assert_eq!(light::command(&s, &LightAction::SetHdrVisualize { photo: raw, on: true }).unwrap(), None);
    assert!(light::command(&s, &LightAction::ToggleSdr { photo: raw }).is_err(), "SDR Rendition requires HDR editing");
    s.execute("develop.hdr", &json!({"enabled": true})).unwrap();
    assert_eq!(light::command(&s, &LightAction::ToggleSdr { photo: raw }).unwrap(), None);

    s.execute("library.select", &json!({"ids": [other.id], "active": other.id})).unwrap();
    assert!(light::command(&s, &LightAction::SetHdrVisualize { photo: raw, on: true }).is_err());
    assert!(light::command(&s, &LightAction::ToggleSdr { photo: raw }).is_err());
    assert!(light::command(&s, &LightAction::SetHdrVisualize { photo: wrong_library(other), on: true }).is_err());
    assert!(light::command(&s, &LightAction::ToggleSdr { photo: wrong_library(other) }).is_err());
}

#[test]
fn global_exposure_zones_warn_on_tonal_order_falls_and_reset() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let mut cache = ZonesCache::default();
    let open = ZonesState { mask: None, open: true };
    let initial = cache.read(&s, raw, open).unwrap();
    assert_eq!(initial.rows.len(), 5);
    assert_eq!(initial.rows[0].parameter.id, "light.zoneWhites");
    assert_eq!(initial.rows[4].parameter.id, "light.zoneBlacks");
    assert!(initial.rows.iter().all(|r| r.id.is_none()));
    assert!(!initial.warning);
    assert!(Arc::ptr_eq(&initial, &cache.read(&s, raw, open).unwrap()));

    // A 1.5 EV fall from Blacks to Shadows stays inside the 1.875 EV limit.
    s.execute("develop.set", &json!({"control": "light.zoneBlacks", "value": 1.5})).unwrap();
    let safe = cache.read(&s, raw, open).unwrap();
    assert!(!Arc::ptr_eq(&initial, &safe));
    assert!(!safe.warning);

    // A 2 EV fall exceeds it.
    s.execute("develop.set", &json!({"control": "light.zoneBlacks", "value": 2.0})).unwrap();
    let warned = cache.read(&s, raw, open).unwrap();
    assert!(!Arc::ptr_eq(&safe, &warned));
    assert!(warned.warning);
    let reset = zones::command(&s, &ZoneAction::Reset { photo: raw, mask: None }).unwrap().unwrap();
    assert_eq!(reset.0, "develop.set");
    assert_eq!(
        reset.1,
        json!({"values": {
            "light.zoneBlacks": 0.0,
            "light.zoneShadows": 0.0,
            "light.zoneMidtones": 0.0,
            "light.zoneHighlights": 0.0,
            "light.zoneWhites": 0.0,
        }})
    );
    s.execute(reset.0, &reset.1).unwrap();
    assert!(!cache.read(&s, raw, open).unwrap().warning);
}

#[test]
fn mask_exposure_zones_warn_unless_invisible_or_empty_and_combine_with_global() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let id = PhotoId(raw.id);
    let mut cache = ZonesCache::default();
    let open = ZonesState { mask: None, open: true };

    // A visible mask with a component contributes its fall scaled by Amount.
    s.execute("mask.add", &json!({"kind": "radial"})).unwrap();
    let mask_id = s.develop_of(id).unwrap().masks[0].id;
    s.execute("mask.adjust", &json!({"id": mask_id, "values": {"zone_blacks": 2.0, "zone_shadows": 0.0, "amount": 100.0}})).unwrap();
    let masked = cache.read(&s, raw, open).unwrap();
    assert!(masked.warning, "a visible mask's 2 EV fall warns");
    let mask_view = cache.read(&s, raw, ZonesState { mask: Some(mask_id), open: true }).unwrap();
    assert!(!Arc::ptr_eq(&masked, &mask_view));
    assert_eq!(mask_view.mask, Some(mask_id));
    assert_eq!(mask_view.rows.len(), 5);
    assert_eq!(mask_view.rows[0].id.as_deref(), Some("zone_whites"));
    assert_eq!(mask_view.rows[4].id.as_deref(), Some("zone_blacks"));
    assert!((mask_view.rows[4].parameter.value - 2.0).abs() < 1e-9);
    assert!(masked.warning);

    // Invisible and empty-component masks with the same numbers are ignored.
    let mut d = (*s.develop_of(id).unwrap()).clone();
    let mut invisible = d.masks[0].clone();
    invisible.id = mask_id + 1;
    invisible.visible = false;
    let mut empty = d.masks[0].clone();
    empty.id = mask_id + 2;
    empty.components.clear();
    d.masks.push(invisible);
    d.masks.push(empty);
    s.set_develop(id, d, "Fixture extra masks").unwrap();
    let reset_mask = zones::command(&s, &ZoneAction::Reset { photo: raw, mask: Some(mask_id) }).unwrap().unwrap();
    assert_eq!(reset_mask.0, "mask.adjust");
    assert_eq!(
        reset_mask.1,
        json!({"id": mask_id, "values": {
            "zone_blacks": 0.0,
            "zone_shadows": 0.0,
            "zone_midtones": 0.0,
            "zone_highlights": 0.0,
            "zone_whites": 0.0,
        }})
    );
    s.execute(reset_mask.0, &reset_mask.1).unwrap();
    let quiet = cache.read(&s, raw, open).unwrap();
    assert!(!quiet.warning, "invisible and empty masks never warn");

    // Global and mask falls combine before comparing with the limit.
    s.execute("develop.set", &json!({"control": "light.zoneBlacks", "value": 0.99})).unwrap();
    s.execute("mask.adjust", &json!({"id": mask_id, "values": {"zone_blacks": 2.0, "amount": 50.0}})).unwrap();
    assert!(cache.read(&s, raw, open).unwrap().warning, "0.99 + 2 * 50% > 1.875");
    s.execute("mask.adjust", &json!({"id": mask_id, "values": {"amount": 40.0}})).unwrap();
    assert!(!cache.read(&s, raw, open).unwrap().warning, "0.99 + 2 * 40% <= 1.875");
}

#[test]
fn exposure_zones_snapshot_tracks_scope_and_rejects_unknown_masks() {
    let (s, photos) = session();
    let raw = photos[0];
    let mut cache = ZonesCache::default();
    let open = ZonesState { mask: None, open: true };
    let first = cache.read(&s, raw, open).unwrap();
    // Open/closed state and mask scope are part of the snapshot; unknown masks are refused.
    let closed = cache.read(&s, raw, ZonesState { mask: None, open: false }).unwrap();
    assert!(!closed.open);
    assert!(!Arc::ptr_eq(&closed, &first));
    assert!(cache.read(&s, raw, ZonesState { mask: Some(9999), open: true }).is_none());
    assert!(zones::command(&s, &ZoneAction::Toggle { photo: raw, mask: Some(9999) }).is_err());
    assert!(zones::command(&s, &ZoneAction::Reset { photo: raw, mask: Some(9999) }).is_err());
    assert_eq!(zones::read(&s, raw, open).unwrap().photo, raw);
    assert!(cache.read(&s, wrong_library(raw), open).is_none());
}

#[test]
fn zones_commands_validate_active_target_and_mask_membership() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let other = photos[2];
    assert_eq!(zones::command(&s, &ZoneAction::Toggle { photo: raw, mask: None }).unwrap(), None);
    let reset = zones::command(&s, &ZoneAction::Reset { photo: raw, mask: None }).unwrap().unwrap();
    assert_eq!(reset.0, "develop.set");
    s.execute("library.select", &json!({"ids": [other.id], "active": other.id})).unwrap();
    for action in [
        ZoneAction::Toggle { photo: raw, mask: None },
        ZoneAction::Reset { photo: raw, mask: None },
        ZoneAction::Toggle { photo: wrong_library(other), mask: None },
        ZoneAction::Reset { photo: wrong_library(other), mask: None },
    ] {
        assert!(zones::command(&s, &action).is_err(), "{action:?}");
    }
}

#[test]
fn color_and_channel_mixer_caches_reuse_and_invalidate_settings_and_state() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let mut color_cache = ColorCache::default();
    let color = color_cache.read(&s, raw).unwrap();
    assert_eq!(color.scalars.iter().map(|s| s.parameter.id).collect::<Vec<_>>(), ["color.vibrance", "color.saturation"]);
    assert!(Arc::ptr_eq(&color, &color_cache.read(&s, raw).unwrap()));
    s.execute("develop.set", &json!({"control": "color.vibrance", "value": 25.0})).unwrap();
    let color_edit = color_cache.read(&s, raw).unwrap();
    assert!(!Arc::ptr_eq(&color, &color_edit));
    assert!((color_edit.scalars[0].parameter.value - 25.0).abs() < 1e-9);
    assert!(color_cache.read(&s, wrong_library(raw)).is_none());
    assert_eq!(color::read(&s, raw).unwrap().photo, raw);

    let mut mixer_cache = ChannelMixerCache::default();
    let mixer = mixer_cache.read(&s, raw, ChannelMixerState::default()).unwrap();
    assert_eq!(mixer.scalars.len(), 9);
    assert_eq!(
        mixer.scalars.iter().map(|s| s.parameter.id).collect::<Vec<_>>(),
        [
            "channelMixer.red.red",
            "channelMixer.red.green",
            "channelMixer.red.blue",
            "channelMixer.green.red",
            "channelMixer.green.green",
            "channelMixer.green.blue",
            "channelMixer.blue.red",
            "channelMixer.blue.green",
            "channelMixer.blue.blue",
        ]
    );
    assert_eq!(mixer.scalars.iter().map(|s| s.label).collect::<Vec<_>>(), ["Red", "Green", "Blue", "Red", "Green", "Blue", "Red", "Green", "Blue"]);
    assert_eq!(mixer.scalars[1].spoken, Some("Red from Green"));
    assert_eq!(mixer.scalars[8].spoken, Some("Blue from Blue"));
    assert!(Arc::ptr_eq(&mixer, &mixer_cache.read(&s, raw, ChannelMixerState::default()).unwrap()));
    let picked = mixer_cache.read(&s, raw, ChannelMixerState { picker: true }).unwrap();
    assert!(!Arc::ptr_eq(&mixer, &picked));
    assert!(picked.picker);
    s.execute("develop.set", &json!({"control": "channelMixer.red.green", "value": 37.0})).unwrap();
    let edited = mixer_cache.read(&s, raw, ChannelMixerState { picker: true }).unwrap();
    assert!(!Arc::ptr_eq(&picked, &edited));
    assert!((edited.scalars[1].parameter.value - 37.0).abs() < 1e-9);
    assert!(mixer_cache.read(&s, wrong_library(raw), ChannelMixerState::default()).is_none());
    assert_eq!(channel_mixer::read(&s, raw, ChannelMixerState::default()).unwrap().photo, raw);
}

#[test]
fn channel_mixer_commands_map_picker_and_swap_and_refuse_other_targets() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let other = photos[2];
    let (cmd, params) = channel_mixer::command(&s, &ChannelMixerAction::TogglePicker { photo: raw, active: false }).unwrap().unwrap();
    assert_eq!((cmd, params), ("tool.mixerPicker", json!({})));
    assert_eq!(channel_mixer::command(&s, &ChannelMixerAction::TogglePicker { photo: raw, active: true }).unwrap(), None);
    let swap = channel_mixer::command(&s, &ChannelMixerAction::SwapRedBlue { photo: raw }).unwrap().unwrap();
    assert_eq!(swap, ("develop.mixerSwapRB", json!({})));
    s.execute("develop.set", &json!({"control": "channelMixer.red.red", "value": 120.0})).unwrap();
    s.execute("develop.set", &json!({"control": "channelMixer.blue.green", "value": -40.0})).unwrap();
    let before = s.develop_of(PhotoId(raw.id)).unwrap().channel_mixer;
    s.execute(swap.0, &swap.1).unwrap();
    let mixer = s.develop_of(PhotoId(raw.id)).unwrap().channel_mixer;
    assert_eq!((mixer.red, mixer.green, mixer.blue), (before.blue, before.green, before.red));

    s.execute("library.select", &json!({"ids": [other.id], "active": other.id})).unwrap();
    for action in [
        ChannelMixerAction::TogglePicker { photo: raw, active: false },
        ChannelMixerAction::SwapRedBlue { photo: raw },
        ChannelMixerAction::TogglePicker { photo: wrong_library(other), active: false },
        ChannelMixerAction::SwapRedBlue { photo: wrong_library(other) },
    ] {
        assert!(channel_mixer::command(&s, &action).is_err(), "{action:?}");
    }
    assert_eq!(Output::ALL.iter().map(|o| o.name()).collect::<Vec<_>>(), ["Red", "Green", "Blue"]);
}

#[test]
fn editor_rows_validate_the_active_target_and_report_bw_mixer() {
    let (mut s, photos) = session();
    let raw = photos[0];
    let other = photos[2];
    let row = editor::read(&s, raw, Editor::Curve, editor::State { open: true, side: false, dockable: true }).unwrap();
    assert_eq!((row.photo, row.editor, row.bw, row.open, row.dockable), (raw, Editor::Curve, false, true, true));
    assert_eq!(editor::command(&s, &EditorAction::Toggle { photo: raw, editor: Editor::Curve }).unwrap(), None);
    assert_eq!(editor::command(&s, &EditorAction::ToggleDock { photo: raw, editor: Editor::Mixer }).unwrap(), None);
    s.execute("develop.treatment", &json!({"bw": true})).unwrap();
    assert!(editor::read(&s, raw, Editor::Mixer, editor::State::default()).unwrap().bw);
    assert!(!editor::read(&s, raw, Editor::Grading, editor::State::default()).unwrap().bw);

    s.execute("library.select", &json!({"ids": [other.id], "active": other.id})).unwrap();
    for action in [
        EditorAction::Toggle { photo: raw, editor: Editor::Curve },
        EditorAction::ToggleDock { photo: raw, editor: Editor::Curve },
        EditorAction::Toggle { photo: wrong_library(other), editor: Editor::Curve },
        EditorAction::ToggleDock { photo: wrong_library(other), editor: Editor::Curve },
    ] {
        assert!(editor::command(&s, &action).is_err(), "{action:?}");
    }
    assert!(editor::read(&s, wrong_library(other), Editor::Curve, editor::State::default()).is_none());
}
