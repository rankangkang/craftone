//! Lens Blur shape and refinement-brush snapshots and registered-command adaptation.
use lightcraft_engine::{Session, develop::DevelopSettings};
use lightcraft_workspace_api::{
    PhotoRef,
    detail::{
        Point,
        lens_blur::{BrushMode, BrushSettings, BrushSnapshot, FocusEllipse, Intent, ShapeSnapshot},
    },
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

fn api_area(area: lightcraft_engine::develop::FocusArea) -> FocusEllipse {
    FocusEllipse { center: Point::new(area.center.x, area.center.y), rx: area.rx, ry: area.ry }
}

/// Build the read-only Lens Blur focus-shape snapshot for `photo`.
pub fn read_shape(s: &Session, photo: PhotoRef) -> Option<ShapeSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let d = s.develop_of(id)?;
    Some(read_shape_from(s, photo, &d))
}

/// Build the read-only Lens Blur focus-shape snapshot from the settings shown this frame.
pub fn read_shape_from(s: &Session, photo: PhotoRef, d: &DevelopSettings) -> ShapeSnapshot {
    ShapeSnapshot {
        photo,
        library_generation: s.library_generation(),
        revision: s.catalog.revision,
        area: d.lens_blur.focus_area(d.crop_center()).map(api_area),
    }
}

/// Build the read-only Lens Blur brush snapshot for `photo`.
pub fn read_brush(s: &Session, photo: PhotoRef, brush: BrushSettings) -> Option<BrushSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let d = s.develop_of(id)?;
    Some(read_brush_from(s, photo, &d, brush))
}

/// Build the read-only Lens Blur brush snapshot from the settings shown this frame.
pub fn read_brush_from(s: &Session, photo: PhotoRef, _d: &DevelopSettings, brush: BrushSettings) -> BrushSnapshot {
    BrushSnapshot {
        photo,
        library_generation: s.library_generation(),
        revision: s.catalog.revision,
        mode: brush.mode,
        size: brush.size,
        feather: brush.feather,
        flow: brush.flow,
        amount: brush.amount,
        auto_mask: brush.auto_mask,
        pressure: brush.pressure,
    }
}

/// Validate one Lens Blur intent and map it to registered commands.
pub fn commands(s: &Session, intent: &Intent) -> Result<Vec<Command>, String> {
    let photo = intent.photo();
    super::active_photo(s, photo)?;
    match intent {
        Intent::BeginShape { .. } => Ok(vec![("develop.beginInteraction", json!({"label": "Lens Blur Shape"}))]),
        Intent::UpdateShape { owner, area, .. } => {
            let serial = super::owner_serial(s, photo, *owner)?;
            if !area.center.finite() || !area.rx.is_finite() || !area.ry.is_finite() {
                return Err("The Lens Blur shape is not finite".into());
            }
            let area = area.sanitized();
            let engine_area =
                lightcraft_engine::develop::FocusArea { center: lightcraft_geom::Point::new(area.center.x, area.center.y), rx: area.rx, ry: area.ry };
            let mut params = json!({
                "settings": {"lens_blur": {"area": engine_area}},
                "label": "Lens Blur Shape",
            });
            super::add_serial(&mut params, serial);
            Ok(vec![("develop.merge", params)])
        }
        Intent::EndShape { owner, .. } => {
            let serial = super::owner_serial(s, photo, *owner)?;
            let mut params = json!({});
            super::add_serial(&mut params, serial);
            Ok(vec![("develop.endInteraction", params)])
        }
        Intent::BrushStroke { owner, mode, points, size, feather, flow, amount, erase, auto_mask, pressure, .. } => {
            let serial = super::owner_serial(s, photo, *owner)?;
            if points.is_empty() || !points.iter().all(|p| p.finite()) {
                return Err("A Lens Blur stroke needs finite points".into());
            }
            if [*size, *feather, *flow, *amount].iter().any(|v| !v.is_finite()) {
                return Err("The Lens Blur brush values are not finite".into());
            }
            if pressure.len() > points.len() || pressure.iter().any(|v| !v.is_finite()) {
                return Err("Brush pressure does not match the stroke".into());
            }
            let pts: Vec<[f64; 2]> = points.iter().map(|p| [p.x, p.y]).collect();
            let mut params = json!({
                "mode": match mode { BrushMode::Focus => "focus", BrushMode::Blur => "blur" },
                "points": pts,
                "size": size,
                "feather": feather,
                "flow": flow,
                "amount": amount,
                "erase": erase,
                "autoMask": auto_mask,
                "pressure": pressure,
            });
            super::add_serial(&mut params, serial);
            Ok(vec![("lensBlur.brushStroke", params)])
        }
    }
}
