//! Engine-facing Photo Merge option encoding, defaults, validation, and preview statistics.

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    merge::{
        self as engine_merge, Master as EngineMaster,
        stacking::{
            Mode as EngineMode,
            brush::{Action as EngineAction, Stroke as EngineStroke},
        },
    },
};
use lightcraft_workspace_api::dialogs::merge as api;
use serde_json::{Map, Value, json};

pub fn params(options: &api::MergeOptions) -> Value {
    let strokes: Vec<Value> = options
        .strokes
        .iter()
        .map(|stroke| {
            json!({
                "source": stroke.source,
                "action": stroke.action.as_str(),
                "radius": stroke.radius,
                "points": stroke.points.clone(),
            })
        })
        .collect();
    json!({
        "command": options.command,
        "mode": options.mode.as_str(),
        "darkFrame": options.dark_frame,
        "gapPixels": options.gap_pixels,
        "trailDecay": options.trail_decay,
        "sequence": options.sequence,
        "master": options.master.as_str(),
        "strokes": strokes,
        "disabled": options.disabled,
        "align": options.align,
        "deghost": options.deghost,
        "showOverlay": options.show_overlay,
        "autoSettings": options.auto_settings,
        "stack": options.stack,
        "projection": options.projection,
        "boundaryWarp": options.boundary_warp,
        "autoCrop": options.auto_crop,
        "fillEdges": options.fill_edges,
        "bracket": options.bracket,
        "maxMegapixels": options.max_megapixels,
    })
}

fn boolean_field(object: &Map<String, Value>, key: &str, default: bool) -> Result<bool, String> {
    match object.get(key) {
        None => Ok(default),
        Some(value) => value.as_bool().ok_or_else(|| format!("{key}: expected a boolean")),
    }
}

fn string_field(object: &Map<String, Value>, key: &str, default: &str) -> Result<String, String> {
    match object.get(key) {
        None => Ok(default.to_owned()),
        Some(value) => value.as_str().map(str::to_owned).ok_or_else(|| format!("{key}: expected a string")),
    }
}

fn float_field(object: &Map<String, Value>, key: &str, default: f64) -> Result<f64, String> {
    match object.get(key) {
        None => Ok(default),
        Some(value) => value.as_f64().ok_or_else(|| format!("{key}: expected a number")),
    }
}

fn unsigned_field<T: TryFrom<u64>>(object: &Map<String, Value>, key: &str, default: T) -> Result<T, String> {
    match object.get(key) {
        None => Ok(default),
        Some(value) => value.as_u64().and_then(|n| T::try_from(n).ok()).ok_or_else(|| format!("{key}: expected an unsigned integer")),
    }
}

fn optional_unsigned_field<T: TryFrom<u64>>(object: &Map<String, Value>, key: &str) -> Result<Option<T>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            value.as_u64().and_then(|n| T::try_from(n).ok()).map(Some).ok_or_else(|| format!("{key}: expected an unsigned integer or null"))
        }
    }
}

fn optional_float_field(object: &Map<String, Value>, key: &str) -> Result<Option<f64>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_f64().map(Some).ok_or_else(|| format!("{key}: expected a number or null")),
    }
}

fn disabled_field(object: &Map<String, Value>, key: &str) -> Result<Vec<usize>, String> {
    let Some(value) = object.get(key) else { return Ok(Vec::new()) };
    let Some(items) = value.as_array() else { return Err(format!("{key}: expected an array")) };
    items.iter().map(|item| item.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| format!("{key}: expected unsigned integers"))).collect()
}

fn stack_mode(mode: EngineMode) -> api::StackMode {
    match mode {
        EngineMode::Focus => api::StackMode::Focus,
        EngineMode::Mean => api::StackMode::Mean,
        EngineMode::RobustMean => api::StackMode::RobustMean,
        EngineMode::Median => api::StackMode::Median,
        EngineMode::Add => api::StackMode::Add,
        EngineMode::Lighten => api::StackMode::Lighten,
        EngineMode::Darken => api::StackMode::Darken,
        EngineMode::Screen => api::StackMode::Screen,
        EngineMode::StarTrails => api::StackMode::StarTrails,
    }
}

fn master(master: EngineMaster) -> api::Master {
    match master {
        EngineMaster::Auto => api::Master::Auto,
        EngineMaster::Dng32 => api::Master::Dng32,
        EngineMaster::Tiff32 => api::Master::Tiff32,
    }
}

fn brush_action(action: EngineAction) -> api::BrushAction {
    match action {
        EngineAction::Keep => api::BrushAction::Keep,
        EngineAction::Exclude => api::BrushAction::Exclude,
    }
}

fn strokes_field(object: &Map<String, Value>, key: &str) -> Result<Vec<api::Stroke>, String> {
    let Some(value) = object.get(key) else { return Ok(Vec::new()) };
    let strokes: Vec<EngineStroke> = serde_json::from_value(value.clone()).map_err(|error| format!("{key}: {error}"))?;
    Ok(strokes
        .into_iter()
        .map(|stroke| api::Stroke { source: stroke.source, action: brush_action(stroke.action), radius: stroke.radius, points: stroke.points })
        .collect())
}

/// Decode saved options with serde-compatible defaults; unknown keys are ignored and missing keys
/// take their defaults, while a present key of the wrong type rejects the whole object.
pub fn options_from_json(value: &Value) -> Result<api::MergeOptions, String> {
    let Some(object) = value.as_object() else { return Err("merge options must be an object".into()) };
    let mode = match object.get("mode") {
        None => api::StackMode::Focus,
        Some(value) => stack_mode(serde_json::from_value::<EngineMode>(value.clone()).map_err(|error| format!("mode: {error}"))?),
    };
    let master = match object.get("master") {
        None => api::Master::Auto,
        Some(value) => master(serde_json::from_value::<EngineMaster>(value.clone()).map_err(|error| format!("master: {error}"))?),
    };
    Ok(api::MergeOptions {
        command: string_field(object, "command", "merge.hdr")?,
        mode,
        dark_frame: optional_unsigned_field(object, "darkFrame")?,
        gap_pixels: unsigned_field(object, "gapPixels", 0)?,
        trail_decay: unsigned_field(object, "trailDecay", 0)?,
        sequence: boolean_field(object, "sequence", false)?,
        master,
        strokes: strokes_field(object, "strokes")?,
        disabled: disabled_field(object, "disabled")?,
        align: boolean_field(object, "align", true)?,
        deghost: string_field(object, "deghost", "none")?,
        show_overlay: boolean_field(object, "showOverlay", false)?,
        auto_settings: boolean_field(object, "autoSettings", true)?,
        stack: boolean_field(object, "stack", false)?,
        projection: string_field(object, "projection", "auto")?,
        boundary_warp: float_field(object, "boundaryWarp", 0.0)?,
        auto_crop: boolean_field(object, "autoCrop", true)?,
        fill_edges: boolean_field(object, "fillEdges", false)?,
        bracket: unsigned_field(object, "bracket", 0)?,
        max_megapixels: optional_float_field(object, "maxMegapixels")?,
        inspect_source: None,
    })
}

/// Last-saved options for a command, with local-only choices reset.
pub fn last_options(command: &str, saved: Option<&Value>) -> api::MergeOptions {
    let mut options = saved.and_then(|value| options_from_json(value).ok()).unwrap_or_default();
    options.command = command.to_owned();
    options.dark_frame = None;
    options.sequence = false;
    options.strokes.clear();
    options.disabled.clear();
    options.inspect_source = None;
    options
}

/// The options worth remembering for a later merge: local strokes, disabled frames, dark frame,
/// sequence export and 100% inspection are session-only.
pub fn defaults_to_save(options: &api::MergeOptions) -> Value {
    let mut defaults = options.clone();
    defaults.strokes.clear();
    defaults.disabled.clear();
    defaults.dark_frame = None;
    defaults.sequence = false;
    defaults.inspect_source = None;
    params(&defaults)
}

/// Validate the engine command parameters for `options.command`.
pub fn validate(options: &api::MergeOptions) -> Result<(), String> {
    engine_merge::parse(&options.command, &params(options)).map(|_| ()).map_err(|error| error.to_string())
}

/// Snapshot the source-list labels for the dialog.
pub fn source_snapshot(session: &Session, ids: &[PhotoId]) -> Vec<api::SourcePhoto> {
    ids.iter().map(|id| api::SourcePhoto { id: id.0, name: session.catalog.photo(*id).map(|photo| photo.file_name.clone()) }).collect()
}

/// Turn the engine's JSON statistics into the dialog's typed preview model.
pub fn preview_info(info: &Value) -> api::PreviewInfo {
    let used = info["used"].as_array().map_or(0, Vec::len);
    let omitted_total = info["omitted"].as_array().map_or(0, Vec::len);
    let omitted = info["omitted"]
        .as_array()
        .map(|items| items.iter().filter_map(|photo| photo["path"].as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    let ev = info["ev"].as_array().map(|items| items.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    api::PreviewInfo {
        used,
        omitted,
        omitted_total,
        projection: info["projection"].as_str().unwrap_or_default().to_owned(),
        fov: [info["fov"][0].as_f64().unwrap_or(0.0), info["fov"][1].as_f64().unwrap_or(0.0)],
        ev,
        frames: info["frames"].as_u64().unwrap_or(0) as usize,
        unaligned: info["unaligned"].as_u64().unwrap_or(0) as usize,
        linear_reason: info["linearReason"].as_str().map(str::to_owned),
    }
}
