//! Convert gestures and display values using the live engine control registry.
//! Only the shell submits commands, including begin/end, through its recorder.
use lightcraft_engine::{
    Session,
    develop::{ControlSpec, DevelopSettings, KelvinScale, MaskShape, Section, Track, controls},
};
use lightcraft_workspace_api::edit::{Adjustment, Gesture, Motion, Object, Parameter, Settings, SpotField, Target, Transfer};
use serde_json::{Value, json};

pub fn parameter(spec: &ControlSpec, value: f64, enabled: bool) -> Parameter {
    parameter_on(spec, value, enabled, KelvinScale::Lightroom)
}

pub fn parameter_on(spec: &ControlSpec, value: f64, enabled: bool, kelvin: KelvinScale) -> Parameter {
    Parameter {
        id: spec.id,
        value,
        default: spec.default,
        min: spec.min,
        max: spec.max,
        step: spec.step,
        position: spec.position_on(value, kelvin),
        enabled,
    }
}

pub fn global(settings: &DevelopSettings, id: &str, enabled: bool) -> Option<(&'static ControlSpec, Parameter)> {
    let spec = controls::find(id)?;
    Some((spec, parameter(spec, controls::get(settings, id).unwrap_or(spec.default), enabled)))
}

/// Relative temperature scale for rendered (non-raw) files: -100..100 maps through a mired shift.
pub const REL_TEMP: ControlSpec = ControlSpec {
    id: "wb.tempRel",
    label: "Temp",
    section: Section::Color,
    min: -100.0,
    max: 100.0,
    default: 0.0,
    step: 1.0,
    decimals: 0,
    track: Track::Temp,
};

/// Relative tint scale for rendered (non-raw) files.
pub const REL_TINT: ControlSpec = ControlSpec {
    id: "wb.tintRel",
    label: "Tint",
    section: Section::Color,
    min: -100.0,
    max: 100.0,
    default: 0.0,
    step: 1.0,
    decimals: 0,
    track: Track::Tint,
};

/// Resolve both registered develop controls and the two relative white-balance rows.
pub fn spec(id: &str) -> Option<&'static ControlSpec> {
    match id {
        "wb.tempRel" => Some(&REL_TEMP),
        "wb.tintRel" => Some(&REL_TINT),
        _ => controls::find(id),
    }
}

pub fn nudge_unit(spec: &ControlSpec) -> f64 {
    let step = spec.step.max(1e-9);
    if spec.id == "wb.temp" { 50. } else { ((spec.max - spec.min) / 200. / step).round().max(1.) * step }
}

pub fn resolve(spec: &ControlSpec, value: f64, motion: Motion) -> f64 {
    resolve_on(spec, value, motion, KelvinScale::Lightroom)
}

pub fn resolve_on(spec: &ControlSpec, value: f64, motion: Motion, kelvin: KelvinScale) -> f64 {
    let step = spec.step.max(1e-9);
    let raw = match motion {
        Motion::Reset => return spec.default,
        Motion::Position(p) => spec.value_at_on(p, kelvin),
        Motion::Nudge(n) => value + n * nudge_unit(spec),
        Motion::Typed(n) => n,
    };
    spec.clamp((raw / step).round() * step)
}

/// Resolve a linear presentation-only parameter (brush preferences and other UI-owned values).
pub fn resolve_display(parameter: Parameter, motion: Motion) -> f64 {
    let step = parameter.step.max(1e-9);
    let unit = ((parameter.max - parameter.min) / 200.0 / step).round().max(1.0) * step;
    let raw = match motion {
        Motion::Reset => parameter.default,
        Motion::Position(position) => parameter.min + position.clamp(0.0, 1.0) * (parameter.max - parameter.min),
        Motion::Nudge(n) => parameter.value + n * unit,
        Motion::Typed(value) => value,
    };
    spec_clamp((raw / step).round() * step, parameter.min, parameter.max)
}

/// A display parameter after live input, with its linear position kept in step.
pub fn shown_parameter(mut parameter: Parameter, value: f64) -> Parameter {
    parameter.value = spec_clamp(value, parameter.min, parameter.max);
    let span = (parameter.max - parameter.min).max(1e-12);
    parameter.position = ((parameter.value - parameter.min) / span).clamp(0.0, 1.0);
    parameter
}

fn spec_clamp(value: f64, min: f64, max: f64) -> f64 {
    if value.is_finite() { value.clamp(min, max) } else { min }
}

pub fn target(s: &Session, object: Object) -> Option<Target> {
    let photo = crate::photos::key(s, s.active()?);
    Some(Target { photo, object })
}

pub fn owns(s: &Session, g: &Gesture) -> bool {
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
pub fn change(s: &Session, g: &Gesture, adjustment: Adjustment<'_>, eye: usize, v: f64) -> Result<Command, String> {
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

pub fn ramp(t: &lightcraft_engine::develop::Track) -> lightcraft_workspace_api::edit::Ramp {
    use lightcraft_engine::develop::Track as T;
    use lightcraft_workspace_api::edit::Ramp as R;
    match *t {
        T::Plain | T::Centered => R::Plain,
        T::Temp => R::Temp,
        T::Tint => R::Tint,
        T::Gradient { from, to } => R::Gradient { from, to },
        T::Hue { band } => R::Hue { band },
        T::Sat { band } => R::Sat { band },
        T::Lum { band } => R::Lum { band },
        T::Rainbow => R::Rainbow,
    }
}
pub fn shown_value(spec: &ControlSpec, v: f64) -> String {
    let text = if spec.id == "wb.temp" { format!("{v:.0}") } else { spec.format(v).replace("+0.00", "0").replace("-0.00", "0") };
    if text == "+0" || text == "-0" { "0".to_string() } else { text }
}

/// Convert a live engine control spec into the standalone slider presentation.
pub fn slider(spec: &ControlSpec, value: f64, enabled: bool) -> lightcraft_workspace_api::edit::Slider {
    let shape = lightcraft_workspace_api::edit::SliderSpec {
        id: spec.id,
        label: spec.label,
        min: spec.min,
        max: spec.max,
        default: spec.default,
        step: spec.step,
        decimals: spec.decimals,
    };
    let mut out = shape.slider(value, enabled);
    out.shown = shown_value(spec, value);
    out.ramp = ramp(&spec.track);
    out
}

pub fn scalar(d: &DevelopSettings, id: &str, enabled: bool) -> Option<lightcraft_workspace_api::edit::Scalar> {
    let (spec, p) = global(d, id, enabled)?;
    Some(lightcraft_workspace_api::edit::Scalar {
        parameter: p,
        label: spec.label,
        id: None,
        spoken: None,
        shown: shown_value(spec, p.value),
        ramp: ramp(&spec.track),
    })
}
struct BasicSnapshot {
    stamp: lightcraft_workspace_api::saved::Stamp,
    settings: std::sync::Arc<DevelopSettings>,
    view: std::sync::Arc<lightcraft_workspace_api::edit::Basic>,
}
#[derive(Default)]
pub struct BasicCache(Option<BasicSnapshot>);
impl BasicCache {
    pub fn read(&mut self, s: &Session, id: lightcraft_engine::catalog::PhotoId) -> Option<std::sync::Arc<lightcraft_workspace_api::edit::Basic>> {
        let stamp = crate::saved::stamp(s, id);
        let d = s.develop_of(id)?;
        if let Some(old) = &self.0
            && old.stamp == stamp
            && std::sync::Arc::ptr_eq(&old.settings, &d)
        {
            return Some(old.view.clone());
        }
        let mut effects = Vec::new();
        for key in ["effects.texture", "effects.clarity", "effects.dehaze"] {
            if let Some(row) = scalar(&d, key, true) {
                effects.push(row)
            }
        }
        for key in ["vignette.amount", "vignette.midpoint", "vignette.feather", "vignette.roundness", "vignette.highlights"] {
            if let Some(row) = scalar(&d, key, key == "vignette.amount" || d.vignette.amount != 0.) {
                effects.push(row)
            }
        }
        for key in ["grain.amount", "grain.size", "grain.roughness"] {
            if let Some(row) = scalar(&d, key, key == "grain.amount" || d.grain.amount != 0.) {
                effects.push(row)
            }
        }
        let mut calibration = Vec::new();
        for key in [
            "calibration.shadowsTint",
            "calibration.redHue",
            "calibration.redSat",
            "calibration.greenHue",
            "calibration.greenSat",
            "calibration.blueHue",
            "calibration.blueSat",
        ] {
            if let Some(row) = scalar(&d, key, true) {
                calibration.push(row)
            }
        }
        use lightcraft_engine::develop::VignetteStyle as V;
        let vignette = match d.vignette.style {
            V::HighlightPriority => 0,
            V::ColorPriority => 1,
            V::PaintOverlay => 2,
        };
        let m = std::sync::Arc::new(lightcraft_workspace_api::edit::Basic { photo: stamp.photo, effects, calibration, vignette });
        self.0 = Some(BasicSnapshot { stamp, settings: d, view: m.clone() });
        Some(m)
    }
}
pub fn vignette_style(s: &Session, photo: lightcraft_workspace_api::PhotoRef, index: usize) -> Result<Command, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    use lightcraft_engine::develop::VignetteStyle as V;
    let style = [V::HighlightPriority, V::ColorPriority, V::PaintOverlay].get(index).ok_or("Unknown vignette style")?;
    Ok(("develop.merge", json!({"settings":{"vignette":{"style":style}}})))
}

pub fn section_change(s: &Session, r: lightcraft_workspace_api::edit::SectionChange) -> Result<Command, String> {
    let id = crate::photos::resolve(s, r.photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(("develop.sectionEnabled", json!({"section":r.section,"enabled":r.enabled})))
}
