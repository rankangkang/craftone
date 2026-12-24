//! Brush-wheel snapshot and registered-command adaptation.
use lightcraft_engine::{Session, develop::DevelopSettings};
use lightcraft_workspace_api::{
    PhotoRef,
    detail::{
        brush::{Intent, WheelSnapshot, WheelSpot},
        retouch::SpotMode,
    },
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Build the read-only brush-wheel snapshot for `photo`.
pub fn read(s: &Session, photo: PhotoRef) -> Option<WheelSnapshot> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let d = s.develop_of(id)?;
    Some(read_from(s, photo, &d))
}

/// Build the read-only brush-wheel snapshot from the settings shown this frame.
pub fn read_from(s: &Session, photo: PhotoRef, d: &DevelopSettings) -> WheelSnapshot {
    let active_id = crate::photos::resolve(s, photo).ok();
    WheelSnapshot {
        photo,
        library_generation: s.library_generation(),
        revision: s.catalog.revision,
        spots: d
            .spots
            .iter()
            .enumerate()
            .map(|(index, s)| WheelSpot {
                index,
                size: s.size,
                feather: s.feather,
                mode: match s.mode {
                    lightcraft_engine::develop::SpotMode::Remove => SpotMode::Remove,
                    lightcraft_engine::develop::SpotMode::Heal => SpotMode::Heal,
                    lightcraft_engine::develop::SpotMode::Clone => SpotMode::Clone,
                    lightcraft_engine::develop::SpotMode::Fill => SpotMode::Fill,
                },
            })
            .collect(),
        active_spot: s.active().and_then(|id| (Some(id) == active_id).then_some(s.active_spot).flatten().filter(|i| *i < d.spots.len())),
    }
}

/// Validate one brush-wheel intent and map it to registered commands.
pub fn commands(s: &Session, intent: &Intent) -> Result<Vec<Command>, String> {
    let photo = intent.photo();
    let id = super::active_photo(s, photo)?;
    let d = s.develop_of(id).ok_or("The editing target has changed")?;
    match intent {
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
        Intent::UpdateSpot { owner, index, size, feather, .. } => {
            let serial = super::owner_serial(s, photo, *owner)?;
            if *index >= d.spots.len() {
                return Err("That spot no longer exists".into());
            }
            if size.is_none() && feather.is_none() {
                return Err("The wheel update changes nothing".into());
            }
            let mut params = json!({"index": index});
            if let Some(size) = size {
                if !size.is_finite() {
                    return Err("The spot size is not finite".into());
                }
                params["size"] = json!(size);
            }
            if let Some(feather) = feather {
                if !feather.is_finite() {
                    return Err("The spot feather is not finite".into());
                }
                params["feather"] = json!(feather);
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
        Intent::ResizeBrush { kind, size, feather, .. } => {
            let (min, max) = kind.size_bounds();
            if !size.is_finite() || !(min..=max).contains(size) {
                return Err("The brush size is out of range".into());
            }
            if !feather.is_finite() || !(0.0..=100.0).contains(feather) {
                return Err("The brush feather is out of range".into());
            }
            Ok(Vec::new())
        }
    }
}
