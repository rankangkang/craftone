//! Exposure Zones snapshots, tonal-order warning and reset commands for global and mask scopes.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{DevelopSettings, ZONE_CONTROLS, ZONE_FIELDS, controls},
};
use lightcraft_workspace_api::{
    PhotoRef,
    zones::{Action, Zones},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Which Exposure Zones group is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// `None` is the global Light zones; `Some(id)` is one mask's zones.
    pub mask: Option<u32>,
    pub open: bool,
}

struct Snapshot {
    photo: PhotoRef,
    settings: Arc<DevelopSettings>,
    state: State,
    view: Arc<Zones>,
}

/// Bounded single-snapshot cache for either Exposure Zones group.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, state: State) -> Option<Arc<Zones>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        if let Some(mask) = state.mask
            && !settings.masks.iter().any(|m| m.id == mask)
        {
            return None;
        }
        if let Some(old) = &self.snapshot
            && old.photo == photo
            && old.state == state
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(photo, &settings, state)?);
        self.snapshot = Some(Snapshot { photo, settings, state, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests that already hold a live session.
pub fn read(s: &Session, photo: PhotoRef, state: State) -> Option<Zones> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    build(photo, &settings, state)
}

fn build(photo: PhotoRef, d: &DevelopSettings, state: State) -> Option<Zones> {
    let mask = match state.mask {
        Some(id) => Some(d.masks.iter().find(|m| m.id == id)?),
        None => None,
    };
    let mut rows = Vec::with_capacity(ZONE_CONTROLS.len());
    for (&id, &field) in ZONE_CONTROLS.iter().zip(ZONE_FIELDS.iter()).rev() {
        let spec = controls::find(id)?;
        let value = match mask {
            Some(m) => lightcraft_engine::cmd::mask_effects::get(&m.adjust, field),
            None => controls::get(d, id).unwrap_or(spec.default),
        };
        let parameter = crate::edit::parameter(spec, value, true);
        rows.push(lightcraft_workspace_api::edit::Scalar {
            parameter,
            label: spec.label,
            id: mask.map(|_| field.to_owned()),
            spoken: None,
            shown: crate::edit::shown_value(spec, value),
            ramp: crate::edit::ramp(&spec.track),
        });
    }
    Some(Zones { photo, mask: state.mask, open: state.open, warning: tonal_warning(d), rows })
}

fn tonal_warning(d: &DevelopSettings) -> bool {
    let global = d.light.zones();
    (0..4).any(|i| {
        let mut fall = global[i] - global[i + 1];
        for m in d.masks.iter().filter(|m| m.visible && !m.components.is_empty()) {
            let z = m.adjust.zones();
            fall += (z[i] - z[i + 1]).max(0.0) * m.adjust.amount / 100.0;
        }
        fall > 1.875
    })
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

fn validate_mask(s: &Session, id: PhotoId, mask: Option<u32>) -> Result<(), String> {
    if let Some(mask) = mask
        && s.develop_of(id).is_none_or(|d| !d.masks.iter().any(|m| m.id == mask))
    {
        return Err("The mask no longer exists".into());
    }
    Ok(())
}

/// Map one Exposure Zones action to its UI state transition or registered reset command.
pub fn command(s: &Session, action: &Action) -> Result<Option<Command>, String> {
    match action {
        Action::Toggle { photo, mask } => {
            let id = active_photo(s, *photo)?;
            validate_mask(s, id, *mask)?;
            Ok(None)
        }
        Action::Reset { photo, mask } => {
            let id = active_photo(s, *photo)?;
            validate_mask(s, id, *mask)?;
            let command = match mask {
                Some(mask) => {
                    let values: serde_json::Map<String, Value> = ZONE_FIELDS.into_iter().map(|field| (field.to_owned(), json!(0.0))).collect();
                    ("mask.adjust", json!({"id": mask, "values": values}))
                }
                None => {
                    let values: serde_json::Map<String, Value> = ZONE_CONTROLS.into_iter().map(|control| (control.to_owned(), json!(0.0))).collect();
                    ("develop.set", json!({"values": values}))
                }
            };
            Ok(Some(command))
        }
    }
}
