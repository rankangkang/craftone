//! Denoise snapshots, caches and registered-command adaptation for the independent workspace.
use std::sync::Arc;
use std::time::Duration;

use lightcraft_engine::{EngineError, Session, catalog::PhotoId, denoise::PhotoState as EngineState, develop::DevelopSettings};
use lightcraft_workspace_api::{
    PhotoRef,
    denoise::{
        Detail, DetailAction, DetailStatus, Device, DeviceKind, Download, DownloadState, Method, MethodChoice, Model, ModelTerms, PhotoState, RunOn,
        Running, Settings, SettingsAction, SettingsRequest, StoreScope, TermsKind, Work,
    },
    edit::Scalar,
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

const REFRESH_SECS: f64 = 1.5;
const SHARPEN: [&str; 4] = ["detail.sharpenAmount", "detail.sharpenRadius", "detail.sharpenDetail", "detail.sharpenMasking"];
const NOISE: [&str; 6] =
    ["detail.nrLuminance", "detail.nrDetail", "detail.nrContrast", "detail.nrColor", "detail.nrColorDetail", "detail.nrColorSmoothness"];

#[derive(Clone, Debug)]
struct DetailSnapshot {
    stamp: lightcraft_workspace_api::saved::Stamp,
    settings: Arc<DevelopSettings>,
    epoch: u64,
    info_at: f64,
    view: Arc<Detail>,
}

#[derive(Clone, Debug)]
struct ModelList {
    dir: Option<String>,
    runtime: bool,
    default_model: Option<String>,
    auto: bool,
    cache_gb: u32,
    run_on: RunOn,
    models: Vec<Model>,
}

#[derive(Clone, Debug)]
struct ListSnapshot {
    epoch: u64,
    at: f64,
    list: Arc<ModelList>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PumpNotice {
    ModelInstalled,
}

#[derive(Clone, Debug, Default)]
pub struct PumpOutcome {
    pub changed: bool,
    pub busy: bool,
    pub repaint_100: bool,
    pub repaint_120: bool,
    pub notices: Vec<PumpNotice>,
}

/// Caches model, per-photo and background status without owning any session data.
#[derive(Default)]
pub struct Cache {
    /// Bumped when a model/settings action invalidates model and method snapshots.
    pub epoch: u64,
    list: Option<ListSnapshot>,
    detail: Option<DetailSnapshot>,
    settings_view: Option<Arc<Settings>>,
    models_token: u64,
    models_seen: Option<String>,
    next_pump: f64,
    generation: u64,
    active: bool,
    running: Option<(u64, u64)>,
    queued: u64,
    dl_watch: Vec<String>,
}

impl Cache {
    fn sync_dir(&mut self, dir: Option<&str>) -> bool {
        if self.models_seen.as_deref() == dir {
            return false;
        }
        self.models_seen = dir.map(str::to_owned);
        self.models_token = self.models_token.wrapping_add(1);
        self.list = None;
        self.detail = None;
        self.settings_view = None;
        true
    }

    fn scope(&mut self, s: &Session) -> StoreScope {
        let dir = s.denoise_models_dir().map(|path| path.display().to_string());
        self.sync_dir(dir.as_deref());
        StoreScope { library: s.library_generation(), models: self.models_token }
    }

    pub fn owns(&mut self, s: &Session, scope: StoreScope) -> bool {
        self.scope(s) == scope
    }

    pub fn invalidate(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.list = None;
        self.detail = None;
        self.settings_view = None;
    }

    pub fn invalidate_photo(&mut self) {
        self.detail = None;
        self.settings_view = None;
    }

    pub fn invalidate_work(&mut self) {
        self.settings_view = None;
    }

    pub fn watch(&mut self, id: &str) {
        self.dl_watch.push(id.to_owned());
    }

    pub fn unwatch(&mut self, id: &str) {
        self.dl_watch.retain(|watched| watched != id);
    }

    pub fn expedite_pump(&mut self, now: f64) {
        self.next_pump = self.next_pump.min(now + 0.05);
    }

    pub fn next_pump_in(&self, now: f64) -> Duration {
        let idle = Duration::from_secs(1);
        Duration::try_from_secs_f64((self.next_pump - now).clamp(0.1, 1.0)).unwrap_or(idle)
    }

    fn read_list(&mut self, s: &mut Session, now: f64) -> Arc<ModelList> {
        if let Some(old) = &self.list
            && old.epoch == self.epoch
            && now >= old.at
            && now - old.at < REFRESH_SECS
        {
            return old.list.clone();
        }
        let value = s.execute("denoise.models.list", &json!({})).unwrap_or(Value::Null);
        let list = Arc::new(parse_list(&value));
        self.list = Some(ListSnapshot { epoch: self.epoch, at: now, list: list.clone() });
        list
    }

    pub fn settings(&mut self, s: &mut Session, now: f64) -> Arc<Settings> {
        let scope = self.scope(s);
        let list = self.read_list(s, now);
        let mut downloads = Vec::new();
        let mut work = None;
        if list.dir.is_some() {
            downloads = read_downloads(s);
            work = read_work(s, scope.library);
        }
        if let Some(old) = &self.settings_view
            && old.scope == scope
            && old.dir == list.dir
            && old.runtime == list.runtime
            && old.default_model == list.default_model
            && old.auto == list.auto
            && old.cache_gb == list.cache_gb
            && old.run_on == list.run_on
            && old.models == list.models
            && old.downloads == downloads
            && old.work == work
        {
            return old.clone();
        }
        let view = Arc::new(Settings {
            scope,
            dir: list.dir.clone(),
            runtime: list.runtime,
            default_model: list.default_model.clone(),
            auto: list.auto,
            cache_gb: list.cache_gb,
            run_on: list.run_on,
            models: list.models.clone(),
            downloads,
            work,
        });
        self.settings_view = Some(view.clone());
        view
    }

    pub fn detail(&mut self, s: &mut Session, id: PhotoId, now: f64) -> Option<Arc<Detail>> {
        let settings = s.develop_of(id)?;
        let stamp = crate::saved::stamp(s, id);
        if let Some(old) = &self.detail
            && old.stamp == stamp
            && old.epoch == self.epoch
            && Arc::ptr_eq(&old.settings, &settings)
            && now >= old.info_at
            && now - old.info_at < REFRESH_SECS
        {
            return Some(old.view.clone());
        }
        let photo = stamp.photo;
        let engine_id = PhotoId(photo.id);
        let applicable = !matches!(s.denoise_photo_state(engine_id), EngineState::NotApplicable);
        let enabled = settings.enhance.denoise_enabled();
        let mut sharpening = Vec::with_capacity(SHARPEN.len());
        for &key in &SHARPEN {
            let active = key == "detail.sharpenAmount" || settings.detail.sharpen_amount > 0.0;
            if let Some(row) = crate::edit::scalar(&settings, key, active) {
                sharpening.push(row);
            }
        }
        let denoise_amount: Scalar = crate::edit::scalar(&settings, "enhance.denoise", applicable && enabled)?;
        let mut noise = Vec::with_capacity(NOISE.len());
        for &key in &NOISE {
            if let Some(row) = crate::edit::scalar(&settings, key, true) {
                noise.push(row);
            }
        }
        let hot_pixels = s.catalog.photo(engine_id).is_some_and(|p| p.develops_raw()).then_some(settings.detail.nr_outliers);
        let method = applicable.then(|| photo_method(s, engine_id)).flatten();
        let view = Arc::new(Detail { photo, applicable, enabled, sharpening, denoise_amount, noise, hot_pixels, method });
        self.detail = Some(DetailSnapshot { stamp, settings, epoch: self.epoch, info_at: now, view: view.clone() });
        Some(view)
    }

    pub fn detail_status(s: &Session, photo: PhotoRef) -> DetailStatus {
        let state = if s.library_generation() == photo.library && s.catalog.photo(PhotoId(photo.id)).is_some() {
            map_state(s.denoise_photo_state(PhotoId(photo.id)))
        } else {
            PhotoState::NotApplicable
        };
        DetailStatus { state, auto: s.denoise_auto() }
    }

    pub fn detail_command(&self, s: &Session, action: &DetailAction) -> Result<Command, String> {
        let id = match action {
            DetailAction::Toggle { photo, .. }
            | DetailAction::SelectModel { photo, .. }
            | DetailAction::Make { photo }
            | DetailAction::Retry { photo } => active_photo(s, *photo)?,
        };
        Ok(match action {
            DetailAction::Toggle { enabled, .. } => ("denoise.toggle", json!({"id": id.0, "enabled": enabled})),
            DetailAction::SelectModel { model, .. } => {
                if model.trim().is_empty() {
                    return Err("Select a denoise method".into());
                }
                ("denoise.photo.model", json!({"id": id.0, "model": model}))
            }
            DetailAction::Make { .. } => ("denoise.queue", json!({"ids": [id.0]})),
            DetailAction::Retry { .. } => ("denoise.queue", json!({"ids": [id.0], "retry": true})),
        })
    }

    pub fn settings_command(&mut self, s: &Session, request: &SettingsRequest) -> Result<Command, String> {
        if !self.owns(s, request.scope) {
            return Err("The denoise settings target has changed".into());
        }
        Ok(match &request.action {
            SettingsAction::SetRunOn(run) | SettingsAction::RetryGpu(run) => ("denoise.settings", json!({"runOn": run.key()})),
            SettingsAction::SetAuto(auto) => ("denoise.settings", json!({"auto": auto})),
            SettingsAction::SetCacheGb(gb) => ("denoise.settings", json!({"cacheGb": gb})),
            SettingsAction::ClearCache => ("denoise.clear", json!({})),
            SettingsAction::QueueAll => ("denoise.queue", json!({"scope": "withAmount"})),
            SettingsAction::CancelAll => ("denoise.cancel", json!({})),
            SettingsAction::SelectDefault(id) => ("denoise.models.select", json!({"id": id})),
            SettingsAction::RemoveModel(id) => ("denoise.models.remove", json!({"id": id})),
            SettingsAction::CancelDownload(id) => ("denoise.models.downloadCancel", json!({"id": id})),
            SettingsAction::PickModelFile | SettingsAction::OpenPage(_) | SettingsAction::Download(_) => {
                return Err("This denoise request belongs to the host".into());
            }
        })
    }

    pub fn inspect(s: &mut Session, path: &str) -> Result<(Value, ModelTerms), String> {
        let value = s.execute("denoise.models.inspect", &json!({"path": path})).map_err(plain)?;
        let terms = parse_terms(&value);
        Ok((value, terms))
    }

    pub fn install_command(terms: &ModelTerms) -> Result<(Command, String), String> {
        if let Some(id) = &terms.download {
            return Ok((("denoise.models.download", json!({"id": id, "acknowledged": true})), id.clone()));
        }
        let path = terms.path.as_deref().ok_or_else(|| "There is no model file to install".to_string())?;
        Ok((("denoise.models.install", json!({"path": path, "acknowledged": true, "background": true})), "local-install".into()))
    }

    pub fn pump(&mut self, s: &mut Session, now: f64, pace: lightcraft_workspace_api::denoise::Pace) -> PumpOutcome {
        let mut notices = Vec::new();
        let downloads_touched = self.watch_downloads(s, &mut notices);
        if now < self.next_pump {
            return PumpOutcome { repaint_120: downloads_touched, notices, ..PumpOutcome::default() };
        }
        let Ok(value) = s.execute("denoise.pump", &json!({"pace": pace.name()})) else {
            return PumpOutcome { repaint_120: downloads_touched, notices, ..PumpOutcome::default() };
        };
        let generation = value["generation"].as_u64().unwrap_or(0);
        let changed = generation != self.generation;
        self.generation = generation;
        self.active = value["active"] == true;
        self.queued = value["queued"].as_u64().unwrap_or(0);
        self.running =
            value["running"].is_object().then(|| (value["running"]["done"].as_u64().unwrap_or(0), value["running"]["total"].as_u64().unwrap_or(0)));
        let busy = self.running.is_some() || self.queued > 0;
        self.next_pump = now
            + if busy {
                0.1
            } else if self.active {
                0.5
            } else {
                1.0
            };
        if changed {
            self.invalidate_work();
        }
        PumpOutcome { changed, busy, repaint_100: busy, repaint_120: downloads_touched, notices }
    }

    fn watch_downloads(&mut self, s: &mut Session, notices: &mut Vec<PumpNotice>) -> bool {
        if self.dl_watch.is_empty() {
            return false;
        }
        let Ok(value) = s.execute("denoise.models.downloads", &json!({})) else {
            self.dl_watch.clear();
            return true;
        };
        let rows = value["downloads"].as_array().cloned().unwrap_or_default();
        let (mut keep, mut installed) = (Vec::new(), Vec::new());
        for id in std::mem::take(&mut self.dl_watch) {
            match rows.iter().find(|row| row["id"] == id.as_str()).and_then(|row| row["state"].as_str()) {
                Some("running" | "done" | "installing") => keep.push(id),
                Some("installed") => installed.push(id),
                _ => {}
            }
        }
        self.dl_watch = keep;
        for id in installed {
            let _ = s.execute("denoise.models.downloadCancel", &json!({"id": id}));
            self.invalidate();
            notices.push(PumpNotice::ModelInstalled);
        }
        true
    }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    if s.library_generation() != photo.library {
        return Err("The editing target has changed".into());
    }
    let id = PhotoId(photo.id);
    if s.catalog.photo(id).is_none() || s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

fn plain(error: EngineError) -> String {
    match error {
        EngineError::BadParams { msg, .. } => msg,
        other => other.to_string(),
    }
}

fn parse_list(value: &Value) -> ModelList {
    let models = value["models"].as_array().into_iter().flatten().map(parse_model).collect();
    ModelList {
        dir: value["dir"].as_str().map(str::to_owned),
        runtime: value["runtime"] == true,
        default_model: value["model"].as_str().map(str::to_owned),
        auto: value["auto"].as_bool().unwrap_or(true),
        cache_gb: value["cacheGb"].as_u64().unwrap_or(20) as u32,
        run_on: value["runOn"].as_str().map(RunOn::parse).unwrap_or_default(),
        models,
    }
}

fn parse_model(value: &Value) -> Model {
    let licence = &value["licence"];
    let self_test = value["accepted"]["selfTest"].as_object().map(|test| test.get("ok").and_then(Value::as_bool).unwrap_or(false));
    Model {
        id: value["id"].as_str().unwrap_or("").to_owned(),
        name: value["name"].as_str().unwrap_or("").to_owned(),
        version: value["version"].as_str().unwrap_or("").to_owned(),
        provenance: value["provenance"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
        source: value["source"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
        size_bytes: value["sizeBytes"].as_u64(),
        download_host: value["downloadHost"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
        installed: value["installed"] == true,
        selected: value["selected"] == true,
        licence: lightcraft_workspace_api::denoise::Licence {
            name: licence["name"].as_str().unwrap_or("").to_owned(),
            commercial: licence["commercial"].as_str().unwrap_or("unknown").to_owned(),
            url: licence["url"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
            notice: licence["notice"].as_str().unwrap_or("").to_owned(),
        },
        self_test,
    }
}

fn parse_download(value: &Value) -> Download {
    let state = match value["state"].as_str() {
        Some("running") => DownloadState::Running { bytes: value["bytes"].as_u64().unwrap_or(0), total: value["total"].as_u64().unwrap_or(0) },
        Some("done") => DownloadState::Done,
        Some("installing") => DownloadState::Installing,
        Some("installed") => DownloadState::Installed,
        Some("failed") => DownloadState::Failed { error: value["error"].as_str().map(str::to_owned) },
        _ => DownloadState::Cancelled,
    };
    Download { id: value["id"].as_str().unwrap_or("").to_owned(), state }
}

fn read_downloads(s: &mut Session) -> Vec<Download> {
    s.execute("denoise.models.downloads", &json!({}))
        .ok()
        .and_then(|value| value["downloads"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(parse_download)
        .collect()
}

fn read_work(s: &mut Session, library: u64) -> Option<Work> {
    let value = s.execute("denoise.status", &json!({})).ok()?;
    if value["enabled"] != true {
        return None;
    }
    let running = value["running"].as_object().and_then(|running| {
        let id = running.get("photo")?.as_u64()?;
        let name = s.catalog.photo(PhotoId(id)).map(|photo| photo.file_name.clone()).unwrap_or_default();
        Some(Running {
            photo: PhotoRef { library, id },
            name,
            done: running.get("done").and_then(Value::as_u64).unwrap_or(0),
            total: running.get("total").and_then(Value::as_u64).unwrap_or(0),
        })
    });
    let device = &value["device"];
    Some(Work {
        ready: value["ready"].as_u64().unwrap_or(0),
        queued: value["queued"].as_u64().unwrap_or(0),
        running,
        device: Device {
            kind: match device["kind"].as_str() {
                Some("gpu") => DeviceKind::Gpu,
                Some("cpu") => DeviceKind::Cpu,
                Some("pending") => DeviceKind::Pending,
                _ => DeviceKind::None,
            },
            adapter: device["adapter"].as_str().map(str::to_owned),
            reason: device["reason"].as_str().map(str::to_owned),
            retry: device["retry"] == true,
        },
        cache_files: value["cache"]["files"].as_u64().unwrap_or(0),
        cache_bytes: value["cache"]["bytes"].as_u64().unwrap_or(0),
    })
}

fn photo_method(s: &mut Session, id: PhotoId) -> Option<Method> {
    let info = s.execute("denoise.photo.info", &json!({"id": id.0})).ok()?;
    let current = info["model"]["id"].as_str()?;
    let choices = info["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some(MethodChoice {
                id: row["id"].as_str()?.to_owned(),
                name: row["name"].as_str().unwrap_or("").to_owned(),
                version: row["version"].as_str().unwrap_or("").to_owned(),
            })
        })
        .collect();
    Some(Method {
        id: current.to_owned(),
        name: info["model"]["name"].as_str().unwrap_or(current).to_owned(),
        version: info["model"]["version"].as_str().unwrap_or("").to_owned(),
        available: info["model"]["available"] == true,
        choices,
    })
}

fn map_state(state: EngineState) -> PhotoState {
    match state {
        EngineState::NotApplicable => PhotoState::NotApplicable,
        EngineState::Ready => PhotoState::Ready,
        EngineState::Idle => PhotoState::Idle,
        EngineState::Queued { ahead } => PhotoState::Queued { ahead },
        EngineState::Running { done, total } => PhotoState::Running { done: done as u64, total: total as u64 },
        EngineState::Failed { why, unsupported } => PhotoState::Failed { why, unsupported },
    }
}

pub fn parse_terms(value: &Value) -> ModelTerms {
    let kind = match value["kind"].as_str() {
        Some("draft") => TermsKind::Draft,
        Some("unsupported") | None => TermsKind::Unsupported,
        Some(_) => TermsKind::Model,
    };
    ModelTerms {
        kind,
        denoise: value["domain"] == "denoise",
        path: value["path"].as_str().map(str::to_owned),
        download: value["download"].as_str().map(str::to_owned),
        file_name: value["fileName"].as_str().unwrap_or("").to_owned(),
        size_bytes: value["sizeBytes"].as_u64(),
        model: value["model"].is_object().then(|| parse_model(&value["model"])),
        already_installed: value["alreadyInstalled"] == true,
        host: value["host"].as_str().map(str::to_owned),
        assumptions: value["assumptions"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
        reason: value["reason"].as_str().map(str::to_owned),
    }
}
