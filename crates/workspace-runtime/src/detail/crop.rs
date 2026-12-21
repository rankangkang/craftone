//! Crop, straighten and Guided Upright snapshots and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{DevelopSettings, controls},
};
use lightcraft_geom::CropGeometry as EngineGeometry;
use lightcraft_workspace_api::{
    PhotoRef,
    crop::CropGeometry,
    detail::{
        InteractionOwner, Point,
        crop::{CropSnapshot, CropState, CropTool, Guide, Intent, display_angle},
    },
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

struct Snapshot {
    photo: PhotoRef,
    revision: u64,
    active: Option<PhotoId>,
    settings: Arc<DevelopSettings>,
    state: CropState,
    view: Arc<CropSnapshot>,
}

/// Bounded single-snapshot cache for the Detail crop canvas.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: CropState) -> Option<Arc<CropSnapshot>> {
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
        let view = Arc::new(build(s, id, photo, revision, &settings, &state)?);
        self.snapshot = Some(Snapshot { photo, revision, active, settings, state, view: view.clone() });
        Some(view)
    }
}

/// Uncached snapshot for adapters and tests.
pub fn read(s: &Session, photo: PhotoRef, state: CropState) -> Option<CropSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    build(s, id, photo, s.catalog.revision, &settings, &state)
}

fn api_geometry(g: EngineGeometry) -> CropGeometry {
    CropGeometry { rect: [g.rect.x0, g.rect.y0, g.rect.x1, g.rect.y1], angle: g.angle }
}

fn finite_geometry(g: CropGeometry) -> bool {
    g.rect.iter().all(|v| v.is_finite()) && g.angle.is_finite()
}

fn engine_geometry(g: CropGeometry) -> EngineGeometry {
    EngineGeometry { rect: lightcraft_geom::Rect::new(g.rect[0], g.rect[1], g.rect[2], g.rect[3]), angle: g.angle }
}

fn guide_points(g: &(lightcraft_geom::Point, lightcraft_geom::Point)) -> Guide {
    Guide::new(Point::new(g.0.x, g.0.y), Point::new(g.1.x, g.1.y))
}

fn guide_json(g: Guide) -> [f64; 4] {
    [g.start.x, g.start.y, g.end.x, g.end.y]
}

fn build(s: &Session, id: PhotoId, photo: PhotoRef, revision: u64, d: &DevelopSettings, state: &CropState) -> Option<CropSnapshot> {
    s.catalog.photo(id)?;
    let stored = api_geometry(d.crop.geometry);
    let geometry = state.preview.filter(|g| finite_geometry(*g)).unwrap_or(stored);
    let guides: Vec<Guide> = d.geometry.guides.iter().map(guide_points).collect();
    let selected_guide = state.selected_guide.filter(|i| *i < guides.len());
    Some(CropSnapshot {
        photo,
        library_generation: s.library_generation(),
        revision,
        tool: state.tool,
        style: state.style,
        geometry,
        stored_geometry: stored,
        flip_h: d.crop.flip_h,
        flip_v: d.crop.flip_v,
        overlay: state.overlay,
        overlay_orientation: state.overlay_orientation,
        pan: state.pan,
        guides,
        selected_guide,
        size: state.size.clone().or_else(|| size_text(s, id, Some(geometry))),
        angle_label: angle_label(geometry.angle),
    })
}

fn finish_size(width: f64, height: f64) -> String {
    format!("{} × {} px", width.round().max(1.0) as u64, height.round().max(1.0) as u64)
}

/// The full-resolution output size with the crop currently shown, in pixels.
pub fn size_text(s: &Session, id: PhotoId, geometry: Option<CropGeometry>) -> Option<String> {
    let p = s.catalog.photo(id)?;
    let d = s.develop_of(id)?;
    let (w, h) = if let Some(geometry) = geometry.filter(|g| finite_geometry(*g)) {
        let mut effective = (*d).clone();
        effective.crop.geometry = engine_geometry(geometry);
        lightcraft_engine::pipeline::native_output_size(p.width.max(1) as usize, p.height.max(1) as usize, &effective)
    } else {
        lightcraft_engine::pipeline::native_output_size(p.width.max(1) as usize, p.height.max(1) as usize, &d)
    };
    Some(finish_size(w, h))
}

/// The straighten angle as shown by the rotation readout.
pub fn angle_label(angle: f64) -> String {
    let shown = controls::find("crop.angle").map_or_else(|| format!("{angle:.2}"), |spec| crate::edit::shown_value(spec, angle));
    let shown = if shown == "0" { "0.00".to_string() } else { shown };
    format!("{shown}°")
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

fn validate_owner(s: &Session, owner: InteractionOwner) -> Result<PhotoId, String> {
    let id = active_photo(s, owner.photo)?;
    if owner.serial == 0 || s.interaction_serial() != Some(owner.serial) || s.interaction.as_ref().is_none_or(|interaction| interaction.photo != id) {
        return Err("The crop gesture is no longer active".into());
    }
    Ok(id)
}

fn point_array(p: Point) -> Result<[f64; 2], String> {
    if !p.finite() {
        return Err("The crop gesture is no longer active".into());
    }
    Ok([p.x, p.y])
}

fn normalized_angle(angle: f64) -> Result<f64, String> {
    if !angle.is_finite() {
        return Err("The editing target has changed".into());
    }
    Ok(((angle.clamp(-45.0, 45.0)) * 100.0).round() / 100.0)
}

fn from_geometry(from: &CropGeometry) -> Result<Value, String> {
    if !finite_geometry(*from) {
        return Err("The editing target has changed".into());
    }
    Ok(json!({"rect": from.rect, "angle": from.angle}))
}

fn all_guides(guides: &[Guide]) -> Result<Vec<[f64; 4]>, String> {
    if guides.iter().any(|g| !g.finite()) {
        return Err("A guide must have finite endpoints".into());
    }
    Ok(guides.iter().copied().map(guide_json).collect())
}

/// Validate one crop / Guided Upright intent and map it to registered commands.
pub fn commands(s: &Session, intent: &Intent) -> Result<Vec<Command>, String> {
    match intent {
        Intent::Begin { photo, label } => {
            active_photo(s, *photo)?;
            if !matches!(*label, "Crop" | "Straighten") {
                return Err("Unknown crop interaction".into());
            }
            Ok(vec![("develop.beginInteraction", json!({"label": label}))])
        }
        Intent::Drag { photo, owner, handle, from, to, start, keep_ratio } => {
            validate_owner(s, *owner)?;
            if owner.photo != *photo {
                return Err("The crop gesture belongs to another photo".into());
            }
            if *handle > 8 || !finite_geometry(*start) {
                return Err("The crop gesture is no longer active".into());
            }
            let (from, to) = (point_array(*from)?, point_array(*to)?);
            Ok(vec![(
                "crop.drag",
                json!({
                    "handle": handle,
                    "from": from,
                    "to": to,
                    "start": start.rect,
                    "keepRatio": keep_ratio,
                    "interaction": owner.serial,
                }),
            )])
        }
        Intent::NewBox { photo, owner, from, to, keep_ratio } => {
            validate_owner(s, *owner)?;
            if owner.photo != *photo {
                return Err("The crop gesture belongs to another photo".into());
            }
            let (from, to) = (point_array(*from)?, point_array(*to)?);
            Ok(vec![(
                "crop.box",
                json!({
                    "from": from,
                    "to": to,
                    "keepRatio": keep_ratio,
                    "interaction": owner.serial,
                }),
            )])
        }
        Intent::Straighten { photo, owner, angle, from } => {
            validate_owner(s, *owner)?;
            if owner.photo != *photo {
                return Err("The crop gesture belongs to another photo".into());
            }
            let angle = normalized_angle(*angle)?;
            Ok(vec![("crop.straighten", json!({"angle": angle, "from": from_geometry(from)?, "interaction": owner.serial}))])
        }
        Intent::StraightenLine { photo, angle } => {
            active_photo(s, *photo)?;
            Ok(vec![("crop.straighten", json!({"angle": normalized_angle(*angle)?}))])
        }
        Intent::AutoStraighten { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("crop.autoStraighten", json!({}))])
        }
        Intent::Confirm { photo } => {
            active_photo(s, *photo)?;
            Ok(vec![("tool.done", json!({}))])
        }
        Intent::End { photo, owner } => {
            let id = validate_owner(s, *owner)?;
            if owner.photo != *photo || id != PhotoId(photo.id) {
                return Err("The crop gesture belongs to another photo".into());
            }
            Ok(vec![("develop.endInteraction", json!({"interaction": owner.serial}))])
        }
        Intent::Cancel { photo, owner } => {
            let id = validate_owner(s, *owner)?;
            if owner.photo != *photo || id != PhotoId(photo.id) {
                return Err("The crop gesture belongs to another photo".into());
            }
            Ok(vec![("develop.cancelInteraction", json!({"interaction": owner.serial}))])
        }
        Intent::SelectGuide { photo, index } => {
            let id = active_photo(s, *photo)?;
            let d = s.develop_of(id).ok_or("The editing target has changed")?;
            if index.is_some_and(|i| i >= d.geometry.guides.len()) {
                return Err("That perspective guide no longer exists".into());
            }
            Ok(Vec::new())
        }
        Intent::SetGuides { photo, guides, add } => {
            active_photo(s, *photo)?;
            let guides = all_guides(guides)?;
            let mut params = json!({"guides": guides});
            if *add {
                params["add"] = Value::Bool(true);
            }
            Ok(vec![("geometry.guides", params)])
        }
        Intent::MoveGuide { photo, index, end, guide } => {
            let id = active_photo(s, *photo)?;
            if *end > 1 || !guide.finite() {
                return Err("A guide needs two finite endpoints".into());
            }
            let d = s.develop_of(id).ok_or("The editing target has changed")?;
            if *index >= d.geometry.guides.len() {
                return Err("That perspective guide no longer exists".into());
            }
            let guides: Vec<Guide> = d.geometry.guides.iter().enumerate().map(|(i, g)| if i == *index { *guide } else { guide_points(g) }).collect();
            Ok(vec![("geometry.guides", json!({"guides": all_guides(&guides)?}))])
        }
        Intent::DeleteGuide { photo, index } => {
            let id = active_photo(s, *photo)?;
            let d = s.develop_of(id).ok_or("The editing target has changed")?;
            if *index >= d.geometry.guides.len() {
                return Err("That perspective guide no longer exists".into());
            }
            let guides: Vec<Guide> = d.geometry.guides.iter().enumerate().filter(|(i, _)| i != index).map(|(_, g)| guide_points(g)).collect();
            Ok(vec![("geometry.guides", json!({"guides": all_guides(&guides)?}))])
        }
        Intent::CycleRotationPointer { photo } => {
            active_photo(s, *photo)?;
            Ok(Vec::new())
        }
    }
}

/// The current display angle of a crop, including flips.
pub fn shown_angle(geometry: &CropGeometry, flip_h: bool, flip_v: bool) -> f64 {
    display_angle(geometry.angle, flip_h, flip_v)
}

/// The tool a Guided Upright guide belongs to.
pub fn guided_tool() -> CropTool {
    CropTool::GuidedUpright
}
