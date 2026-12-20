//! Monitor commands, display data and stale-target validation without the host UI.
use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    PhotoRef,
    histogram::{Clipping, ClippingSide, ZoneAction, ZoneActionKind},
    pixel_values::{PixelFormat, ReadoutText, Values},
    scopes::{
        ScopeAction, ScopeKind, ScopeSettings, ScopeSpace, ScopeSpaceId, TraceBrightness, VectorscopeChange, VectorscopeOrientation, WaveformChange,
        WaveformChannels,
    },
};
use lightcraft_workspace_runtime::{histogram, pixel_values, scopes};
use serde_json::json;

fn photo(s: &Session) -> PhotoRef {
    PhotoRef { library: s.library_generation(), id: s.active().unwrap_or_else(|| panic!("the demo library has an active photo")).0 }
}

fn execute_zone(s: &mut Session, action: ZoneAction) {
    for (command, params) in histogram::commands(s, &action).unwrap_or_else(|e| panic!("{action:?}: {e}")) {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"));
    }
}

#[test]
fn histogram_zones_drag_reset_and_cancel_drive_one_develop_interaction() {
    let mut s = Session::with_demo();
    let p = photo(&s);
    let zones = histogram::zones(&s, p).unwrap_or_else(|e| panic!("zones: {e}"));
    assert_eq!(zones.len(), 5);
    assert_eq!(zones[2].zone.control, "light.exposure");

    let undo = s.undo.len();
    execute_zone(&mut s, ZoneAction { photo: p, kind: ZoneActionKind::Begin { control: "light.exposure", value: 0.0 } });
    assert!(s.interaction.is_some(), "the drag holds the develop interaction open");
    execute_zone(&mut s, ZoneAction { photo: p, kind: ZoneActionKind::Set { control: "light.exposure", value: 1.256 } });
    assert_eq!(s.develop_of(s.active().unwrap()).unwrap().light.exposure, 1.26, "set lands on the control's steps");
    assert_eq!(s.undo.len(), undo, "the drag is not committed yet");
    execute_zone(&mut s, ZoneAction { photo: p, kind: ZoneActionKind::End { control: "light.exposure" } });
    assert!(s.interaction.is_none());
    assert_eq!(s.undo.len(), undo + 1, "one undo step for the whole drag");

    execute_zone(&mut s, ZoneAction { photo: p, kind: ZoneActionKind::Reset { control: "light.exposure", value: 0.0 } });
    assert_eq!(s.develop_of(s.active().unwrap()).unwrap().light.exposure, 0.0);
    assert_eq!(s.undo.len(), undo + 2, "reset is one undo step");
    assert!(s.interaction.is_none());

    execute_zone(&mut s, ZoneAction { photo: p, kind: ZoneActionKind::Begin { control: "light.shadows", value: 0.0 } });
    execute_zone(&mut s, ZoneAction { photo: p, kind: ZoneActionKind::Set { control: "light.shadows", value: 50.0 } });
    assert_eq!(s.develop_of(s.active().unwrap()).unwrap().light.shadows, 50.0);
    execute_zone(&mut s, ZoneAction { photo: p, kind: ZoneActionKind::Cancel { control: "light.shadows" } });
    assert!(s.interaction.is_none());
    assert_eq!(s.develop_of(s.active().unwrap()).unwrap().light.shadows, 0.0, "cancel restores the prior value");
    assert_eq!(s.undo.len(), undo + 2, "cancel adds no undo entry");

    assert!(histogram::commands(&s, &ZoneAction { photo: p, kind: ZoneActionKind::Begin { control: "no.such.zone", value: 0.0 } }).is_err());
    assert!(
        histogram::commands(&s, &ZoneAction { photo: p, kind: ZoneActionKind::Set { control: "light.exposure", value: f64::NAN } }).is_err(),
        "a non-finite drag value is refused"
    );
    assert!(histogram::camera_summary(&s, p).is_ok());
}

#[test]
fn histogram_clipping_scope_menu_and_stale_targets_are_validated() {
    let mut s = Session::with_demo();
    let p = photo(&s);
    let (both, out) = histogram::clipping(Clipping::default(), &json!({})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out, json!({"shadows": true, "highlights": true}));
    assert!(both.show && both.side.is_none());
    let (one, out) = histogram::clipping(both, &json!({"side": "shadows"})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out, json!({"shadows": false, "highlights": true}));
    assert_eq!(one.side, Some(ClippingSide::Highlights));
    assert_eq!(histogram::clipping(one, &json!({"side": "both"})), Err("view.clipping: side must be shadows or highlights".into()));
    assert_eq!(histogram::clipping_params(Some(ClippingSide::Shadows)), json!({"side": "shadows"}));
    assert_eq!(histogram::clipping_params(None), json!({}));

    let stack = lightcraft_workspace_api::scopes::ScopeStack::default();
    let ((command, params), next) = histogram::scope_menu(&s, p, &stack, ScopeKind::Vectorscope).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((command, params), ("view.vectorscope", json!({})));
    assert!(next.is_on(ScopeKind::Vectorscope) && next.front() == Some(ScopeKind::Vectorscope));
    let (_, both) = histogram::scope_menu(&s, p, &next, ScopeKind::Waveform).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(both.on(), [ScopeKind::Vectorscope, ScopeKind::Waveform]);
    assert_eq!(both.front(), Some(ScopeKind::Waveform));
    let (_, hidden) = histogram::scope_menu(&s, p, &both, ScopeKind::Waveform).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(hidden.on(), [ScopeKind::Vectorscope]);

    let other = s
        .visible_shared()
        .1
        .iter()
        .copied()
        .find(|id| *id != s.active().unwrap_or_else(|| panic!("active")))
        .unwrap_or_else(|| panic!("the demo library has another photo"));
    let inactive = PhotoRef { library: p.library, id: other.0 };
    assert!(histogram::zones(&s, inactive).is_ok(), "zones describe any photo in the library");
    assert!(histogram::scope_menu(&s, inactive, &stack, ScopeKind::Vectorscope).is_err(), "scope menu is tied to the active photo");
    assert!(histogram::commands(&s, &ZoneAction { photo: inactive, kind: ZoneActionKind::Begin { control: "light.exposure", value: 0.0 } }).is_err());
    let other_library = PhotoRef { library: p.library.wrapping_add(1), ..p };
    assert!(histogram::zones(&s, other_library).is_err());
    assert!(histogram::camera_summary(&s, other_library).is_err());
    assert!(histogram::scope_menu(&s, other_library, &stack, ScopeKind::Vectorscope).is_err());
}

#[test]
fn scopes_tabs_space_and_options_share_one_validated_model() {
    let mut state = ScopeSettings::default();
    let out = scopes::command(&mut state, "view.vectorscope", &json!({})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((out["show"].as_bool(), out["front"].as_bool(), out["space"].as_str()), (Some(true), Some(true), Some("srgb")));
    assert_eq!(state.stack.on(), [ScopeKind::Vectorscope]);
    configure_vectorscope_options(&mut state);
    configure_waveform_options(&mut state);
    configure_scope_space_and_order(&mut state);
    assert_scope_action_commands();
}

fn configure_vectorscope_options(state: &mut ScopeSettings) {
    let out = scopes::command(
        state,
        "view.vectorscope",
        &json!({
            "skinTones": false, "rings": true, "targets": false, "zoom": 2, "color": false,
            "extents": true, "brightness": "high", "orientation": "redRight"
        }),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((out["zoom"].as_u64(), out["brightness"].as_str(), out["orientation"].as_str()), (Some(2), Some("high"), Some("redRight")));
    assert_eq!(state.vectorscope.orientation, VectorscopeOrientation::RedRight);
    assert_eq!(state.vectorscope.brightness, TraceBrightness::High);
    assert!(!state.vectorscope.skin_tones && state.vectorscope.rings && state.vectorscope.extents && !state.vectorscope.color);
    let before = state.clone();
    for bad in
        [json!({"zoom": 3}), json!({"brightness": "max"}), json!({"orientation": "left"}), json!({"space": "proPhoto"}), json!({"skinTones": "no"})]
    {
        assert!(scopes::command(state, "view.vectorscope", &bad).is_err(), "{bad}");
        assert_eq!(*state, before, "{bad} must change nothing");
    }
}

fn configure_waveform_options(state: &mut ScopeSettings) {
    let out = scopes::command(state, "view.waveform", &json!({"show": true})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((out["show"].as_bool(), out["front"].as_bool()), (Some(true), Some(true)));
    assert_eq!(state.stack.on(), [ScopeKind::Vectorscope, ScopeKind::Waveform]);
    let out = scopes::command(state, "view.waveform", &json!({"channels": "rgb", "color": false, "graticule": false, "clipping": false, "gain": 2}))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((out["channels"].as_str(), out["gain"].as_f64()), (Some("rgb"), Some(2.0)));
    assert_eq!(state.waveform.channels, WaveformChannels::Rgb);
    assert!(!state.waveform.color && !state.waveform.graticule && !state.waveform.clipping);
    let before = state.clone();
    for bad in [json!({"channels": "cyan"}), json!({"gain": 3}), json!({"graticule": "off"}), json!({"space": "lab"})] {
        assert!(scopes::command(state, "view.waveform", &bad).is_err(), "{bad}");
        assert_eq!(*state, before, "{bad} must change nothing");
    }
}

fn configure_scope_space_and_order(state: &mut ScopeSettings) {
    scopes::command(state, "view.vectorscope", &json!({"space": "displayP3"})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state.space, ScopeSpaceId::DisplayP3);
    assert!(state.stack.is_on(ScopeKind::Vectorscope), "a space alone keeps the scope shown");
    let out = scopes::command(state, "view.waveform", &json!({"show": true})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out["space"], "displayP3", "both scopes report the shared space");
    let out = scopes::command(state, "view.scopeSpace", &json!({"space": "adobeRgb"})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out, json!({"space": "adobeRgb"}));
    assert_eq!(state.stack.on(), [ScopeKind::Vectorscope, ScopeKind::Waveform], "space changes no visibility");
    let before = state.clone();
    assert!(scopes::command(state, "view.scopeSpace", &json!({})).is_err());
    assert!(scopes::command(state, "view.scopeSpace", &json!({"space": "rec709"})).is_err());
    assert_eq!(*state, before);

    let out = scopes::command(state, "view.scopeFront", &json!({"scope": "vectorscope"})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out, json!({"front": "vectorscope", "on": ["vectorscope", "waveform"]}));
    assert_eq!(state.stack.front(), Some(ScopeKind::Vectorscope));
    assert!(scopes::command(state, "view.scopeFront", &json!({"scope": "parade"})).is_err());
    assert!(scopes::command(state, "view.scopeFront", &json!({})).is_err());
    assert_eq!(
        scopes::command(state, "view.vectorscope", &json!({"show": true, "space": "rec2020"})).map(|v| v["space"].clone()),
        Ok(json!("rec2020"))
    );
    scopes::command(state, "view.vectorscope", &json!({"show": false})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state.stack.front(), Some(ScopeKind::Waveform));
    assert!(scopes::command(state, "view.scopeFront", &json!({"scope": "vectorscope"})).is_err(), "an off scope cannot come forward");
}

fn assert_scope_action_commands() {
    let state = ScopeSettings {
        stack: lightcraft_workspace_api::scopes::ScopeStack::new(vec![ScopeKind::Vectorscope, ScopeKind::Waveform], Some(ScopeKind::Vectorscope)),
        ..ScopeSettings::default()
    };
    assert_eq!(scopes::action_command(&state, &ScopeAction::Toggle(ScopeKind::Waveform)).unwrap(), ("view.waveform", json!({})));
    assert_eq!(
        scopes::action_command(&state, &ScopeAction::Vectorscope(VectorscopeChange::Zoom(4))).unwrap(),
        ("view.vectorscope", json!({"zoom": 4}))
    );
    assert_eq!(
        scopes::action_command(&state, &ScopeAction::Waveform(WaveformChange::Channels(WaveformChannels::Red))).unwrap(),
        ("view.waveform", json!({"channels": "red"}))
    );
    assert_eq!(
        scopes::action_command(&state, &ScopeAction::Vectorscope(VectorscopeChange::Space(ScopeSpaceId::DisplayP3))).unwrap(),
        ("view.vectorscope", json!({"space": "displayP3"}))
    );
    assert_eq!(
        scopes::action_command(&state, &ScopeAction::Waveform(WaveformChange::Space(ScopeSpaceId::Rec2020))).unwrap(),
        ("view.waveform", json!({"space": "rec2020"}))
    );
    assert!(scopes::action_command(&state, &ScopeAction::Front(ScopeKind::Vectorscope)).is_ok());
    assert!(scopes::action_command(&ScopeSettings::default(), &ScopeAction::Front(ScopeKind::Waveform)).is_err());
}

#[test]
fn scope_refresh_and_pixel_readout_reject_stale_photos_and_libraries() {
    let mut s = Session::with_demo();
    let p = photo(&s);
    let state = ScopeSettings {
        stack: lightcraft_workspace_api::scopes::ScopeStack::new(vec![ScopeKind::Vectorscope], Some(ScopeKind::Vectorscope)),
        ..ScopeSettings::default()
    };
    for action in
        [ScopeAction::Toggle(ScopeKind::Waveform), ScopeAction::Front(ScopeKind::Vectorscope), ScopeAction::Vectorscope(VectorscopeChange::Zoom(2))]
    {
        assert!(scopes::scoped_command(&s, p, &state, &action).is_ok(), "{action:?}");
        assert!(scopes::scoped_command(&s, PhotoRef { library: p.library.wrapping_add(1), ..p }, &state, &action).is_err());
        assert!(scopes::scoped_command(&s, PhotoRef { id: p.id.wrapping_add(9999), ..p }, &state, &action).is_err());
    }
    assert_eq!(scopes::tab_command(&s, p, &state, ScopeKind::Vectorscope).unwrap(), ("view.scopeFront", json!({"scope": "vectorscope"})));

    let orange = [230u8, 130, 30];
    assert_eq!(pixel_values::values_in(PixelFormat::Rgb, orange, &ScopeSpace::SRGB), Values::Rgb { r: 230, g: 130, b: 30 });
    assert_eq!(pixel_values::values_text(PixelFormat::RgbPercent, orange, &ScopeSpace::SRGB, &ReadoutText::default()), "R 90.2%  G 51.0%  B 11.8%");
    let text = pixel_values::values_text(PixelFormat::Hsl, orange, &ScopeSpace::SRGB, &ReadoutText::default());
    assert!(text.starts_with("H 30") && text.contains("S 80%") && text.contains("L 51%"), "{text}");
    let lab = pixel_values::values_text(PixelFormat::Lab, orange, &ScopeSpace::SRGB, &ReadoutText::default());
    assert!(lab.starts_with("L ") && !lab.contains('-'), "{lab}");

    let p3_rgb = [200u8, 100, 50];
    let p3 = scopes::scope_space(ScopeSpaceId::DisplayP3);
    let readout = pixel_values::readout(PixelFormat::Rgb, p3_rgb, ScopeSpaceId::DisplayP3, "Display P3", &ReadoutText::default());
    assert_eq!(readout.format, PixelFormat::Rgb);
    assert_eq!(readout.values, "R 200  G 100  B 50", "RGB shows the encoded values of the chosen space");
    assert_eq!(readout.swatch, p3.to_srgb8(p3_rgb), "the swatch is converted to sRGB");
    assert_eq!(readout.space, ScopeSpaceId::DisplayP3);
    assert!(readout.accessible.contains("in Display P3") && readout.accessible.contains(&readout.values), "{}", readout.accessible);

    let other = s.visible_shared().1.iter().copied().find(|id| id.0 != p.id).unwrap_or_else(|| panic!("second photo"));
    let readout_for =
        |photo: PhotoRef| pixel_values::readout_for(&s, photo, orange, ScopeSpaceId::Srgb, PixelFormat::Lab, "sRGB", &ReadoutText::default());
    let active = readout_for(p).unwrap_or_else(|e| panic!("{e}"));
    assert!(active.values.starts_with("L ") && active.accessible == active.values, "sRGB needs no space suffix");
    assert!(readout_for(PhotoRef { library: p.library, id: other.0 }).is_err(), "inactive photo is not the edit target");
    assert!(readout_for(PhotoRef { library: p.library.wrapping_add(1), ..p }).is_err());

    let (show, format, out) = pixel_values::command(false, PixelFormat::Rgb, &json!({})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((show, format, out), (true, PixelFormat::Rgb, json!({"show": true, "format": "rgb"})));
    let (show, format, out) = pixel_values::command(true, PixelFormat::Rgb, &json!({"format": "hsl"})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((show, format, out), (true, PixelFormat::Hsl, json!({"show": true, "format": "hsl"})));
    let (show, format, _) = pixel_values::command(false, PixelFormat::Rgb, &json!({"show": false})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((show, format), (false, PixelFormat::Rgb));
    assert!(pixel_values::command(true, PixelFormat::Lab, &json!({"show": "false", "format": "hsl"})).is_err());
    assert!(pixel_values::command(true, PixelFormat::Lab, &json!({"format": "cmyk"})).is_err());
    assert_eq!(pixel_values::format_params(PixelFormat::RgbPercent), json!({"format": "rgbPercent"}));
    assert!(scopes::space_id(lightcraft_engine::pipeline::OutputSpace::ProPhoto).is_none());
    for space in ScopeSpaceId::ALL {
        assert_eq!(scopes::space_id(scopes::output_space(space)), Some(space));
    }
}
