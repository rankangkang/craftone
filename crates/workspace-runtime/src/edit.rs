//! Convert gestures and display values using the live engine control registry.
//! Only the shell submits commands, including begin/end, through its recorder.
use lightcraft_engine::{
    Session,
    develop::{ControlSpec, DevelopSettings, MaskShape, controls},
};
use lightcraft_workspace_api::edit::{Adjustment, Gesture, Motion, Object, Parameter, Settings, SpotField, Target, Transfer};
use serde_json::{Value, json};

pub fn parameter(spec: &ControlSpec, value: f64, enabled: bool) -> Parameter {
    Parameter { id: spec.id, value, default: spec.default, min: spec.min, max: spec.max, step: spec.step, position: spec.position(value), enabled }
}

pub fn global(settings: &DevelopSettings, id: &str, enabled: bool) -> Option<(&'static ControlSpec, Parameter)> {
    let spec = controls::find(id)?;
    Some((spec, parameter(spec, controls::get(settings, id).unwrap_or(spec.default), enabled)))
}

pub fn nudge_unit(spec: &ControlSpec) -> f64 {
    let step = spec.step.max(1e-9);
    if spec.id == "wb.temp" { 50. } else { ((spec.max - spec.min) / 200. / step).round().max(1.) * step }
}

pub fn resolve(spec: &ControlSpec, value: f64, motion: Motion) -> f64 {
    let step = spec.step.max(1e-9);
    let raw = match motion {
        Motion::Reset => return spec.default,
        Motion::Position(p) => spec.value_at(p),
        Motion::Nudge(n) => value + n * nudge_unit(spec),
    };
    spec.clamp((raw / step).round() * step)
}

pub fn target(s: &Session, object: Object) -> Option<Target> {
    let photo = crate::photos::key(s, s.active()?);
    Some(Target { photo, object })
}

pub fn owns(s: &Session, g: Gesture) -> bool {
    s.library_generation() == g.target.photo.library
        && s.interaction_serial() == Some(g.serial)
        && s.interaction.as_ref().is_some_and(|i| i.photo.0 == g.target.photo.id)
}

pub fn current(s: &Session, t: Target, eye: usize) -> bool {
    if target(s, t.object) != Some(t) {
        return false;
    }
    match t.object {
        Object::Global => true,
        Object::Mask(id) => s.active_mask == Some(id),
        Object::Component(id, index) => {
            s.active_mask == Some(id)
                && s.active().and_then(|photo| s.develop_of(photo)).is_some_and(|d| d.masks.iter().any(|m| m.id == id && index < m.components.len()))
        }
        Object::Spot(i) => s.active_spot == Some(i),
        Object::Eye(i) => eye == i && s.active().and_then(|photo| s.develop_of(photo)).is_some_and(|d| i < d.red_eye.len()),
    }
}

pub fn relative_temperature(k: f64) -> f64 {
    ((1e6 / 6500. - 1e6 / k) / 0.8).clamp(-100., 100.)
}
pub fn kelvin(r: f64) -> f64 {
    1e6 / (1e6 / 6500. - r * 0.8)
}

pub type Command = (&'static str, Value);
pub fn change(s: &Session, g: Gesture, adjustment: Adjustment<'_>, eye: usize, v: f64) -> Result<Command, String> {
    if !v.is_finite() || !owns(s, g) || g.target.object != adjustment.object() || !current(s, g.target, eye) {
        return Err("The editing target has changed".into());
    }
    let settings = || s.active().and_then(|id| s.develop_of(id)).ok_or("No photo selected");
    Ok(match adjustment {
        Adjustment::Global(control) => ("develop.set", json!({"control":control,"value":v})),
        Adjustment::Temperature => ("develop.set", json!({"control":"wb.temp","value":kelvin(v)})),
        Adjustment::Tint => ("develop.set", json!({"control":"wb.tint","value":v})),
        Adjustment::Mask(id, key) => ("mask.adjust", json!({"id":id,"values":{(key):v}})),
        Adjustment::Spot(i, field) => {
            if settings()?.spots.get(i).is_none() {
                return Err("Select a spot".into());
            }
            let (key, value) = match field {
                SpotField::Size => ("size", v / 1000.),
                SpotField::Opacity => ("opacity", v),
                SpotField::Feather => ("feather", v),
            };
            ("spot.update", json!({(key):value}))
        }
        Adjustment::Eye(i, field) => {
            let control = format!("redEye.{i}.{field}");
            ("develop.set", json!({"control":control,"value":v}))
        }
        Adjustment::Feather(id, index) => {
            let d = settings()?;
            let mut shape = d.masks.iter().find(|m| m.id == id).and_then(|m| m.components.get(index)).ok_or("Select a component")?.shape.clone();
            let MaskShape::Radial { feather, .. } = &mut shape else { return Err("Select a radial gradient".into()) };
            *feather = v;
            ("mask.update", json!({"id":id,"component":index,"shape":shape}))
        }
        Adjustment::CurvePoint { mask, channel, point: i, axis } => {
            let d = settings()?;
            let m = d.masks.iter().find(|m| m.id == mask).ok_or("Select a mask")?;
            let mut points = m
                .adjust
                .curves
                .as_ref()
                .map(|c| match channel {
                    "red" => &c.red,
                    "green" => &c.green,
                    "blue" => &c.blue,
                    _ => &c.luma,
                })
                .filter(|pts| pts.len() >= 2)
                .cloned()
                .unwrap_or_else(|| vec![[0., 0.], [1., 1.]]);
            if i >= points.len() || axis > 1 {
                return Err("Select a curve point".into());
            }
            let mut x = v / 255.;
            if axis == 0 {
                let lo = if i == 0 { 0. } else { points[i - 1][0] + 1e-5 };
                let hi = if i + 1 == points.len() { 1. } else { points[i + 1][0] - 1e-5 };
                x = if lo <= hi { x.clamp(lo, hi) } else { points[i][0] };
            }
            points[i][axis] = x;
            ("mask.adjust", json!({"id":mask,"values":{"curves":{(channel):points}}}))
        }
    })
}

pub fn local_groups(groups: &[String]) -> bool {
    groups.iter().any(|g| matches!(g.as_str(), "masks" | "spots"))
}
pub fn settings(request: Settings<'_>) -> Command {
    let mut p = json!({"groups":request.groups});
    if request.action != Transfer::Copy && local_groups(request.groups) {
        p["localMode"] = json!(if request.replace { "replace" } else { "merge" });
    }
    if request.preview {
        p["preview"] = json!(true);
    }
    (
        match request.action {
            Transfer::Sync => "develop.sync",
            Transfer::Paste => "develop.paste",
            Transfer::Copy => "develop.copy",
        },
        p,
    )
}

use lightcraft_workspace_api::edit::{Counts, Destination, LocalPreview};
fn counts(v: &Value) -> Counts {
    let n = |key: &str| v[key].as_u64().unwrap_or_default();
    Counts {
        added: n("added"),
        updated: n("updated"),
        removed: n("removed"),
        unchanged: n("unchanged"),
        conflicts: n("conflicts"),
        skipped: n("skipped"),
        outside: n("outside") != 0,
        unavailable: n("unavailable") != 0,
        no_source: n("no_source") != 0,
        incompatible: n("incompatible") != 0,
    }
}
/// Decode the registered command's result once, before it reaches the panel.
pub fn local_preview(v: &Value) -> LocalPreview {
    let photos = v["photos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some(Destination { photo: p["photo"].as_u64()?, masks: counts(&p["masks"]), spots: counts(&p["spots"]) }))
        .collect();
    LocalPreview { total: counts(v), photos }
}

pub fn sync_matches(
    s: &Session,
    library: u64,
    source: lightcraft_engine::catalog::PhotoId,
    selection: &[lightcraft_engine::catalog::PhotoId],
) -> bool {
    s.library_generation() == library && s.active() == Some(source) && s.selection.ids == selection
}
pub fn paste_matches(s: &Session, library: u64, clipboard: u64, selection: &[lightcraft_engine::catalog::PhotoId]) -> bool {
    s.library_generation() == library && s.clipboard_generation() == clipboard && crate::menu::targets(s) == selection
}

pub fn grading(key: &str, hue: f32, sat: f32) -> Command {
    ("develop.set", json!({"values": {format!("grading.{key}.hue"):hue.round(),format!("grading.{key}.sat"):sat.round()}}))
}

/// Only the shell borrows settings. The independent rows receive numeric summaries.
pub fn display_settings(s: &mut Session, id: lightcraft_engine::catalog::PhotoId) -> (std::sync::Arc<DevelopSettings>, bool) {
    use lightcraft_engine::develop::WbMode;
    let d = s.develop_of(id).unwrap_or_default();
    // a raw shown from its embedded JPEG (preview only) gets the rendered-file white balance scale
    let raw = s.catalog.photo(id).is_some_and(|p| p.develops_raw() && !p.relative_wb());
    let mut d = d;
    if d.wb.mode == WbMode::AsShot && s.catalog.photo(id).is_some_and(|p| p.relative_wb()) {
        let wb = &mut std::sync::Arc::make_mut(&mut d).wb;
        wb.temp = 6500.0;
        wb.tint = 0.0;
    } else if raw {
        // the Kelvin sliders show the white balance in effect: As Shot reads the file's as-shot white (the stored
        // numbers can predate a decoder update, or the camera's matrices giving the file its Kelvin scale), a
        // preset its Kelvin value, and a value written on the old relative scale the Kelvin it renders as
        let info = s.source_info(id);
        let (temp, tint) = lightcraft_engine::pipeline::local::effective_wb(&info, &d);
        let wb = &mut std::sync::Arc::make_mut(&mut d).wb;
        wb.temp = temp;
        wb.tint = tint;
    }
    (d, raw)
}
