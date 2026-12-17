//! Denoise display snapshots, scope checks and command adaptation against a real synthetic session.
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use lightcraft_engine::{
    Session,
    catalog::{MediaKind, Op, Photo, PhotoId, Source},
};
use lightcraft_workspace_api::{
    PhotoRef,
    denoise::{DetailAction, DownloadState, ModelTerms, Pace, RunOn, SettingsAction, SettingsRequest, StoreScope, TermsKind},
};
use lightcraft_workspace_runtime::denoise::{Cache, parse_terms};
use serde_json::json;

struct Owned {
    root: PathBuf,
}

impl Owned {
    fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("lc-workspace-denoise-{tag}-{}-{n}", std::process::id()));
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

fn session_with_models(root: &Owned, models: &Path) -> Session {
    let mut session = Session::new().with_fs();
    session.clock = Box::new(|| "2026-12-17T10:00:00Z".into());
    session.xmp.auto_write = false;
    session.set_denoise_models_dir(Some(models.to_path_buf()));
    session.open_library(root.dir("library"), false).unwrap();
    session
}

fn raw_session(root: &Owned) -> (Session, PhotoId, PhotoId) {
    let models = root.dir("models");
    let mut session = session_with_models(root, &models);
    let photos = [PhotoId(1), PhotoId(2)];
    for id in photos {
        let name = format!("IMG_{}.dng", id.0);
        let mut photo = Photo::new(
            id,
            Source::File { path: root.root.join(&name).to_string_lossy().into_owned() },
            &name,
            "DNG",
            6000,
            4000,
            "2026-12-01T00:00:00",
        );
        photo.kind = MediaKind::Raw;
        session.commit("Synthetic raw", Op::AddPhoto { photo: Box::new(photo) }).unwrap();
    }
    session.execute("library.select", &json!({"ids": [photos[0].0]})).unwrap();
    (session, photos[0], photos[1])
}

fn request(scope: StoreScope, action: SettingsAction) -> SettingsRequest {
    SettingsRequest { scope, action }
}

#[test]
fn detail_snapshot_reuses_arcs_refreshes_after_edit_and_refuses_stale_targets() {
    let owned = Owned::new("detail");
    let (mut session, first, second) = raw_session(&owned);
    let mut cache = Cache::default();
    let original = cache.detail(&mut session, first, 10.0).expect("raw photo has a detail view");
    assert!(original.applicable);
    assert!(!original.enabled);
    assert_eq!(original.sharpening.len(), 4);
    assert_eq!(original.noise.len(), 6);
    assert_eq!(original.denoise_amount.parameter.id, "enhance.denoise");
    assert_eq!(original.hot_pixels, Some(false));
    assert!(original.method.as_ref().is_some_and(|method| !method.choices.is_empty()));
    assert!(Arc::ptr_eq(&original, &cache.detail(&mut session, first, 10.25).expect("cached view")));

    session.execute("develop.set", &json!({"control": "enhance.denoise", "value": 37.0})).unwrap();
    let edited = cache.detail(&mut session, first, 10.5).expect("edited view");
    assert!(!Arc::ptr_eq(&original, &edited));
    assert_eq!(edited.denoise_amount.parameter.value, 37.0);

    let toggle = DetailAction::Toggle { photo: original.photo, enabled: true };
    let select = DetailAction::SelectModel { photo: original.photo, model: "builtin".into() };
    let make = DetailAction::Make { photo: original.photo };
    let retry = DetailAction::Retry { photo: original.photo };
    assert_eq!(cache.detail_command(&session, &toggle).unwrap(), ("denoise.toggle", json!({"id": first.0, "enabled": true})));
    assert_eq!(cache.detail_command(&session, &select).unwrap(), ("denoise.photo.model", json!({"id": first.0, "model": "builtin"})));
    assert_eq!(cache.detail_command(&session, &make).unwrap(), ("denoise.queue", json!({"ids": [first.0]})));
    assert_eq!(cache.detail_command(&session, &retry).unwrap(), ("denoise.queue", json!({"ids": [first.0], "retry": true})));
    assert!(cache.detail_command(&session, &DetailAction::SelectModel { photo: original.photo, model: " ".into() }).is_err());

    session.execute("library.select", &json!({"ids": [second.0]})).unwrap();
    assert!(cache.detail_command(&session, &toggle).is_err(), "an action for the previous active photo is refused");
    let mut other = Session::new();
    assert!(cache.detail_command(&other, &make).is_err(), "a reused photo number in another library is refused");
    assert!(cache.detail(&mut other, first, 11.0).is_none());
    let status = Cache::detail_status(&session, PhotoRef { library: session.library_generation(), id: first.0 });
    assert_eq!(status.auto, session.denoise_auto());
}

#[test]
fn settings_snapshot_maps_registered_commands_and_rejects_old_library_or_model_folder() {
    let owned = Owned::new("settings");
    let first_models = owned.dir("models-a");
    let mut session = session_with_models(&owned, &first_models);
    let mut cache = Cache::default();
    let settings = cache.settings(&mut session, 1.0);
    assert!(settings.dir.as_deref().is_some_and(|dir| Path::new(dir) == first_models.as_path()));
    assert!(Arc::ptr_eq(&settings, &cache.settings(&mut session, 1.25)));
    let scope = settings.scope;

    for (action, command, params) in [
        (SettingsAction::SetRunOn(RunOn::Gpu), "denoise.settings", json!({"runOn": "gpu"})),
        (SettingsAction::RetryGpu(RunOn::Cpu), "denoise.settings", json!({"runOn": "cpu"})),
        (SettingsAction::SetAuto(true), "denoise.settings", json!({"auto": true})),
        (SettingsAction::SetCacheGb(50), "denoise.settings", json!({"cacheGb": 50})),
        (SettingsAction::ClearCache, "denoise.clear", json!({})),
        (SettingsAction::QueueAll, "denoise.queue", json!({"scope": "withAmount"})),
        (SettingsAction::CancelAll, "denoise.cancel", json!({})),
        (SettingsAction::SelectDefault(Some("raw".into())), "denoise.models.select", json!({"id": "raw"})),
        (SettingsAction::SelectDefault(None), "denoise.models.select", json!({"id": null})),
        (SettingsAction::RemoveModel("raw".into()), "denoise.models.remove", json!({"id": "raw"})),
        (SettingsAction::CancelDownload("raw".into()), "denoise.models.downloadCancel", json!({"id": "raw"})),
    ] {
        assert_eq!(cache.settings_command(&session, &request(scope, action)).unwrap(), (command, params));
    }
    for action in [SettingsAction::PickModelFile, SettingsAction::OpenPage("https://example.org".into()), SettingsAction::Download("raw".into())] {
        assert!(cache.settings_command(&session, &request(scope, action)).is_err());
    }

    let second_models = owned.dir("models-b");
    session.set_denoise_models_dir(Some(second_models));
    assert!(cache.settings_command(&session, &request(scope, SettingsAction::ClearCache)).is_err());
    let changed = cache.settings(&mut session, 2.0);
    assert_ne!(changed.scope.models, scope.models);
    let model_request = request(changed.scope, SettingsAction::ClearCache);
    session.open_library(owned.dir("library-b"), false).unwrap();
    assert!(cache.settings_command(&session, &model_request).is_err());
    let opened = cache.settings(&mut session, 3.0);
    assert_ne!(opened.scope.library, changed.scope.library);
    assert_eq!(cache.settings_command(&session, &request(opened.scope, SettingsAction::ClearCache)).unwrap(), ("denoise.clear", json!({})));
}

#[test]
fn model_install_mapping_parse_terms_and_real_engine_inspection_are_bounded() {
    let owned = Owned::new("install");
    let models = owned.dir("models");
    let mut session = session_with_models(&owned, &models);
    let download = ModelTerms {
        kind: TermsKind::Model,
        denoise: true,
        path: None,
        download: Some("raw".into()),
        file_name: "raw".into(),
        size_bytes: Some(1024),
        model: None,
        already_installed: false,
        host: Some("example.org".into()),
        assumptions: vec![],
        reason: None,
    };
    assert_eq!(Cache::install_command(&download).unwrap(), (("denoise.models.download", json!({"id": "raw", "acknowledged": true})), "raw".into()));
    let local = ModelTerms { download: None, path: Some("/tmp/model.onnx".into()), file_name: "model.onnx".into(), ..download.clone() };
    assert_eq!(
        Cache::install_command(&local).unwrap(),
        (("denoise.models.install", json!({"path": "/tmp/model.onnx", "acknowledged": true, "background": true})), "local-install".into())
    );
    assert!(Cache::install_command(&ModelTerms { download: None, path: None, ..local }).is_err());

    assert_eq!(parse_terms(&json!({})).kind, TermsKind::Unsupported, "an empty compatibility dialog stays informational");
    let parsed = parse_terms(&json!({
        "kind": "known",
        "domain": "denoise",
        "download": "raw",
        "host": "example.org",
        "alreadyInstalled": false,
        "model": {"name": "Raw", "version": "1", "licence": {"name": "MIT", "commercial": "yes"}},
        "assumptions": ["synthetic"]
    }));
    assert_eq!(parsed.kind, TermsKind::Model);
    assert!(parsed.denoise);
    assert_eq!(parsed.download.as_deref(), Some("raw"));
    assert_eq!(parsed.model.as_ref().map(|model| model.name.as_str()), Some("Raw"));
    assert_eq!(parsed.assumptions, ["synthetic"]);

    let junk = owned.root.join("not-a-model.onnx");
    std::fs::write(&junk, b"not a model").unwrap();
    let error = Cache::inspect(&mut session, &junk.to_string_lossy()).expect_err("the engine refuses a manifest-less file");
    assert!(error.contains("No denoise-model.json"), "{error}");
}

#[test]
fn pacing_and_download_watch_stay_bounded_without_a_worker() {
    let owned = Owned::new("pump");
    let models = owned.dir("models");
    let mut session = session_with_models(&owned, &models);
    let mut cache = Cache::default();
    cache.watch("not-running");
    cache.pump(&mut session, 10.0, Pace::Full);
    assert!(cache.next_pump_in(10.0) <= Duration::from_secs(1));
    cache.expedite_pump(10.0);
    assert!(cache.next_pump_in(10.0) <= Duration::from_millis(100));
    let epoch = cache.epoch;
    cache.invalidate();
    assert_eq!(cache.epoch, epoch + 1);
    let empty_download = parse_terms(&json!({"kind": "known", "download": "x"}));
    assert!(matches!(empty_download.download.as_deref(), Some("x")));
    assert!(!matches!(DownloadState::Cancelled, DownloadState::Installing));
}
