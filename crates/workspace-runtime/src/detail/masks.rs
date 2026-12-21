//! Region, Masking snapshot and registered-command adaptation.
use lightcraft_engine::{
    Session,
    catalog::Photo,
    develop::{
        BrushStroke as EngineStroke, DevelopSettings, Mask as EngineMask, MaskComponent, MaskOp as EngineOp, MaskShape as EngineShape, SegMask,
    },
};
use lightcraft_geom::{Orientation as EngineOrientation, Point as EnginePoint};
use lightcraft_workspace_api::{
    PhotoRef,
    detail::{
        Bounds, Point,
        masks::{
            BrushStroke, EditableShape, GradientGeometry, Intent as MaskIntent, Mask, MaskComponent as ApiComponent, MaskOp, MaskShape, MaskSnapshot,
            Orientation, PendingClicks, Region, RegionIntent, RegionKind, RegionSnapshot, component_pin, seg_center,
        },
    },
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

fn api_point(p: EnginePoint) -> Point {
    Point::new(p.x, p.y)
}

fn engine_point(p: Point) -> EnginePoint {
    EnginePoint::new(p.x, p.y)
}

fn api_bounds(r: lightcraft_geom::Rect) -> Bounds {
    Bounds::new(r.x0, r.y0, r.x1, r.y1)
}

fn api_orientation(o: EngineOrientation) -> Orientation {
    match o {
        EngineOrientation::Normal => Orientation::Normal,
        EngineOrientation::FlipH => Orientation::FlipH,
        EngineOrientation::Rotate180 => Orientation::Rotate180,
        EngineOrientation::FlipV => Orientation::FlipV,
        EngineOrientation::Transpose => Orientation::Transpose,
        EngineOrientation::Rotate90 => Orientation::Rotate90,
        EngineOrientation::Transverse => Orientation::Transverse,
        EngineOrientation::Rotate270 => Orientation::Rotate270,
    }
}

fn bounds_from_array(r: [f64; 4]) -> Bounds {
    Bounds::new(r[0], r[1], r[2], r[3])
}

fn seg_pin(seg: &SegMask) -> Option<Point> {
    let bounds = seg.bounds()?;
    let logits = seg.logits()?;
    seg_center(seg.side, bounds, &logits)
}

fn api_stroke(s: &EngineStroke) -> BrushStroke {
    BrushStroke {
        points: s.points.iter().copied().map(api_point).collect(),
        size: s.size,
        feather: s.feather,
        flow: s.flow,
        density: s.density,
        erase: s.erase,
        auto_mask: s.auto_mask,
        pressure: s.pressure.clone(),
    }
}

fn engine_stroke(s: &BrushStroke) -> EngineStroke {
    EngineStroke {
        points: s.points.iter().copied().map(engine_point).collect(),
        size: s.size,
        feather: s.feather,
        flow: s.flow,
        density: s.density,
        erase: s.erase,
        auto_mask: s.auto_mask,
        pressure: s.pressure.clone(),
    }
}

fn api_op(op: EngineOp) -> MaskOp {
    match op {
        EngineOp::Add => MaskOp::Add,
        EngineOp::Subtract => MaskOp::Subtract,
        EngineOp::Intersect => MaskOp::Intersect,
    }
}

pub fn api_shape(shape: &EngineShape) -> MaskShape {
    match shape {
        EngineShape::Brush { strokes } => MaskShape::Brush { strokes: strokes.iter().map(api_stroke).collect() },
        EngineShape::Linear { start, end } => MaskShape::Linear { start: api_point(*start), end: api_point(*end) },
        EngineShape::Radial { center, rx, ry, angle, feather, invert } => {
            MaskShape::Radial { center: api_point(*center), rx: *rx, ry: *ry, angle: *angle, feather: *feather, invert: *invert }
        }
        EngineShape::ColorRange { samples, refine } => MaskShape::ColorRange { samples: samples.clone(), refine: *refine },
        EngineShape::LuminanceRange { lo, hi, lo_feather, hi_feather } => {
            MaskShape::LuminanceRange { lo: *lo, hi: *hi, lo_feather: *lo_feather, hi_feather: *hi_feather }
        }
        EngineShape::DepthRange { lo, hi, feather } => MaskShape::DepthRange { lo: *lo, hi: *hi, feather: *feather },
        EngineShape::Object { bounds, hint, exclude, seg, .. } => MaskShape::Object {
            bounds: bounds.map(bounds_from_array),
            hint: hint.iter().copied().map(api_point).collect(),
            exclude: exclude.iter().copied().map(api_point).collect(),
            seg: seg.as_ref().and_then(seg_pin),
        },
        EngineShape::Prompt { text, seg, .. } => MaskShape::Prompt { text: text.clone(), seg: seg.as_ref().and_then(seg_pin) },
        EngineShape::People { person, parts, seg } => {
            MaskShape::People { person: *person, parts: parts.clone(), seg: seg.as_ref().and_then(seg_pin) }
        }
        EngineShape::Subject => MaskShape::Subject,
        EngineShape::Sky => MaskShape::Sky,
        EngineShape::Background => MaskShape::Background,
        EngineShape::Landscape { class } => MaskShape::Landscape { class: class.clone() },
    }
}

fn api_component(c: &MaskComponent) -> ApiComponent {
    ApiComponent { name: c.name.clone(), op: api_op(c.op), invert: c.invert, shape: api_shape(&c.shape) }
}

fn api_mask(m: &EngineMask) -> Mask {
    Mask {
        id: m.id,
        name: m.name.clone(),
        visible: m.visible,
        invert: m.invert,
        on_photo: m.on_photo,
        components: m.components.iter().map(api_component).collect(),
    }
}

pub fn engine_shape(shape: &EditableShape) -> EngineShape {
    match shape {
        EditableShape::Brush { strokes } => EngineShape::Brush { strokes: strokes.iter().map(engine_stroke).collect() },
        EditableShape::Linear { start, end } => EngineShape::Linear { start: engine_point(*start), end: engine_point(*end) },
        EditableShape::Radial { center, rx, ry, angle, feather, invert } => {
            EngineShape::Radial { center: engine_point(*center), rx: *rx, ry: *ry, angle: *angle, feather: *feather, invert: *invert }
        }
    }
}

/// The editable subset of an engine mask shape, for a host gesture mapping.
pub fn editable_shape(shape: &EngineShape) -> Option<EditableShape> {
    EditableShape::from_snapshot(&api_shape(shape))
}

/// Build a region snapshot from catalog metadata and the session's generation/revision.
pub fn regions_snapshot(library_generation: u64, revision: u64, photo: &Photo, orient: EngineOrientation, movable: bool) -> RegionSnapshot {
    RegionSnapshot {
        photo: PhotoRef { library: library_generation, id: photo.id.0 },
        library_generation,
        revision,
        orientation: api_orientation(orient),
        regions: photo
            .meta
            .regions
            .iter()
            .map(|r| Region {
                rect: api_bounds(r.rect),
                kind: match serde_json::to_value(&r.kind).ok() {
                    Some(Value::String(name)) if name == "Face" => RegionKind::Face,
                    Some(Value::String(name)) if name == "Pet" => RegionKind::Pet,
                    Some(Value::String(name)) if name == "Focus" => RegionKind::Focus,
                    _ => RegionKind::Other,
                },
                name: r.name.clone(),
                description: r.description.clone(),
            })
            .collect(),
        focus_box: photo.meta.focus.as_ref().map(|f| api_bounds(f.rect)),
        movable,
    }
}

/// Build a region snapshot from an already-resolved catalog photo.
pub fn regions_for(s: &Session, photo: &Photo, orient: EngineOrientation, movable: bool) -> RegionSnapshot {
    regions_snapshot(s.library_generation(), s.catalog.revision, photo, orient, movable)
}

/// Build the read-only regions snapshot for `photo`.
pub fn read_regions(s: &Session, photo: PhotoRef, movable: bool) -> Option<RegionSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let p = s.catalog.photo(id)?;
    let d = s.develop_of(id)?;
    Some(regions_for(s, p, d.orientation, movable))
}

/// Build the read-only Masking snapshot for `photo`.
pub fn read_masks(s: &Session, photo: PhotoRef) -> Option<MaskSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let d = s.develop_of(id)?;
    Some(read_masks_from(s, id, photo, &d))
}

/// Build the read-only Masking snapshot for `photo` from the settings shown this frame.
pub fn read_masks_for(s: &Session, photo: PhotoRef, d: &DevelopSettings) -> Option<MaskSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    Some(read_masks_from(s, id, photo, d))
}

/// Build the read-only Masking snapshot for `photo` from the settings shown this frame.
pub fn read_masks_from(s: &Session, id: lightcraft_engine::catalog::PhotoId, photo: PhotoRef, d: &DevelopSettings) -> MaskSnapshot {
    let active = s.active() == Some(id);
    let pending = active.then(|| s.segmenter.pending_clicks()).flatten().filter(|q| q.photo == id).map(|q| PendingClicks {
        photo,
        mask: q.mask,
        component: q.comp,
        bounds: q.bounds.map(bounds_from_array),
        hint: q.hint.iter().copied().map(api_point).collect(),
        exclude: q.exclude.iter().copied().map(api_point).collect(),
    });
    MaskSnapshot {
        photo,
        library_generation: s.library_generation(),
        revision: s.catalog.revision,
        active: active.then_some(s.active_mask).flatten(),
        masks: d.masks.iter().map(api_mask).collect(),
        pending,
    }
}

/// Current editable shape of one component in the active develop settings.
pub fn current_shape(s: &Session, photo: PhotoRef, mask: u32, component: usize) -> Option<EditableShape> {
    let id = super::active_photo(s, photo).ok()?;
    let d = s.develop_of(id)?;
    let c = d.masks.iter().find(|m| m.id == mask)?.components.get(component)?;
    EditableShape::from_snapshot(&api_shape(&c.shape))
}

/// Whether a mask currently stores coordinates on the photo.
pub fn mask_on_photo(s: &Session, photo: PhotoRef, mask: u32) -> Option<bool> {
    let id = super::active_photo(s, photo).ok()?;
    s.develop_of(id)?.masks.iter().find(|m| m.id == mask).map(|m| m.on_photo)
}

/// The newly selected mask's last component as an editable shape.
pub fn created_component(s: &Session, photo: PhotoRef) -> Option<(u32, usize, EditableShape)> {
    let id = super::active_photo(s, photo).ok()?;
    let mid = s.active_mask?;
    let d = s.develop_of(id)?;
    let m = d.masks.iter().find(|m| m.id == mid)?;
    let comp = m.components.len().checked_sub(1)?;
    let shape = EditableShape::from_snapshot(&api_shape(&m.components.last()?.shape))?;
    Some((mid, comp, shape))
}

/// Pin location of an engine mask shape, for the host compatibility helper.
pub fn shape_pin(shape: &EngineShape) -> Option<EnginePoint> {
    let p = component_pin(&api_shape(shape))?;
    Some(engine_point(p))
}

fn finite_points(points: &[Point]) -> bool {
    points.iter().all(|p| p.finite())
}

fn validate_mask(s: &Session, id: lightcraft_engine::catalog::PhotoId, mask: u32, component: Option<usize>) -> Result<(), String> {
    let d = s.develop_of(id).ok_or("The editing target has changed")?;
    let m = d.masks.iter().find(|m| m.id == mask).ok_or("That mask no longer exists")?;
    if component.is_some_and(|i| i >= m.components.len()) {
        return Err("That mask component no longer exists".into());
    }
    Ok(())
}

fn gradient_op(op: Option<&str>) -> Result<Option<&'static str>, String> {
    match op {
        None => Ok(None),
        Some("add") => Ok(Some("add")),
        Some("subtract") => Ok(Some("subtract")),
        Some("intersect") => Ok(Some("intersect")),
        Some(_) => Err("Unknown mask operation".into()),
    }
}

/// Validate one Masking intent and map it to registered commands.
pub fn commands(s: &Session, intent: &MaskIntent) -> Result<Vec<Command>, String> {
    match intent {
        MaskIntent::Select { photo, id } => {
            let p = super::active_photo(s, *photo)?;
            if let Some(mid) = id
                && !s.develop_of(p).is_some_and(|d| d.masks.iter().any(|m| m.id == *mid))
            {
                return Err("That mask no longer exists".into());
            }
            Ok(vec![("mask.select", json!({"id": id}))])
        }
        MaskIntent::BeginInteraction { photo, label } => {
            super::active_photo(s, *photo)?;
            if label.trim().is_empty() {
                return Err("An interaction needs a label".into());
            }
            Ok(vec![("develop.beginInteraction", json!({"label": label}))])
        }
        MaskIntent::EndInteraction { photo, owner } => {
            super::active_photo(s, *photo)?;
            let serial = super::owner_serial(s, *photo, *owner)?;
            let mut params = json!({});
            super::add_serial(&mut params, serial);
            Ok(vec![("develop.endInteraction", params)])
        }
        MaskIntent::UpdateShape { photo, owner, mask, component, shape } => {
            let p = super::active_photo(s, *photo)?;
            let serial = super::owner_serial(s, *photo, *owner)?;
            if !shape.finite() {
                return Err("The mask shape is not finite".into());
            }
            validate_mask(s, p, *mask, Some(*component))?;
            let shape = serde_json::to_value(engine_shape(shape)).map_err(|e| e.to_string())?;
            let mut params = json!({"id": mask, "component": component, "shape": shape});
            super::add_serial(&mut params, serial);
            Ok(vec![("mask.update", params)])
        }
        MaskIntent::DrawGradient { photo, owner, mask, component, kind, op, geometry } => {
            let p = super::active_photo(s, *photo)?;
            let serial = super::owner_serial(s, *photo, *owner)?;
            let op = gradient_op(*op)?;
            if let Some(mid) = mask {
                validate_mask(s, p, *mid, *component)?;
            } else if op.is_some() && s.active_mask.is_none() {
                return Err("No mask is selected".into());
            }
            if let Some(geometry) = geometry {
                let ok = match geometry {
                    GradientGeometry::Linear { start, end } => start.finite() && end.finite(),
                    GradientGeometry::Radial { center, rx, ry } => center.finite() && rx.is_finite() && ry.is_finite() && *rx > 0.0 && *ry > 0.0,
                };
                if !ok {
                    return Err("The gradient is not finite".into());
                }
            }
            let mut params = json!({"kind": kind.key()});
            if let Some(op) = op {
                params["op"] = json!(op);
                if let Some(mid) = mask {
                    params["id"] = json!(mid);
                }
            }
            if let Some(geometry) = geometry {
                match geometry {
                    GradientGeometry::Linear { start, end } => {
                        params["start"] = json!([start.x, start.y]);
                        params["end"] = json!([end.x, end.y]);
                    }
                    GradientGeometry::Radial { center, rx, ry } => {
                        params["center"] = json!([center.x, center.y]);
                        params["rx"] = json!(rx);
                        params["ry"] = json!(ry);
                    }
                }
            }
            super::add_serial(&mut params, serial);
            let command = if op.is_some() { "mask.addComponent" } else { "mask.add" };
            Ok(vec![(command, params)])
        }
        MaskIntent::BrushStroke { photo, owner, mask, component, stroke, connect, continue_stroke } => {
            let p = super::active_photo(s, *photo)?;
            let serial = super::owner_serial(s, *photo, *owner)?;
            if stroke.points.is_empty() || !finite_points(&stroke.points) {
                return Err("A brush stroke needs finite points".into());
            }
            if [stroke.size, stroke.feather, stroke.flow, stroke.density].iter().any(|v| !v.is_finite()) {
                return Err("The brush values are not finite".into());
            }
            if stroke.pressure.len() > stroke.points.len() || stroke.pressure.iter().any(|v| !v.is_finite()) {
                return Err("Brush pressure does not match the stroke".into());
            }
            if let Some(mid) = mask {
                validate_mask(s, p, *mid, *component)?;
            } else if component.is_some() {
                return Err("A component needs a selected mask".into());
            }
            let points: Vec<[f64; 2]> = stroke.points.iter().map(|p| [p.x, p.y]).collect();
            let mut params = json!({
                "points": points,
                "size": stroke.size,
                "feather": stroke.feather,
                "flow": stroke.flow,
                "density": stroke.density,
                "erase": stroke.erase,
                "autoMask": stroke.auto_mask,
                "pressure": stroke.pressure,
                "connect": connect,
                "continue": continue_stroke,
            });
            if let Some(mid) = mask {
                params["id"] = json!(mid);
            }
            if let Some(component) = component {
                params["component"] = json!(component);
            }
            super::add_serial(&mut params, serial);
            Ok(vec![("mask.brushStroke", params)])
        }
        MaskIntent::SampleColor { photo, mask, component, point, add } => {
            let p = super::active_photo(s, *photo)?;
            if !point.finite() || !(0.0..=1.0).contains(&point.x) || !(0.0..=1.0).contains(&point.y) {
                return Err("The sample is outside the photo".into());
            }
            if let Some(mid) = mask {
                validate_mask(s, p, *mid, *component)?;
            }
            let mut params = json!({"x": point.x, "y": point.y, "add": add});
            if let Some(mid) = mask {
                params["id"] = json!(mid);
            }
            if let Some(component) = component {
                params["component"] = json!(component);
            }
            Ok(vec![("mask.sampleColor", params)])
        }
        MaskIntent::ObjectPoint { photo, mask, point, exclude } => {
            let p = super::active_photo(s, *photo)?;
            if !point.finite() || !(0.0..=1.0).contains(&point.x) || !(0.0..=1.0).contains(&point.y) {
                return Err("The point is outside the photo".into());
            }
            if let Some(mid) = mask {
                validate_mask(s, p, *mid, None)?;
            }
            let mut params = json!({"x": point.x, "y": point.y, "exclude": exclude});
            if let Some(mid) = mask {
                params["id"] = json!(mid);
            }
            Ok(vec![("mask.objectPoint", params)])
        }
        MaskIntent::ObjectBox { photo, mask, component, bounds } => {
            let p = super::active_photo(s, *photo)?;
            if !bounds.finite()
                || bounds.x0 < 0.0
                || bounds.y0 < 0.0
                || bounds.x1 > 1.0
                || bounds.y1 > 1.0
                || bounds.x1 <= bounds.x0
                || bounds.y1 <= bounds.y0
            {
                return Err("The object box is outside the photo".into());
            }
            if let Some(mid) = mask {
                validate_mask(s, p, *mid, *component)?;
            }
            let mut params = json!({"bounds": [bounds.x0, bounds.y0, bounds.x1, bounds.y1]});
            if let Some(mid) = mask {
                params["id"] = json!(mid);
            }
            if let Some(component) = component {
                params["component"] = json!(component);
            }
            Ok(vec![("mask.objectBox", params)])
        }
    }
}

/// Validate one face/pet region edit and map it to registered commands.
pub fn region_commands(s: &Session, intent: &RegionIntent) -> Result<Vec<Command>, String> {
    let photo = intent.photo();
    let id = super::active_photo(s, photo)?;
    let p = s.catalog.photo(id).ok_or("The displayed photo has changed")?;
    match intent {
        RegionIntent::Remove { index, .. } => {
            if *index >= p.meta.regions.len() {
                return Err("That region no longer exists".into());
            }
            Ok(vec![("photo.removeRegion", json!({"id": id.0, "index": index}))])
        }
        RegionIntent::Resize { index, rect, .. } => {
            if *index >= p.meta.regions.len() || !rect.finite() {
                return Err("That region no longer exists".into());
            }
            Ok(vec![("photo.setRegion", json!({"id": id.0, "index": index, "rect": {"x0": rect.x0, "y0": rect.y0, "x1": rect.x1, "y1": rect.y1}}))])
        }
        RegionIntent::Name { index, name, .. } => {
            if *index >= p.meta.regions.len() {
                return Err("That region no longer exists".into());
            }
            Ok(vec![("faces.setName", json!({"id": id.0, "index": index, "name": name}))])
        }
        RegionIntent::SetUp { .. } => Ok(Vec::new()),
    }
}
