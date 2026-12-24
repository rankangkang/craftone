//! AI Defringe snapshots, pacing and request adaptation against a real synthetic session.
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    PhotoRef,
    aidefringe::{PhotoState, SectionAction, SettingsAction, SettingsRequest, StoreScope},
};
use lightcraft_workspace_runtime::aidefringe::{self, Cache};
use serde_json::{Value, json};

struct Owned {
    root: PathBuf,
}

impl Owned {
    fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("lc-workspace-aidefringe-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self { root: root.canonicalize().unwrap() }
    }

    fn dir(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn session(_owned: &Owned, models: &Path) -> Session {
    let mut s = Session::with_demo();
    s.set_aidefringe_models_dir(Some(models.to_path_buf()));
    s
}

fn request(scope: StoreScope, action: SettingsAction) -> SettingsRequest {
    SettingsRequest { scope, action }
}

fn model_file(dir: &Path) -> String {
    let path = dir.join("synthetic.onnx");
    std::fs::write(&path, b"manifest-only fixture").unwrap();
    let manifest = json!({
        "id": "synthetic",
        "name": "Synthetic push",
        "version": "2",
        "licence": "MIT",
        "file": "synthetic.onnx",
        "sha256": "00".repeat(32),
        "contract": "lightcraftDefringe1",
        "notice": "Synthetic notice."
    });
    std::fs::write(dir.join("defringe-model.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn section_and_settings_follow_library_active_photo_and_model_folder_scope() {
    let owned = Owned::new("scope");
    let models = owned.dir("models");
    let mut s = session(&owned, &models);
    let active = s.active().unwrap();
    let photo = PhotoRef { library: s.library_generation(), id: active.0 };
    let mut cache = Cache::default();
    let scope = cache.scope(&s);
    let settings = cache.settings(&mut s);
    assert_eq!(settings.scope, scope);
    assert_eq!(settings.dir.as_deref().map(Path::new), Some(models.as_path()));
    assert!(settings.model.is_none() && settings.picked.is_none() && settings.rejected.is_none());
    let engine_status = s.execute("aiDefringe.status", &json!({})).unwrap();
    assert_eq!(settings.runtime, engine_status["runtime"] == true);

    let d = s.develop_of(active).unwrap();
    let section = cache.section(&mut s, photo, &d).expect("active demo photo");
    assert_eq!(section.photo, photo);
    assert_eq!(section.runtime, settings.runtime);
    assert!(!section.has_model);
    assert!(!section.enabled);
    assert_eq!(section.amount.parameter.id, "optics.aiDefringe");
    assert_eq!(section.state, PhotoState::Off);
    assert_eq!(cache.section(&mut s, PhotoRef { library: photo.library.wrapping_add(1), ..photo }, &d).map(|s| s.photo), None);
    assert_eq!(cache.section(&mut s, PhotoRef { id: active.0 + 999_999, ..photo }, &d).map(|s| s.photo), None);

    let first = cache.pump(&mut s, 10.0);
    assert!(!first.running && first.due_in.is_none());
    let second_immediate = cache.pump(&mut s, 10.0);
    assert!(!second_immediate.changed && !second_immediate.running);
    let waiting = cache.pump(&mut s, 10.2);
    let due = waiting.due_in.expect("idle pump schedules the next deadline");
    assert!(due > Duration::ZERO && due <= Duration::from_millis(500), "{due:?}");
    assert!(!waiting.changed && !waiting.running);
    cache.expedite();
    assert!(cache.pump(&mut s, 10.2).due_in.is_none(), "expedite pulls the next pump forward");
    cache.invalidate();
    assert!(cache.pump(&mut s, 10.2).due_in.is_none());

    let second = owned.dir("models-b");
    s.set_aidefringe_models_dir(Some(second.clone()));
    let changed = cache.scope(&s);
    assert_ne!(changed.models, scope.models);
    assert_eq!(changed.library, scope.library);
    assert!(cache.settings_command(&s, &request(scope, SettingsAction::RemoveModel)).is_err());
    let current = cache.settings(&mut s);
    assert_eq!(current.scope, changed);
    assert_eq!(current.dir.as_deref().map(Path::new), Some(second.as_path()));
    let stale_library = StoreScope { library: changed.library.wrapping_add(1), ..changed };
    assert!(cache.settings_command(&s, &request(stale_library, SettingsAction::RemoveModel)).is_err());
}

#[test]
fn inspect_accept_and_install_mapping_handles_bad_files_scope_and_errors() {
    let owned = Owned::new("install");
    let models = owned.dir("models");
    let mut s = session(&owned, &models);
    let mut cache = Cache::default();
    let scope = cache.scope(&s);
    assert!(cache.accept_command().is_err(), "nothing picked yet");

    let path = model_file(&models);
    cache.inspect(&mut s, &path).unwrap();
    let settings = cache.settings(&mut s);
    let picked = settings.picked.as_ref().expect("picked model is staged");
    assert_eq!(picked.id, "synthetic");
    assert_eq!(picked.name, "Synthetic push");
    assert_eq!(picked.version, "2");
    assert_eq!(picked.licence, "MIT");
    assert_eq!(picked.notice.as_deref(), Some("Synthetic notice."));
    assert!(settings.rejected.is_none());

    let (cmd, params) = cache.accept_command().unwrap();
    assert_eq!(cmd, "aiDefringe.models.install");
    assert_eq!(params["path"], path);
    assert_eq!(params["acknowledged"], true);
    assert_eq!(params["model"]["id"], "synthetic");
    assert_eq!(cache.settings_command(&s, &request(scope, SettingsAction::AcceptPicked)).unwrap(), Some((cmd, params)));
    assert_eq!(cache.settings_command(&s, &request(scope, SettingsAction::RemoveModel)).unwrap(), Some(("aiDefringe.models.remove", json!({}))));
    assert!(cache.settings_command(&s, &request(scope, SettingsAction::PickFile)).is_err());
    assert!(cache.settings_command(&s, &request(scope, SettingsAction::CancelPicked)).is_err());
    let stale = StoreScope { models: scope.models.wrapping_add(1), ..scope };
    assert!(cache.settings_command(&s, &request(stale, SettingsAction::RemoveModel)).is_err());

    cache.cancel_picked();
    assert!(cache.settings(&mut s).picked.is_none());
    assert!(cache.accept_command().is_err());

    let missing = owned.root.join("missing.onnx");
    assert!(cache.inspect(&mut s, &missing.to_string_lossy()).is_err());
    assert!(cache.settings(&mut s).rejected.is_some());
    cache.finish_install(Err("invalid parameters for `aiDefringe.models.install`: changed after you accepted it".into()));
    let rejected = cache.settings(&mut s);
    assert!(rejected.picked.is_none());
    assert_eq!(rejected.rejected.as_deref(), Some("changed after you accepted it"));
    cache.finish_install(Ok(Value::Null));
    assert!(cache.settings(&mut s).rejected.is_none());

    cache.inspect(&mut s, &path).unwrap();
    cache.finish_remove(Ok(()));
    assert_eq!(cache.settings(&mut s).picked.as_ref().map(|model| model.id.as_str()), Some("synthetic"));
    cache.finish_remove(Err("invalid parameters for `aiDefringe.models.remove`: busy".into()));
    assert_eq!(cache.settings(&mut s).rejected.as_deref(), Some("busy"));
}

#[test]
fn section_commands_are_scoped_to_the_active_photo_and_reject_host_actions() {
    let owned = Owned::new("commands");
    let models = owned.dir("models");
    let mut s = session(&owned, &models);
    let active = s.active().unwrap();
    let photo = PhotoRef { library: s.library_generation(), id: active.0 };
    assert_eq!(
        aidefringe::section_command(&s, &SectionAction::SetEnabled { photo, enabled: true }).unwrap(),
        Some(("aiDefringe.toggle", json!({"id": active.0, "enabled": true})))
    );
    assert_eq!(aidefringe::section_command(&s, &SectionAction::Retry { photo }).unwrap(), Some(("aiDefringe.retry", json!({"id": active.0}))));
    assert_eq!(aidefringe::section_command(&s, &SectionAction::OpenSettings).unwrap_err(), "This AI Defringe request belongs to the host");
    let ids = s.visible_shared().1;
    let other = ids.iter().copied().find(|id| *id != active).expect("demo library has more than one photo");
    s.execute("library.select", &json!({"ids": [other]})).unwrap();
    assert!(aidefringe::section_command(&s, &SectionAction::SetEnabled { photo, enabled: false }).is_err());
    assert!(aidefringe::section_command(&s, &SectionAction::Retry { photo }).is_err());
    let wrong_library = PhotoRef { library: photo.library.wrapping_add(1), ..photo };
    assert!(aidefringe::section_command(&s, &SectionAction::SetEnabled { photo: wrong_library, enabled: false }).is_err());
}
