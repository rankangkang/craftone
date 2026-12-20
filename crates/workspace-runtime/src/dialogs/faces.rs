//! Face-model JSON snapshots, command planning and download watching.

use lightcraft_engine::Session;
use lightcraft_workspace_api::dialogs::faces::{
    Commercial, Download, DownloadState, GpuDevice, GpuSnapshot, Hint, Hints, InspectKind, Licence, Model, ModelTerms, ModelsSnapshot, PumpSnapshot,
    Role, SelfTest,
};
use serde_json::{Value, json};

pub fn parse_role(value: &Value) -> Role {
    match value.as_str() {
        Some("detector") => Role::Detector,
        Some("embedder") => Role::Embedder,
        _ => Role::Other,
    }
}

pub fn parse_commercial(value: &Value) -> Commercial {
    match value.as_str() {
        Some("yes") => Commercial::Yes,
        Some("no") => Commercial::No,
        _ => Commercial::Unknown,
    }
}

pub fn parse_licence(value: &Value) -> Licence {
    Licence {
        name: value["name"].as_str().unwrap_or("").to_owned(),
        commercial: parse_commercial(&value["commercial"]),
        notice: value["notice"].as_str().unwrap_or("").to_owned(),
        url: value["url"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
    }
}

pub fn parse_model(value: &Value) -> Model {
    Model {
        id: value["id"].as_str().unwrap_or("").to_owned(),
        name: value["name"].as_str().unwrap_or("").to_owned(),
        role: parse_role(&value["role"]),
        installed: value["installed"].as_bool() == Some(true),
        selected: value["selected"].as_bool() == Some(true),
        size_bytes: value["sizeBytes"].as_u64(),
        download_host: value["downloadHost"].as_str().unwrap_or("").to_owned(),
        source: value["source"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
        provenance: value["provenance"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
        licence: parse_licence(&value["licence"]),
        speed_text: value["speedText"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
        self_test: value["accepted"]["selfTest"].as_object().map(|test| SelfTest { ok: test.get("ok").and_then(Value::as_bool) == Some(true) }),
        known: value["known"].as_bool() == Some(true),
    }
}

pub fn parse_gpu_device(value: &Value) -> GpuDevice {
    if value.is_null() {
        GpuDevice::NotLoaded
    } else if value["checking"].as_bool() == Some(true) {
        GpuDevice::Checking
    } else if let Some(device) = value["device"].as_str() {
        GpuDevice::Device(device.to_owned())
    } else {
        GpuDevice::Cpu(value["why"].as_str().map(str::to_owned))
    }
}

pub fn parse_gpu(value: &Value) -> GpuSnapshot {
    GpuSnapshot {
        cpu_only: value["cpuOnly"].as_bool().unwrap_or(false),
        detection: parse_gpu_device(&value["detection"]),
        recognition: parse_gpu_device(&value["recognition"]),
    }
}

pub fn parse_download_state(value: Option<&Value>) -> DownloadState {
    match value.and_then(Value::as_str) {
        Some("running") => DownloadState::Running,
        Some("done") => DownloadState::Done,
        Some("installed") => DownloadState::Installed,
        Some("failed") => DownloadState::Failed,
        Some("cancelled") => DownloadState::Cancelled,
        _ => DownloadState::Unknown,
    }
}

pub fn parse_download(value: &Value) -> Download {
    Download {
        id: value["id"].as_str().unwrap_or("").to_owned(),
        state: parse_download_state(value.get("state")),
        bytes: value["bytes"].as_u64().unwrap_or(0),
        total: value["total"].as_u64().unwrap_or(0),
        error: value["error"].as_str().map(str::to_owned),
    }
}

/// Parse a `faces.models.downloads` answer (or a bare array of download rows).
pub fn parse_downloads(value: &Value) -> Vec<Download> {
    let rows = value.as_array().or_else(|| value["downloads"].as_array());
    rows.into_iter().flatten().map(parse_download).collect()
}

/// Parse a `faces.models.list` answer and attach the current download rows.
pub fn parse_models_list(value: &Value, downloads: &Value) -> ModelsSnapshot {
    ModelsSnapshot {
        dir_available: !value["dir"].is_null(),
        enabled: value["enabled"].as_bool() == Some(true),
        embedder: value["embedder"].as_str().map(str::to_owned),
        runtime: value["runtime"].as_bool() == Some(true),
        gpu: parse_gpu(&value["gpu"]),
        models: value["models"].as_array().into_iter().flatten().map(parse_model).collect(),
        downloads: parse_downloads(downloads),
        catalog_errors: value["catalog"]["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
    }
}

/// Read the engine's model list.
pub fn read_models(session: &mut Session) -> Value {
    session.execute("faces.models.list", &list_models_params()).unwrap_or(Value::Null)
}

/// Read the engine's model download rows.
pub fn read_downloads(session: &mut Session) -> Value {
    session.execute("faces.models.downloads", &list_downloads_params()).unwrap_or(Value::Null)
}

/// Parse the model list together with its current download rows.
pub fn snapshot(session: &mut Session, list: &Value) -> ModelsSnapshot {
    parse_models_list(list, &read_downloads(session))
}

pub fn parse_terms(info: &Value) -> ModelTerms {
    let kind = match info["kind"].as_str().unwrap_or("unsupported") {
        "known" => InspectKind::Known,
        "draft" => InspectKind::Draft,
        _ => InspectKind::Unsupported,
    };
    ModelTerms {
        kind,
        file_name: info["fileName"].as_str().unwrap_or("").to_owned(),
        size_bytes: info["sizeBytes"].as_u64(),
        model: info.get("model").filter(|m| m.is_object()).map(parse_model),
        already_installed: info["alreadyInstalled"].as_bool() == Some(true),
        download: info["download"].as_str().map(str::to_owned),
        host: info["host"].as_str().map(str::to_owned),
        assumptions: info["assumptions"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
        reason: info["reason"].as_str().map(str::to_owned),
    }
}

pub fn parse_pump(value: &Value) -> PumpSnapshot {
    PumpSnapshot {
        active: value["active"].as_bool() == Some(true),
        indexed_faces: value["indexedFaces"].as_u64().unwrap_or(0),
        pending_photos: value["pendingPhotos"].as_u64().unwrap_or(0),
        save_error: value["saveError"].as_str().map(str::to_owned),
        peak: value["peak"].as_u64().unwrap_or(0),
        in_flight: value["inFlight"].as_u64().unwrap_or(0),
    }
}

/// Parse `faces.suggest` for one photo into the inline name box's suggestions.
pub fn parse_suggestions(answer: &Value) -> Hints {
    let pair = |v: &Value| Some((v["name"].as_str()?.to_string(), v["score"].as_f64()? as f32));
    let mut hints = Hints::default();
    for face in answer["photos"][0]["faces"].as_array().into_iter().flatten() {
        let Some(index) = face["index"].as_u64().and_then(|index| usize::try_from(index).ok()) else { continue };
        hints.by_index.insert(
            index,
            Hint {
                suggestion: pair(&face["suggestion"]),
                candidates: face["candidates"].as_array().into_iter().flatten().filter_map(pair).collect(),
            },
        );
    }
    hints
}

/// The `faces.models.inspect`-like info a settings Download button passes to the terms dialog.
pub fn download_info(model: &Value) -> Value {
    json!({
        "kind": "known",
        "fileName": model["id"],
        "sizeBytes": model["sizeBytes"],
        "model": model,
        "alreadyInstalled": false,
        "download": model["id"],
        "host": model["downloadHost"],
        "assumptions": [],
        "reason": null,
    })
}

pub fn install_command(path: &str, terms: &ModelTerms, accepted: bool) -> Result<(&'static str, Value), String> {
    if !accepted {
        return Err("Tick the box to accept the model's terms first".into());
    }
    if let Some(id) = &terms.download {
        return Ok(("faces.models.download", json!({"id": id, "acknowledged": true})));
    }
    Ok(("faces.models.install", json!({"path": path, "acknowledged": true})))
}

pub fn parse_install_outcome(value: &Value) -> (String, bool) {
    let name = value["installed"]["name"].as_str().unwrap_or("The model").to_owned();
    let detector = value["installed"]["role"].as_str() == Some("detector");
    (name, detector)
}

/// Sort raw `faces.models.downloads` rows into installed and still-watched ids.
pub fn due(rows: &[Value], watched: Vec<String>) -> (Vec<String>, Vec<String>) {
    let downloads: Vec<Download> = rows.iter().map(parse_download).collect();
    lightcraft_workspace_api::dialogs::faces::due(&downloads, watched)
}

pub fn list_models_params() -> Value {
    json!({})
}

pub fn list_downloads_params() -> Value {
    json!({})
}

pub fn enable_params(enabled: bool) -> Value {
    json!({"enabled": enabled})
}

pub fn gpu_params(cpu_only: bool) -> Value {
    json!({"cpuOnly": cpu_only})
}

pub fn remove_params(id: &str) -> Value {
    json!({"id": id})
}

pub fn select_params(id: &str) -> Value {
    json!({"id": id})
}

pub fn cancel_params(id: &str) -> Value {
    json!({"id": id})
}

pub fn pump_params(pace: &str) -> Value {
    json!({"pace": pace})
}

pub fn pump_command(pace: &str) -> (&'static str, Value) {
    ("faces.pump", pump_params(pace))
}

pub fn suggest_params(photo: u64) -> Value {
    json!({"ids": [photo], "budgetMs": 0})
}
