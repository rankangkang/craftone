//! Crop and Geometry snapshots and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{DevelopSettings, Section, Upright as EngineUpright, controls},
};
use lightcraft_workspace_api::{
    PhotoRef,
    crop::{
        self, ASPECT_PRESETS, Action, AspectValue, Crop, CropEdit, CropGeometry, CropOverlay, CropStyle, GeometryControl, Upright, aspect_label,
        custom_aspect_bounds,
    },
    edit::EditPhase,
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// UI-owned crop presentation state that still belongs to the displayed photo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The effective lock, including the remembered ratio for an untouched crop.
    pub aspect: Option<(u32, u32)>,
    pub size: Option<String>,
    pub overlay: CropOverlay,
    pub overlay_orientation: u8,
    pub style: CropStyle,
    pub straighten_active: bool,
    pub drawing_guides: bool,
}

struct Snapshot {
    photo: PhotoRef,
    revision: u64,
    active: Option<PhotoId>,
    settings: Arc<DevelopSettings>,
    state: State,
    view: Arc<Crop>,
}

/// Bounded single-snapshot cache for Crop and Geometry.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: State) -> Option<Arc<Crop>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        let revision = s.catalog.revision;
        let active = s.active();
        if let Some(old) = &self.snapshot
            && old.photo == photo
            && old.revision == revision
            && old.active == active
            && old.state == state
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(s, id, photo, revision, &settings, state.clone())?);
        self.snapshot = Some(Snapshot { photo, revision, active, settings, state, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests.
pub fn read(s: &Session, photo: PhotoRef, state: State) -> Option<Crop> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    build(s, id, photo, s.catalog.revision, &settings, state)
}

fn build(s: &Session, id: PhotoId, photo: PhotoRef, revision: u64, d: &DevelopSettings, state: State) -> Option<Crop> {
    let image = s.catalog.photo(id)?;
    let (width, height) = (f64::from(image.width.max(1)), f64::from(image.height.max(1)));
    let original = if d.orientation.swaps_axes() { height / width } else { width / height };
    let aspect = state.aspect.or(d.crop.aspect);
    let angle_spec = controls::find("crop.angle")?;
    let angle = crate::edit::slider(angle_spec, d.crop.geometry.angle, true);
    let geometry_rows = controls::in_section(Section::Geometry)
        .filter(|spec| spec.id != "crop.angle")
        .map(|spec| {
            let value = controls::get(d, spec.id).unwrap_or(spec.default);
            crate::edit::slider(spec, value, true)
        })
        .collect();
    let rect = d.crop.geometry.rect;
    Some(Crop {
        photo,
        revision,
        active: s.active() == Some(id),
        aspect,
        aspect_label: aspect_label(aspect, Some(original)),
        size: state.size,
        flip_h: d.crop.flip_h,
        flip_v: d.crop.flip_v,
        angle,
        geometry: CropGeometry { rect: [rect.x0, rect.y0, rect.x1, rect.y1], angle: d.crop.geometry.angle },
        straighten_active: state.straighten_active,
        overlay: state.overlay,
        overlay_orientation: state.overlay_orientation,
        style: state.style,
        upright: upright(d.geometry.upright),
        guides: d.geometry.guides.len(),
        drawing_guides: state.drawing_guides,
        constrain_crop: d.geometry.constrain_crop,
        geometry_rows,
    })
}

pub const fn upright(mode: EngineUpright) -> Upright {
    match mode {
        EngineUpright::Off => Upright::Off,
        EngineUpright::Auto => Upright::Auto,
        EngineUpright::Guided => Upright::Guided,
        EngineUpright::Level => Upright::Level,
        EngineUpright::Vertical => Upright::Vertical,
        EngineUpright::Full => Upright::Full,
    }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

fn finish(s: &Session, photo: PhotoRef, interaction: Option<u64>, cancel: bool) -> Result<Vec<Command>, String> {
    let id = crate::photos::resolve(s, photo)?;
    let serial = interaction.ok_or("The editing target has changed")?;
    if s.interaction_serial() != Some(serial) || s.interaction.as_ref().is_none_or(|interaction| interaction.photo != id) {
        return Err("The editing target has changed".into());
    }
    Ok(vec![(if cancel { "develop.cancelInteraction" } else { "develop.endInteraction" }, json!({}))])
}

fn straighten_owned(s: &Session, id: PhotoId, interaction: Option<u64>) -> bool {
    let right_kind = s.interaction.as_ref().is_some_and(|running| running.photo == id && running.label == "Straighten");
    right_kind && interaction.is_none_or(|serial| s.interaction_serial() == Some(serial))
}

fn aspect_payload(value: AspectValue) -> Result<Value, String> {
    match value {
        AspectValue::Toggle => Ok(json!({"aspect": "toggle"})),
        AspectValue::Free => Ok(json!({"aspect": "free"})),
        AspectValue::Original => Ok(json!({"aspect": "original"})),
        AspectValue::Preset(key) => {
            if !ASPECT_PRESETS.iter().any(|(_, value)| *value == key && !matches!(*value, "free" | "original")) {
                return Err("The editing target has changed".into());
            }
            Ok(json!({"aspect": key}))
        }
        AspectValue::Custom { width, height } => {
            if !custom_aspect_bounds(width, height) {
                return Err("aspect numbers are out of range".into());
            }
            Ok(json!({"aspect": [width, height]}))
        }
    }
}

fn angle_value(value: f64) -> Result<f64, String> {
    if !value.is_finite() {
        return Err("The editing target has changed".into());
    }
    Ok(((value.clamp(crop::ANGLE_MIN, crop::ANGLE_MAX)) * 100.0).round() / 100.0)
}

fn crop_from(from: CropGeometry) -> Result<Value, String> {
    let rect_ok = from.rect.iter().all(|v| v.is_finite());
    if !rect_ok || !from.angle.is_finite() {
        return Err("The editing target has changed".into());
    }
    Ok(json!({"rect": from.rect, "angle": from.angle}))
}

fn crop_label(control: GeometryControl) -> &'static str {
    match control {
        GeometryControl::Angle => "Straighten",
        other => other.label(),
    }
}

fn edit_commands(s: &Session, edit: &CropEdit, straighten: bool) -> Result<Vec<Command>, String> {
    if straighten != (edit.control == GeometryControl::Angle) {
        return Err("The editing target has changed".into());
    }
    match edit.phase {
        EditPhase::End | EditPhase::Cancel => {
            let id = active_photo(s, edit.photo)?;
            let cancel = edit.phase == EditPhase::Cancel;
            if straighten {
                // Never cancel or end an interaction another gesture began. After `ui.set`
                // the host loses its owner token, so the same photo's "Straighten" label is
                // the strongest available identification.
                if !straighten_owned(s, id, edit.interaction) {
                    return Ok(Vec::new());
                }
                Ok(vec![(if cancel { "develop.cancelInteraction" } else { "develop.endInteraction" }, json!({}))])
            } else {
                finish(s, edit.photo, edit.interaction, cancel)
            }
        }
        EditPhase::Begin => {
            active_photo(s, edit.photo)?;
            let label = if straighten {
                crop_label(edit.control)
            } else {
                let spec = controls::find(edit.control.key()).ok_or("The editing target has changed")?;
                spec.label
            };
            Ok(vec![("develop.beginInteraction", json!({"label": label}))])
        }
        EditPhase::Set => {
            active_photo(s, edit.photo)?;
            let (set, label) = value_command(edit, straighten)?;
            if straighten && edit.from.is_some() {
                return Err("The editing target has changed".into());
            }
            Ok(vec![("develop.beginInteraction", json!({"label": label})), set, ("develop.endInteraction", json!({}))])
        }
        EditPhase::Direct => {
            active_photo(s, edit.photo)?;
            if straighten && edit.from.is_some() {
                return Err("The editing target has changed".into());
            }
            let (set, _) = value_command(edit, straighten)?;
            Ok(vec![set])
        }
        EditPhase::Live => {
            let id = active_photo(s, edit.photo)?;
            if !straighten {
                let serial = edit.interaction.ok_or("The editing target has changed")?;
                if s.interaction_serial() != Some(serial) || s.interaction.as_ref().is_none_or(|interaction| interaction.photo != id) {
                    return Err("The editing target has changed".into());
                }
            }
            let (set, _) = value_command(edit, straighten)?;
            Ok(vec![set])
        }
        EditPhase::Commit => {
            let id = active_photo(s, edit.photo)?;
            let (set, _) = value_command(edit, straighten)?;
            if straighten {
                let mut commands = vec![set];
                if straighten_owned(s, id, edit.interaction) {
                    commands.push(("develop.endInteraction", json!({})));
                }
                Ok(commands)
            } else {
                let serial = edit.interaction.ok_or("The editing target has changed")?;
                if s.interaction_serial() != Some(serial) || s.interaction.as_ref().is_none_or(|interaction| interaction.photo != id) {
                    return Err("The editing target has changed".into());
                }
                Ok(vec![set, ("develop.endInteraction", json!({}))])
            }
        }
    }
}

fn value_command(edit: &CropEdit, straighten: bool) -> Result<(Command, &'static str), String> {
    if straighten {
        let angle = angle_value(edit.value)?;
        let mut params = json!({"angle": angle});
        if let Some(from) = edit.from {
            params["from"] = crop_from(from)?;
        }
        Ok((("crop.straighten", params), crop_label(edit.control)))
    } else {
        let key = edit.control.key();
        if key == "crop.angle" {
            return Err("The editing target has changed".into());
        }
        let spec = controls::find(key).ok_or("The editing target has changed")?;
        if !edit.value.is_finite() {
            return Err("The editing target has changed".into());
        }
        Ok((("develop.set", json!({"control": key, "value": spec.clamp(edit.value)})), spec.label))
    }
}

/// Map one typed Crop action to its registered command(s), or validate a host-owned no-op.
pub fn commands(s: &Session, action: &Action) -> Result<Vec<Command>, String> {
    match action {
        Action::Aspect { photo, aspect } => {
            active_photo(s, *photo)?;
            Ok(vec![("crop.aspect", aspect_payload(*aspect)?)])
        }
        Action::RotateLeft { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("photo.rotateLeft", json!({}))])
        }
        Action::RotateRight { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("photo.rotateRight", json!({}))])
        }
        Action::FlipHorizontal { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("photo.flipHorizontal", json!({}))])
        }
        Action::FlipVertical { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("photo.flipVertical", json!({}))])
        }
        Action::SwapAspect { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("crop.rotateAspect", json!({}))])
        }
        Action::Reset { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("crop.reset", json!({}))])
        }
        Action::Straighten(edit) => edit_commands(s, edit, true),
        Action::AutoStraighten { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("crop.autoStraighten", json!({}))])
        }
        Action::ToggleStraightenTool { photo, .. }
        | Action::ToggleGuides { photo, .. }
        | Action::SetOverlay { photo, .. }
        | Action::SetStyle { photo, .. } => {
            active_photo(s, *photo)?;
            Ok(Vec::new())
        }
        Action::FlipOverlay { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("view.cropOverlayOrientation", json!({}))])
        }
        Action::SetUpright { photo, mode } => {
            active_photo(s, *photo)?;
            Ok(vec![("geometry.upright", json!({"mode": mode.key()}))])
        }
        Action::UpdateUpright { photo } => {
            let id = active_photo(s, *photo)?;
            let d = s.develop_of(id).ok_or("The editing target has changed")?;
            Ok(vec![("geometry.upright", json!({"mode": upright(d.geometry.upright).key()}))])
        }
        Action::ClearGuides { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("geometry.guides", json!({"guides": []}))])
        }
        Action::SetConstrainCrop { photo, on } => {
            active_photo(s, *photo)?;
            Ok(vec![("develop.merge", json!({"settings": {"geometry": {"constrain_crop": on}}, "label": "Constrain Crop"}))])
        }
        Action::Geometry(edit) => edit_commands(s, edit, false),
    }
}

/// Whether a crop angle value is safe to send as a finish-time scrub value.
pub fn angle_is_finite(value: f64) -> bool {
    angle_value(value).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_label_names_the_angle_as_straighten() {
        assert_eq!(crop_label(GeometryControl::Angle), "Straighten");
    }
}
