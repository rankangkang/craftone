//! AI Defringe snapshots, background pacing and registered-command adaptation.
use std::time::Duration;

use lightcraft_engine::{EngineError, Session, catalog::PhotoId, develop::DevelopSettings};
use lightcraft_workspace_api::{
    PhotoRef,
    aidefringe::{Model, PhotoState, Section, SectionAction, Settings, SettingsAction, SettingsRequest, StoreScope},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

#[derive(Clone, Debug, Default)]
pub struct PumpOutcome {
    pub changed: bool,
    pub running: bool,
    pub due_in: Option<Duration>,
}

#[derive(Clone, Default)]
struct Status {
    runtime: bool,
    dir: Option<String>,
    model: Option<Model>,
    photo: Option<PhotoState>,
    library: u64,
    active: Option<PhotoId>,
}

struct Picked {
    path: String,
    raw: Value,
    model: Model,
}

/// Bounded status/pump cache and one pending local model selection.
#[derive(Default)]
pub struct Cache {
    status: Option<Status>,
    next_pump: f64,
    generation: u64,
    models_ready: bool,
    models_seen: Option<String>,
    models_token: u64,
    picked: Option<Picked>,
    rejected: Option<String>,
}

impl Cache {
    fn sync_dir(&mut self, s: &Session) {
        let dir = s.aidefringe_models_dir().map(|path| path.display().to_string());
        if !self.models_ready {
            self.models_ready = true;
            self.models_seen = dir;
            return;
        }
        if self.models_seen != dir {
            self.models_seen = dir;
            self.models_token = self.models_token.wrapping_add(1);
            self.status = None;
            self.picked = None;
            self.rejected = None;
            self.next_pump = 0.0;
        }
    }

    pub fn scope(&mut self, s: &Session) -> StoreScope {
        self.sync_dir(s);
        StoreScope { library: s.library_generation(), models: self.models_token }
    }

    pub fn owns(&mut self, s: &Session, scope: StoreScope) -> bool {
        self.scope(s) == scope
    }

    fn ensure_status(&mut self, s: &mut Session) {
        let library = s.library_generation();
        let active = s.active();
        if self.status.as_ref().is_some_and(|status| status.library == library && status.active == active) {
            return;
        }
        self.status = Some(read_status(s));
    }

    pub fn expedite(&mut self) {
        self.next_pump = 0.0;
    }

    pub fn invalidate(&mut self) {
        self.status = None;
        self.next_pump = 0.0;
    }

    /// Advance background work and refresh the status when its deadline is due.
    pub fn pump(&mut self, s: &mut Session, now: f64) -> PumpOutcome {
        self.sync_dir(s);
        if self.status.is_some() && now < self.next_pump {
            let wait = (self.next_pump - now).max(0.0);
            return PumpOutcome { due_in: Duration::try_from_secs_f64(wait).ok().or(Some(Duration::from_secs(1))), ..PumpOutcome::default() };
        }
        let Ok(value) = s.execute("aiDefringe.pump", &json!({})) else {
            return PumpOutcome::default();
        };
        let generation = value["generation"].as_u64().unwrap_or(0);
        let changed = generation != self.generation;
        self.generation = generation;
        let status = read_status(s);
        let running = matches!(status.photo, Some(PhotoState::Running { .. }));
        self.status = Some(status);
        self.next_pump = now + if running { 0.1 } else { 0.5 };
        PumpOutcome { changed, running, due_in: None }
    }

    /// Snapshot for the AI Defringe controls inside Optics ▸ Defringe.
    pub fn section(&mut self, s: &mut Session, photo: PhotoRef, settings: &DevelopSettings) -> Option<Section> {
        if s.library_generation() != photo.library {
            return None;
        }
        let id = crate::photos::resolve(s, photo).ok()?;
        self.sync_dir(s);
        self.ensure_status(s);
        let status = self.status.as_ref()?;
        let enabled = settings.optics.ai_defringe_enabled();
        let amount = crate::edit::scalar(settings, "optics.aiDefringe", enabled)?;
        let state = if s.active() == Some(id) { status.photo.clone().unwrap_or(PhotoState::Off) } else { PhotoState::Off };
        Some(Section { photo, runtime: status.runtime, has_model: status.model.is_some(), enabled, amount, state })
    }

    /// Snapshot for Settings ▸ AI Defringe.
    pub fn settings(&mut self, s: &mut Session) -> Settings {
        self.sync_dir(s);
        self.ensure_status(s);
        let status = self.status.clone().unwrap_or_default();
        let scope = StoreScope { library: s.library_generation(), models: self.models_token };
        Settings {
            scope,
            dir: status.dir,
            runtime: status.runtime,
            model: status.model,
            picked: self.picked.as_ref().map(|picked| picked.model.clone()),
            rejected: self.rejected.clone(),
        }
    }

    /// Inspect a picked model without installing it.
    pub fn inspect(&mut self, s: &mut Session, path: &str) -> Result<(), String> {
        let raw = match s.execute("aiDefringe.models.inspect", &json!({"path": path})) {
            Ok(raw) => raw,
            Err(error) => {
                let why = plain(&error);
                self.rejected = Some(why.clone());
                return Err(why);
            }
        };
        let Some(model) = parse_model(&raw) else {
            let why = "The model description could not be read".to_owned();
            self.rejected = Some(why.clone());
            return Err(why);
        };
        self.picked = Some(Picked { path: path.to_owned(), raw, model });
        self.rejected = None;
        Ok(())
    }

    pub fn cancel_picked(&mut self) {
        self.picked = None;
    }

    pub fn accept_command(&self) -> Result<Command, String> {
        let picked = self.picked.as_ref().ok_or("There is no model to install")?;
        Ok(("aiDefringe.models.install", json!({"path": picked.path, "model": picked.raw, "acknowledged": true})))
    }

    pub fn finish_install(&mut self, result: Result<Value, String>) {
        self.picked = None;
        self.status = None;
        self.next_pump = 0.0;
        match result {
            Ok(_) => self.rejected = None,
            Err(why) => self.rejected = Some(plain_message(&why)),
        }
    }

    /// Refresh after removing the installed model without discarding a separately staged pick.
    pub fn finish_remove(&mut self, result: Result<(), String>) {
        self.status = None;
        self.next_pump = 0.0;
        if let Err(why) = result {
            self.rejected = Some(plain_message(&why));
        }
    }

    pub fn settings_command(&mut self, s: &Session, request: &SettingsRequest) -> Result<Option<Command>, String> {
        if !self.owns(s, request.scope) {
            return Err("The AI Defringe settings target has changed".into());
        }
        match request.action {
            SettingsAction::RemoveModel => Ok(Some(("aiDefringe.models.remove", json!({})))),
            SettingsAction::AcceptPicked => self.accept_command().map(Some),
            SettingsAction::PickFile | SettingsAction::CancelPicked => Err("This AI Defringe request belongs to the host".into()),
        }
    }
}

/// Map one per-photo action to the registered engine command.
pub fn section_command(s: &Session, action: &SectionAction) -> Result<Option<Command>, String> {
    match action {
        SectionAction::SetEnabled { photo, enabled } => {
            let id = active_photo(s, *photo)?;
            Ok(Some(("aiDefringe.toggle", json!({"id": id.0, "enabled": enabled}))))
        }
        SectionAction::Retry { photo } => {
            let id = active_photo(s, *photo)?;
            Ok(Some(("aiDefringe.retry", json!({"id": id.0}))))
        }
        SectionAction::OpenSettings => Err("This AI Defringe request belongs to the host".into()),
    }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

fn read_status(s: &mut Session) -> Status {
    let library = s.library_generation();
    let active = s.active();
    let value = s.execute("aiDefringe.status", &json!({})).unwrap_or(Value::Null);
    Status {
        runtime: value["runtime"] == true,
        dir: value["dir"].as_str().map(str::to_owned),
        model: parse_model(&value["model"]),
        photo: value["photo"].is_object().then(|| parse_state(&value["photo"])),
        library,
        active,
    }
}

fn parse_model(value: &Value) -> Option<Model> {
    value.is_object().then(|| Model {
        id: value["id"].as_str().unwrap_or("").to_owned(),
        name: value["name"].as_str().unwrap_or("").to_owned(),
        version: value["version"].as_str().unwrap_or("").to_owned(),
        licence: value["licence"].as_str().unwrap_or("").to_owned(),
        notice: value["notice"].as_str().filter(|notice| !notice.is_empty()).map(str::to_owned),
    })
}

fn parse_state(value: &Value) -> PhotoState {
    let done = value["done"].as_u64().unwrap_or(0);
    let total = value["total"].as_u64().unwrap_or(0);
    match value["state"].as_str().unwrap_or("off") {
        "noModel" => PhotoState::NoModel,
        "ready" => PhotoState::Ready { changed: value["changed"].as_u64().unwrap_or(0) as usize },
        "running" => PhotoState::Running { done, total },
        "waiting" => PhotoState::Waiting { done, total },
        "failed" => PhotoState::Failed(value["error"].as_str().unwrap_or("").to_owned()),
        _ => PhotoState::Off,
    }
}

fn plain(error: &EngineError) -> String {
    match error {
        EngineError::BadParams { msg, .. } => msg.clone(),
        other => other.to_string(),
    }
}

fn plain_message(message: &str) -> String {
    if let Some(rest) = message.strip_prefix("invalid parameters for `")
        && let Some((_, detail)) = rest.split_once("`: ")
    {
        return detail.to_owned();
    }
    message.to_owned()
}
