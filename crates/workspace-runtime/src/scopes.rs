//! Scope command mapping, validation and colour-space models.
use lightcraft_engine::{
    Session,
    pipeline::{OutputSpace, OutputTrc},
};
use lightcraft_workspace_api::{
    PhotoRef,
    scopes::{
        ScopeAction, ScopeKind, ScopeRow, ScopeSettings, ScopeSpace, ScopeSpaceId, ScopeStack, ScopeTrc, TraceBrightness, VectorscopeChange,
        VectorscopeOrientation, VectorscopeSettings, WaveformChange, WaveformChannels, WaveformSettings, row_of,
    },
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// The API space id for one of the engine's output spaces, when the scopes support it.
pub fn space_id(space: OutputSpace) -> Option<ScopeSpaceId> {
    match space {
        OutputSpace::Srgb => Some(ScopeSpaceId::Srgb),
        OutputSpace::DisplayP3 => Some(ScopeSpaceId::DisplayP3),
        OutputSpace::AdobeRgb => Some(ScopeSpaceId::AdobeRgb),
        OutputSpace::Rec2020 => Some(ScopeSpaceId::Rec2020),
        OutputSpace::ProPhoto => None,
    }
}

pub fn output_space(space: ScopeSpaceId) -> OutputSpace {
    match space {
        ScopeSpaceId::Srgb => OutputSpace::Srgb,
        ScopeSpaceId::DisplayP3 => OutputSpace::DisplayP3,
        ScopeSpaceId::AdobeRgb => OutputSpace::AdobeRgb,
        ScopeSpaceId::Rec2020 => OutputSpace::Rec2020,
    }
}

/// The engine's scope colour-space maths as plain API data.
pub fn scope_space(space: ScopeSpaceId) -> ScopeSpace {
    let output = output_space(space);
    if output == OutputSpace::Srgb {
        return ScopeSpace::SRGB;
    }
    let rgb = output.rgb_space();
    let srgb = lightcraft_engine::color::SRGB;
    let trc = match output.trc() {
        OutputTrc::Srgb => ScopeTrc::Srgb,
        OutputTrc::Gamma(g) => ScopeTrc::Gamma(g),
        OutputTrc::Rec709 => ScopeTrc::Rec709,
    };
    ScopeSpace::new(rgb.luma().map(|v| v as f32), srgb.to_space(&rgb).to_f32(), rgb.to_space(&srgb).to_f32(), trc)
}

/// The settings class in the API.
pub fn settings(stack: ScopeStack, vectorscope: VectorscopeSettings, waveform: WaveformSettings, space: ScopeSpaceId) -> ScopeSettings {
    ScopeSettings { stack, vectorscope, waveform, space }
}

/// Validate that `photo` still belongs to the open library.
pub fn validate_library(s: &Session, photo: PhotoRef) -> Result<(), String> {
    if photo.library != s.library_generation() {
        return Err("The library changed before the scope action".into());
    }
    Ok(())
}

/// Validate that `photo` is still the active photo of the open library.
pub fn validate_active(s: &Session, photo: PhotoRef) -> Result<(), String> {
    validate_library(s, photo)?;
    let id = lightcraft_engine::catalog::PhotoId(photo.id);
    if s.active() != Some(id) || s.catalog.photo(id).is_none() {
        return Err("The editing target has changed".into());
    }
    Ok(())
}

/// An optional true/false parameter: absent or null is `None`, anything else is refused.
fn bool_param(command: &str, p: &Value, key: &str) -> Result<Option<bool>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(other) => Err(format!("{command}: `{key}` must be true or false, not {other}")),
    }
}

/// An optional `space` parameter, limited to the four scopes spaces.
fn space_param(command: &str, p: &Value) -> Result<Option<ScopeSpaceId>, String> {
    match p.get("space") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .and_then(OutputSpace::parse)
            .and_then(space_id)
            .map(Some)
            .ok_or_else(|| format!("{command}: `space` must be srgb, displayP3, adobeRgb or rec2020")),
    }
}

/// Whether the scope is on after a `view.*` command: `show` when given, else toggled with no
/// params, or as it is when a setting changed.
fn shown_after(stack: &ScopeStack, command: &str, p: &Value, scope: ScopeKind, changed: bool) -> Result<bool, String> {
    let on = stack.is_on(scope);
    Ok(bool_param(command, p, "show")?.unwrap_or(if changed { on } else { !on }))
}

fn set_shown(stack: &mut ScopeStack, scope: ScopeKind, show: bool) {
    match (show, stack.is_on(scope)) {
        (true, false) => stack.show(scope),
        (false, true) => stack.hide(scope),
        _ => {}
    }
}

fn scope_result(state: &ScopeSettings, scope: ScopeKind) -> Value {
    let mut out = match scope {
        ScopeKind::Vectorscope => {
            let set = state.vectorscope;
            json!({
                "orientation": set.orientation.id(),
                "skinTones": set.skin_tones,
                "rings": set.rings,
                "targets": set.targets,
                "zoom": set.zoom,
                "color": set.color,
                "extents": set.extents,
                "brightness": set.brightness.id(),
            })
        }
        ScopeKind::Waveform => {
            let set = state.waveform;
            json!({
                "channels": set.channels.id(),
                "color": set.color,
                "graticule": set.graticule,
                "clipping": set.clipping,
                "gain": set.gain,
            })
        }
    };
    if let Some(o) = out.as_object_mut() {
        o.insert("show".into(), json!(state.stack.is_on(scope)));
        o.insert("front".into(), json!(state.stack.front() == Some(scope)));
        o.insert("space".into(), json!(state.space.id()));
    }
    out
}

/// `view.vectorscope {show?, skinTones?, rings?, targets?, zoom?: 1 | 2 | 4, color?, extents?,
/// brightness?: low | normal | high, orientation?: "standard" | "redRight", space?: ...}`.
fn vectorscope(state: &mut ScopeSettings, p: &Value) -> Result<Value, String> {
    const COMMAND: &str = "view.vectorscope";
    let mut set = state.vectorscope;
    let mut changed = false;
    if let Some(v) = p.get("orientation").filter(|v| !v.is_null()) {
        set.orientation =
            v.as_str().and_then(VectorscopeOrientation::parse).ok_or_else(|| format!("{COMMAND}: `orientation` must be standard or redRight"))?;
        changed = true;
    }
    for (key, field) in [
        ("skinTones", &mut set.skin_tones),
        ("rings", &mut set.rings),
        ("targets", &mut set.targets),
        ("color", &mut set.color),
        ("extents", &mut set.extents),
    ] {
        if let Some(on) = bool_param(COMMAND, p, key)? {
            *field = on;
            changed = true;
        }
    }
    if let Some(z) = p.get("zoom").filter(|v| !v.is_null()) {
        set.zoom = z
            .as_u64()
            .and_then(|z| u8::try_from(z).ok())
            .filter(|z| VectorscopeSettings::ZOOMS.contains(z))
            .ok_or_else(|| format!("{COMMAND}: `zoom` must be 1, 2 or 4"))?;
        changed = true;
    }
    if let Some(b) = p.get("brightness").filter(|v| !v.is_null()) {
        set.brightness = b.as_str().and_then(TraceBrightness::parse).ok_or_else(|| format!("{COMMAND}: `brightness` must be low, normal or high"))?;
        changed = true;
    }
    let space = space_param(COMMAND, p)?;
    changed |= space.is_some();
    let show = shown_after(&state.stack, COMMAND, p, ScopeKind::Vectorscope, changed)?;
    state.vectorscope = set;
    if let Some(space) = space {
        state.space = space;
    }
    set_shown(&mut state.stack, ScopeKind::Vectorscope, show);
    Ok(scope_result(state, ScopeKind::Vectorscope))
}

/// `view.waveform {show?, channels?, color?, graticule?, clipping?, gain?, space?}`.
fn waveform(state: &mut ScopeSettings, p: &Value) -> Result<Value, String> {
    const COMMAND: &str = "view.waveform";
    let mut set = state.waveform;
    let mut changed = false;
    for (key, field) in [("color", &mut set.color), ("graticule", &mut set.graticule), ("clipping", &mut set.clipping)] {
        if let Some(on) = bool_param(COMMAND, p, key)? {
            *field = on;
            changed = true;
        }
    }
    if let Some(c) = p.get("channels").filter(|v| !v.is_null()) {
        set.channels =
            c.as_str().and_then(WaveformChannels::parse).ok_or_else(|| format!("{COMMAND}: `channels` must be luma, rgb, red, green or blue"))?;
        changed = true;
    }
    if let Some(g) = p.get("gain").filter(|v| !v.is_null()) {
        set.gain = g
            .as_f64()
            .map(|g| g as f32)
            .filter(|g| WaveformSettings::GAINS.contains(g))
            .ok_or_else(|| format!("{COMMAND}: `gain` must be 0.25, 0.5, 1, 2 or 4"))?;
        changed = true;
    }
    let space = space_param(COMMAND, p)?;
    changed |= space.is_some();
    let show = shown_after(&state.stack, COMMAND, p, ScopeKind::Waveform, changed)?;
    state.waveform = set;
    if let Some(space) = space {
        state.space = space;
    }
    set_shown(&mut state.stack, ScopeKind::Waveform, show);
    Ok(scope_result(state, ScopeKind::Waveform))
}

/// `view.scopeFront {scope: "vectorscope" | "waveform"}`.
fn front(state: &mut ScopeSettings, p: &Value) -> Result<Value, String> {
    const COMMAND: &str = "view.scopeFront";
    let scope = p
        .get("scope")
        .and_then(Value::as_str)
        .and_then(ScopeKind::parse)
        .ok_or_else(|| format!("{COMMAND}: `scope` must be vectorscope or waveform"))?;
    if !state.stack.bring_to_front(scope) {
        return Err(format!("{COMMAND}: the {} is not on; turn it on first", row_of(scope).label));
    }
    let on: Vec<&str> = state.stack.on().iter().map(|s| s.id()).collect();
    Ok(json!({"front": scope.id(), "on": on}))
}

/// `view.scopeSpace {space}`: choose the shared colour space without changing which scopes show.
fn scope_space_command(state: &mut ScopeSettings, p: &Value) -> Result<Value, String> {
    const COMMAND: &str = "view.scopeSpace";
    let space = space_param(COMMAND, p)?.ok_or_else(|| format!("{COMMAND}: `space` is required"))?;
    state.space = space;
    Ok(json!({"space": space.id()}))
}

/// Parse and apply one registered scope command. A bad value changes nothing.
pub fn command(state: &mut ScopeSettings, id: &str, p: &Value) -> Result<Value, String> {
    match id {
        "view.vectorscope" => vectorscope(state, p),
        "view.waveform" => waveform(state, p),
        "view.scopeFront" => front(state, p),
        "view.scopeSpace" => scope_space_command(state, p),
        _ => Err(format!("{id}: not a scope command")),
    }
}

/// The registered command params for one vectorscope change.
fn vectorscope_params(change: VectorscopeChange) -> Value {
    match change {
        VectorscopeChange::Orientation(v) => json!({"orientation": v.id()}),
        VectorscopeChange::SkinTones(v) => json!({"skinTones": v}),
        VectorscopeChange::Rings(v) => json!({"rings": v}),
        VectorscopeChange::Targets(v) => json!({"targets": v}),
        VectorscopeChange::Zoom(v) => json!({"zoom": v}),
        VectorscopeChange::Color(v) => json!({"color": v}),
        VectorscopeChange::Extents(v) => json!({"extents": v}),
        VectorscopeChange::Brightness(v) => json!({"brightness": v.id()}),
        VectorscopeChange::Space(v) => json!({"space": v.id()}),
    }
}

fn waveform_params(change: WaveformChange) -> Value {
    match change {
        WaveformChange::Channels(v) => json!({"channels": v.id()}),
        WaveformChange::Color(v) => json!({"color": v}),
        WaveformChange::Graticule(v) => json!({"graticule": v}),
        WaveformChange::Clipping(v) => json!({"clipping": v}),
        WaveformChange::Gain(v) => json!({"gain": v}),
        WaveformChange::Space(v) => json!({"space": v.id()}),
    }
}

/// The registered command for one typed scope surface action.
pub fn action_command(state: &ScopeSettings, action: &ScopeAction) -> Result<Command, String> {
    Ok(match action {
        ScopeAction::Toggle(kind) => (row_of(*kind).command, json!({})),
        ScopeAction::Front(kind) => {
            if !state.stack.is_on(*kind) {
                return Err(format!("the {} is not on; turn it on first", row_of(*kind).label));
            }
            ("view.scopeFront", json!({"scope": kind.id()}))
        }
        ScopeAction::Vectorscope(change) => ("view.vectorscope", vectorscope_params(*change)),
        ScopeAction::Waveform(change) => ("view.waveform", waveform_params(*change)),
    })
}

/// The command for a scope surface action tied to `photo`; rejected when the photo or library is stale.
pub fn scoped_command(s: &Session, photo: PhotoRef, state: &ScopeSettings, action: &ScopeAction) -> Result<Command, String> {
    validate_active(s, photo)?;
    action_command(state, action)
}

/// The command for a tab-strip click, tied to `photo`.
pub fn tab_command(s: &Session, photo: PhotoRef, state: &ScopeSettings, kind: ScopeKind) -> Result<Command, String> {
    scoped_command(s, photo, state, &ScopeAction::Front(kind))
}

/// The scope row metadata for a kind.
pub fn row(kind: ScopeKind) -> &'static ScopeRow {
    row_of(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_space_matches_the_engine_math() {
        for space in ScopeSpaceId::ALL {
            let api = scope_space(space);
            let engine = output_space(space).scope_space();
            assert_eq!(api.luma, engine.luma);
            assert_eq!(api.from_srgb, engine.from_srgb);
            assert_eq!(api.to_srgb, engine.to_srgb);
            for rgb in [[255, 0, 0], [20, 180, 90], [128, 128, 128]] {
                assert_eq!(api.to_srgb8(rgb), engine.to_srgb8(rgb), "{space:?} {rgb:?}");
                assert_eq!(api.from_srgb8(rgb), engine.from_srgb8(rgb), "{space:?} {rgb:?}");
            }
            assert_eq!(api.targets(), engine.targets());
        }
    }
}
