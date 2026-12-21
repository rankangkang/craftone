//! Remove spots, Red Eye and Pet Eye snapshots and registered-command adaptation.
use lightcraft_engine::{
    Session,
    develop::{DevelopSettings, SpotMode as EngineSpotMode},
};
use lightcraft_geom::Point as EnginePoint;
use lightcraft_workspace_api::{
    PhotoRef,
    detail::{
        Point,
        retouch::{Eye, EyeSnapshot, Intent, Spot, SpotMode, SpotSnapshot, SpotUpdate},
    },
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

fn api_point(p: EnginePoint) -> Point {
    Point::new(p.x, p.y)
}

fn api_mode(mode: EngineSpotMode) -> SpotMode {
    match mode {
        EngineSpotMode::Remove => SpotMode::Remove,
        EngineSpotMode::Heal => SpotMode::Heal,
        EngineSpotMode::Clone => SpotMode::Clone,
        EngineSpotMode::Fill => SpotMode::Fill,
    }
}

fn api_spot(s: &lightcraft_engine::develop::Spot) -> Spot {
    Spot {
        mode: api_mode(s.mode),
        points: s.points.iter().copied().map(api_point).collect(),
        size: s.size,
        feather: s.feather,
        opacity: s.opacity,
        source_offset: s.source_offset.map(api_point),
        auto_source: s.auto_source,
    }
}

fn api_eye(e: &lightcraft_engine::develop::RedEye) -> Eye {
    Eye {
        center: api_point(e.center),
        rx: e.rx,
        ry: e.ry,
        pupil_size: e.pupil_size,
        darken: e.darken,
        pet: e.pet,
        catchlight: e.catchlight.map(api_point),
    }
}

/// Build the read-only Remove overlay snapshot for `photo`.
pub fn read_spots(s: &Session, photo: PhotoRef) -> Option<SpotSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let d = s.develop_of(id)?;
    Some(read_spots_from(s, id, photo, &d))
}

/// Build the read-only Remove overlay snapshot for `photo` from the settings shown this frame.
pub fn read_spots_for(s: &Session, photo: PhotoRef, d: &DevelopSettings) -> Option<SpotSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    Some(read_spots_from(s, id, photo, d))
}

/// Build the read-only Remove overlay snapshot from the settings shown this frame.
pub fn read_spots_from(s: &Session, id: lightcraft_engine::catalog::PhotoId, photo: PhotoRef, d: &DevelopSettings) -> SpotSnapshot {
    SpotSnapshot {
        photo,
        library_generation: s.library_generation(),
        revision: s.catalog.revision,
        spots: d.spots.iter().map(api_spot).collect(),
        active: (s.active() == Some(id)).then_some(s.active_spot).flatten().filter(|i| *i < d.spots.len()),
    }
}

/// Build the read-only Red Eye snapshot for `photo`.
pub fn read_eyes(s: &Session, photo: PhotoRef, selected: usize, pet: bool) -> Option<EyeSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let d = s.develop_of(id)?;
    Some(read_eyes_from(s, id, photo, &d, selected, pet))
}

/// Build the read-only Red Eye snapshot for `photo` from the settings shown this frame.
pub fn read_eyes_for(s: &Session, photo: PhotoRef, d: &DevelopSettings, selected: usize, pet: bool) -> Option<EyeSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    Some(read_eyes_from(s, id, photo, d, selected, pet))
}

/// Build the read-only Red Eye snapshot from the settings shown this frame.
pub fn read_eyes_from(
    s: &Session,
    id: lightcraft_engine::catalog::PhotoId,
    photo: PhotoRef,
    d: &DevelopSettings,
    selected: usize,
    pet: bool,
) -> EyeSnapshot {
    EyeSnapshot {
        photo,
        library_generation: s.library_generation(),
        revision: s.catalog.revision,
        eyes: d.red_eye.iter().map(api_eye).collect(),
        selected: (s.active() == Some(id) && selected < d.red_eye.len()).then_some(selected),
        pet,
    }
}

pub fn added_index(value: &Value) -> usize {
    value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize
}

fn finite_point(p: Point) -> bool {
    p.finite()
}

fn finite_pair(p: (f64, f64)) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

/// Validate one Remove / Red Eye intent and map it to registered commands.
pub fn commands(s: &Session, intent: &Intent) -> Result<Vec<Command>, String> {
    let photo = intent.photo();
    let id = super::active_photo(s, photo)?;
    let d = s.develop_of(id).ok_or("The editing target has changed")?;
    match intent {
        Intent::AddSpot { mode, points, size, feather, opacity, .. } => {
            if points.is_empty() || !points.iter().all(|p| p.finite()) {
                return Err("A spot needs finite points".into());
            }
            if [*size, *feather, *opacity].iter().any(|v| !v.is_finite()) {
                return Err("The spot values are not finite".into());
            }
            let pts: Vec<[f64; 2]> = points.iter().map(|p| [p.x, p.y]).collect();
            Ok(vec![("spot.add", json!({"mode": mode.key(), "points": pts, "size": size, "feather": feather, "opacity": opacity}))])
        }
        Intent::SelectSpot { index, .. } => {
            if index.is_some_and(|i| i >= d.spots.len()) {
                return Err("That spot no longer exists".into());
            }
            Ok(vec![("spot.select", json!({"index": index}))])
        }
        Intent::BeginSpotEdit { index, .. } => {
            if *index >= d.spots.len() {
                return Err("That spot no longer exists".into());
            }
            Ok(vec![("develop.beginInteraction", json!({"label": "Edit Spot"}))])
        }
        Intent::UpdateSpot { owner, index, update, .. } => {
            let serial = super::owner_serial(s, photo, *owner)?;
            if *index >= d.spots.len() {
                return Err("That spot no longer exists".into());
            }
            let mut params = json!({"index": index});
            let mut any = false;
            let SpotUpdate { move_by, move_source, source, size, feather, opacity, mode } = update;
            if let Some(delta) = move_by {
                if !finite_pair(*delta) {
                    return Err("The spot move is not finite".into());
                }
                params["move"] = json!([delta.0, delta.1]);
                any = true;
            }
            if let Some(source) = source {
                if !finite_pair(*source) {
                    return Err("The spot source is not finite".into());
                }
                params["source"] = json!([source.0, source.1]);
                any = true;
            }
            if let Some(delta) = move_source {
                if !finite_pair(*delta) {
                    return Err("The spot source move is not finite".into());
                }
                params["moveSource"] = json!([delta.0, delta.1]);
                any = true;
            }
            if let Some(size) = size {
                if !size.is_finite() {
                    return Err("The spot size is not finite".into());
                }
                params["size"] = json!(size);
                any = true;
            }
            if let Some(feather) = feather {
                if !feather.is_finite() {
                    return Err("The spot feather is not finite".into());
                }
                params["feather"] = json!(feather);
                any = true;
            }
            if let Some(opacity) = opacity {
                if !opacity.is_finite() {
                    return Err("The spot opacity is not finite".into());
                }
                params["opacity"] = json!(opacity);
                any = true;
            }
            if let Some(mode) = mode {
                params["mode"] = json!(mode.key());
                any = true;
            }
            if !any {
                return Err("The spot update changes nothing".into());
            }
            super::add_serial(&mut params, serial);
            Ok(vec![("spot.update", params)])
        }
        Intent::EndSpotEdit { owner, .. } => {
            let serial = super::owner_serial(s, photo, *owner)?;
            let mut params = json!({});
            super::add_serial(&mut params, serial);
            Ok(vec![("develop.endInteraction", params)])
        }
        Intent::AddEye { center, rx, ry, pet, .. } => {
            if !center.finite() || !rx.is_finite() || !ry.is_finite() || *rx <= 0.0 || *ry <= 0.0 {
                return Err("The eye ellipse is not usable".into());
            }
            Ok(vec![("redeye.add", json!({"center": [center.x, center.y], "rx": rx, "ry": ry, "pet": pet}))])
        }
        Intent::SelectEye { index, .. } => {
            if *index >= d.red_eye.len() {
                return Err("That eye correction no longer exists".into());
            }
            Ok(Vec::new())
        }
        Intent::BeginEyeEdit { index, .. } => {
            if *index >= d.red_eye.len() {
                return Err("That eye correction no longer exists".into());
            }
            Ok(vec![("develop.beginInteraction", json!({"label": "Move Red Eye"}))])
        }
        Intent::MoveEye { owner, index, center, .. } => {
            let serial = super::owner_serial(s, photo, *owner)?;
            if *index >= d.red_eye.len() {
                return Err("That eye correction no longer exists".into());
            }
            if !finite_point(*center) {
                return Err("The eye centre is not finite".into());
            }
            let mut eyes = d.red_eye.clone();
            eyes[*index].center = EnginePoint::new(center.x, center.y);
            let mut params = json!({"settings": {"red_eye": eyes}, "label": "Move Red Eye"});
            super::add_serial(&mut params, serial);
            Ok(vec![("develop.merge", params)])
        }
        Intent::EndEyeEdit { owner, .. } => {
            let serial = super::owner_serial(s, photo, *owner)?;
            let mut params = json!({});
            super::add_serial(&mut params, serial);
            Ok(vec![("develop.endInteraction", params)])
        }
        Intent::DeleteEye { index, .. } => {
            if *index >= d.red_eye.len() {
                return Err("That eye correction no longer exists".into());
            }
            Ok(vec![("redeye.delete", json!({"index": index}))])
        }
    }
}
