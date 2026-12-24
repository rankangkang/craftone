//! Histogram snapshots and registered command mapping for tonal zones, clipping and scope menus.
use lightcraft_engine::{Session, catalog::PhotoId, develop::controls};
use lightcraft_workspace_api::{
    PhotoRef,
    histogram::{CameraSummary, Clipping, ClippingSide, ZONES, ZoneAction, ZoneActionKind, ZoneControl, ZoneState, controlled_by_zone},
    scopes::{ScopeKind, ScopeStack, row_of},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Validate that `photo` belongs to the open library and still exists.
pub fn validate_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    crate::photos::resolve(s, photo)
}

/// Validate that `photo` is still the active photo of the open library.
pub fn validate_active(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = validate_photo(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

/// The five tonal zones with their live values and engine control specs.
pub fn zones(s: &Session, photo: PhotoRef) -> Result<[ZoneState; 5], String> {
    let id = validate_photo(s, photo)?;
    let settings = s.develop_of(id).unwrap_or_default();
    let mut out = Vec::with_capacity(5);
    for zone in ZONES {
        let Some(spec) = controls::find(zone.control) else { continue };
        let value = controls::get(&settings, spec.id).unwrap_or(spec.default);
        out.push(ZoneState {
            zone,
            label: spec.label,
            control: ZoneControl { min: spec.min, max: spec.max, default: spec.default, step: spec.step, decimals: spec.decimals },
            value,
        });
    }
    out.try_into().map_err(|_| "The histogram zones are unavailable".to_string())
}

/// The EXIF camera summary for the strip under the histogram.
pub fn camera_summary(s: &Session, photo: PhotoRef) -> Result<CameraSummary, String> {
    let id = validate_photo(s, photo)?;
    let Some(p) = s.catalog.photo(id) else {
        return Err("Photo no longer available".into());
    };
    let m = &p.meta;
    Ok(CameraSummary { iso: m.iso, focal_mm: m.focal_mm, aperture: m.aperture, shutter: m.shutter.clone() })
}

fn validate_zone(s: &Session, photo: PhotoRef, control: &str) -> Result<(&'static lightcraft_engine::develop::ControlSpec, PhotoId), String> {
    let id = validate_active(s, photo)?;
    if !controlled_by_zone(control) {
        return Err("Unknown histogram zone".into());
    }
    let spec = controls::find(control).ok_or("Unknown histogram zone")?;
    Ok((spec, id))
}

/// Map one tonal-zone action to registered develop commands: one interaction for a whole drag, a
/// single begin/set/end step for a double-click reset.
pub fn commands(s: &Session, action: &ZoneAction) -> Result<Vec<Command>, String> {
    let photo = action.photo;
    match action.kind {
        ZoneActionKind::Begin { control, .. } => {
            let (spec, _) = validate_zone(s, photo, control)?;
            Ok(vec![("develop.beginInteraction", json!({"label": spec.label}))])
        }
        ZoneActionKind::Set { control, value } => {
            let (spec, _) = validate_zone(s, photo, control)?;
            if !value.is_finite() {
                return Err("The editing target has changed".into());
            }
            let value = lightcraft_workspace_api::histogram::quantized(value, spec.min, spec.max, spec.step, spec.default);
            Ok(vec![("develop.set", json!({"control": control, "value": value}))])
        }
        ZoneActionKind::End { control } => {
            validate_zone(s, photo, control)?;
            Ok(vec![("develop.endInteraction", json!({}))])
        }
        ZoneActionKind::Cancel { control } => {
            validate_zone(s, photo, control)?;
            Ok(vec![("develop.cancelInteraction", json!({}))])
        }
        ZoneActionKind::Reset { control, .. } => {
            let (spec, _) = validate_zone(s, photo, control)?;
            Ok(vec![
                ("develop.beginInteraction", json!({"label": spec.label})),
                ("develop.set", json!({"control": control, "value": spec.default})),
                ("develop.endInteraction", json!({})),
            ])
        }
    }
}

/// `view.clipping`: with a side, toggle that warning; without one, clear both or turn both on.
pub fn clipping(state: Clipping, params: &Value) -> Result<(Clipping, Value), String> {
    let side = match params.get("side") {
        None => None,
        Some(Value::String(s)) if s == "shadows" => Some(ClippingSide::Shadows),
        Some(Value::String(s)) if s == "highlights" => Some(ClippingSide::Highlights),
        Some(_) => return Err("view.clipping: side must be shadows or highlights".into()),
    };
    let next = state.toggled(side);
    let result = json!({
        "shadows": next.enabled(ClippingSide::Shadows),
        "highlights": next.enabled(ClippingSide::Highlights),
    });
    Ok((next, result))
}

/// The registered `view.clipping` params for a corner click.
pub fn clipping_params(side: Option<ClippingSide>) -> Value {
    match side {
        Some(side) => json!({"side": side.id()}),
        None => json!({}),
    }
}

/// The registered toggle command for one row of the histogram's scope menu, with the resulting
/// stack. Rejected when the photo or library is stale.
pub fn scope_menu(s: &Session, photo: PhotoRef, stack: &ScopeStack, kind: ScopeKind) -> Result<(Command, ScopeStack), String> {
    validate_active(s, photo)?;
    let mut next = stack.clone();
    if next.is_on(kind) {
        next.hide(kind);
    } else {
        next.show(kind);
    }
    let row = row_of(kind);
    Ok(((row.command, json!({})), next))
}

/// Map the `view.clipping` command through the pure state transition.
pub fn clipping_command(state: Clipping, params: &Value) -> Result<(Clipping, Value), String> {
    clipping(state, params)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_toggles_both_or_one_side() {
        let (both, out) = clipping(Clipping::default(), &json!({})).unwrap();
        assert_eq!(out, json!({"shadows": true, "highlights": true}));
        let (one, out) = clipping(both, &json!({"side": "highlights"})).unwrap();
        assert_eq!(out, json!({"shadows": true, "highlights": false}));
        assert!(one.enabled(ClippingSide::Shadows));
        assert!(clipping(one, &json!({"side": "both"})).is_err());
    }
}
