//! Craftone workspace regression tests for the Kelvin temperature slider's chosen scale.

use std::time::Duration;

use serde_json::json;

use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_secs(120);

fn edit_panel() -> Headless {
    use lightcraft_catalog::{MediaKind, Op, Photo, PhotoId, Source};
    let mut app = LightcraftApp::new_workspace(lightcraft_engine::Session::with_demo(), Services { png: None, ..Default::default() });
    let id = PhotoId(app.session.catalog.photos().map(|p| p.id.0).max().unwrap_or(0) + 1);
    let path = std::env::temp_dir().join("lc-temp-slider-craftone").join("IMG_1.dng");
    let mut photo = Photo::new(id, Source::File { path: path.to_string_lossy().into_owned() }, "IMG_1.dng", "DNG", 6000, 4000, "2026-10-01T00:00:00");
    photo.kind = MediaKind::Raw;
    app.session.commit("setup", Op::AddPhoto { photo: Box::new(photo) }).unwrap();
    app.run("library.select", json!({"ids": [id.0]})).unwrap();
    app.run("workspace.develop", serde_json::Value::Null).unwrap();
    app.ui.open_sections = vec!["wb".to_string()];
    let mut h = Headless::new(app, [1280.0, 900.0], 1.0);
    h.settle(SETTLE);
    assert!(h.app.widgets.iter().any(|(id, _)| id == "slider:wb.temp"), "workspace Temp slider missing");
    h
}

fn widget(h: &Headless, id: &str) -> egui::Rect {
    h.app.widgets.iter().find(|(widget, _)| widget == id).map(|(_, rect)| *rect).unwrap_or_else(|| panic!("no widget {id}"))
}

fn temp(h: &Headless) -> f64 {
    let id = h.app.session.selection.active.unwrap();
    h.app.session.develop_of(id).unwrap().wb.temp
}

fn set_temp(h: &mut Headless, kelvin: f64) {
    let r = h.request("engine.execute", json!({"command": "develop.set", "params": {"control": "wb.temp", "value": kelvin}}), T);
    assert_eq!(r["ok"], true, "{r}");
    h.settle(SETTLE);
}

fn quantize(spec: &lightcraft_develop::ControlSpec, value: f64) -> f64 {
    spec.clamp((value / spec.step).round() * spec.step)
}

/// Settings ▸ Interface ▸ Temp slider scale reaches Craftone's workspace temperature slider: the painted
/// thumb is hit-testable at its scaled position, a track click maps back through the selected scale, and
/// a drag from that thumb lands on the scaled value rather than Lightroom's fixed track.
#[test]
fn workspace_temp_slider_respects_the_scale_setting_for_thumb_click_and_drag() {
    use lightcraft_develop::KelvinScale;

    let mut h = edit_panel();
    let spec = lightcraft_develop::controls::find("wb.temp").unwrap();
    for scale in [KelvinScale::Logarithmic, KelvinScale::Mired] {
        h.app.ui.settings.temp_scale = scale;
        h.settle(SETTLE);
        set_temp(&mut h, 15000.0);

        let thumb = spec.position_on(15000.0, scale);
        let click = h.request("ui.clickWidget", json!({"id": "slider:wb.temp", "fx": thumb}), T);
        assert_eq!(click["ok"], true, "{click}");
        h.settle(SETTLE);
        assert_eq!(temp(&h), 15000.0, "{scale:?}: clicking the scaled thumb must not jump to another track position");

        let click = h.request("ui.clickWidget", json!({"id": "slider:wb.temp", "fx": 0.5}), T);
        assert_eq!(click["ok"], true, "{click}");
        h.settle(SETTLE);
        let expected = quantize(spec, spec.value_at_on(0.5, scale));
        assert_eq!(temp(&h), expected, "{scale:?}: the track midpoint");

        set_temp(&mut h, 15000.0);
        let track = widget(&h, "slider:wb.temp");
        let dx = (0.75 - thumb) * f64::from(track.width());
        let drag = h.request("ui.dragWidget", json!({"id": "slider:wb.temp", "fx": thumb, "dx": dx, "steps": 12}), T);
        assert_eq!(drag["ok"], true, "{drag}");
        h.settle(SETTLE);
        let expected = quantize(spec, spec.value_at_on(0.75, scale));
        assert_eq!(temp(&h), expected, "{scale:?}: dragging from the scaled thumb");
    }
}
