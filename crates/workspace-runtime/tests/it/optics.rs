//! Optics snapshots, lens-profile reads and registered-command adaptation against a real synthetic session.
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use lightcraft_engine::{
    Session,
    catalog::{MediaKind, Op, Photo, PhotoId, Source},
    develop::{EmbeddedLens, LensSource},
    lens_profiles,
};
use lightcraft_workspace_api::{
    PhotoRef,
    optics::{Action, LensReadout, Tool},
};
use lightcraft_workspace_runtime::optics::{self, Cache};
use serde_json::json;

struct Owned {
    root: PathBuf,
}

impl Owned {
    fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("lc-workspace-optics-{tag}-{}-{n}", std::process::id()));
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

fn raw(root: &Path, id: u64, lens_profile: bool, embedded: Option<EmbeddedLens>, lens: &str) -> Photo {
    let name = format!("IMG_{id}.dng");
    let mut photo = Photo::new(
        PhotoId(id),
        Source::File { path: root.join(&name).to_string_lossy().into_owned() },
        &name,
        "DNG",
        6000,
        4000,
        "2026-12-01T00:00:00",
    );
    photo.kind = MediaKind::Raw;
    photo.meta.make = "Synthetic Camera Co".into();
    photo.meta.camera = "Synthetic Model".into();
    photo.meta.lens = lens.into();
    photo.embedded_lens = embedded.map(Box::new);
    let mut settings = (*photo.develop).clone();
    settings.optics.lens_profile = lens_profile;
    photo.develop = Arc::new(settings);
    photo
}

fn session(owned: &Owned) -> (Session, [PhotoId; 4]) {
    let mut s = Session::new().with_fs();
    s.clock = Box::new(|| "2026-12-17T10:00:00Z".into());
    s.xmp.auto_write = false;
    s.open_library(owned.dir("library"), false).unwrap();
    let photos = [
        raw(&owned.root, 1, true, None, "Synthetic 50mm"),
        raw(&owned.root, 2, true, Some(EmbeddedLens { source: LensSource::File, ..Default::default() }), "Embedded 35mm"),
        raw(&owned.root, 3, false, None, "Synthetic 85mm"),
        raw(&owned.root, 4, true, None, ""),
    ];
    for photo in photos {
        s.commit("Synthetic raw", Op::AddPhoto { photo: Box::new(photo) }).unwrap();
    }
    s.execute("library.select", &json!({"ids": [1, 2, 3, 4], "active": 1})).unwrap();
    (s, [PhotoId(1), PhotoId(2), PhotoId(3), PhotoId(4)])
}

#[test]
fn cache_reuses_arcs_invalidates_by_settings_and_generation_and_filters_lookups() {
    let owned = Owned::new("snapshot");
    let (mut s, ids) = session(&owned);
    let photo = PhotoRef { library: s.library_generation(), id: ids[0].0 };
    let mut cache = Cache::default();
    let first = cache.read(&s, ids[0]).expect("raw photo has an optics view");
    assert_eq!(first.photo, photo);
    assert!(!first.remove_ca);
    assert!(first.lens_profile);
    assert_eq!(first.profile.iter().map(|row| row.parameter.id).collect::<Vec<_>>(), ["optics.profileDistortion", "optics.profileVignetting"]);
    assert!(first.profile.iter().all(|row| !row.parameter.enabled), "no embedded lens, so profile sliders stay disabled");
    assert_eq!(
        first.manual.iter().map(|row| row.parameter.id).collect::<Vec<_>>(),
        ["optics.distortion", "optics.vignetting", "optics.vignettingMidpoint"]
    );
    assert!(!first.manual[2].parameter.enabled, "midpoint only enables with vignetting");
    assert_eq!(first.defringe.len(), 6);
    assert_eq!(first.lateral.len(), 2);
    let lens = first.lens.as_ref().expect("lens corrections enabled");
    assert_eq!(lens.readout, LensReadout::NotFound("Synthetic 50mm".into()));
    assert!(lens.picker.as_ref().is_none_or(|picker| picker.current.is_none()));
    assert!(Arc::ptr_eq(&first, &cache.read(&s, ids[0]).unwrap()));

    lens_profiles::reload();
    let reloaded = cache.read(&s, ids[0]).unwrap();
    assert!(!Arc::ptr_eq(&first, &reloaded), "a database generation change rebuilds the view");

    s.execute("develop.merge", &json!({"settings": {"optics": {"remove_ca": true}}, "label": "Remove CA"})).unwrap();
    let edited = cache.read(&s, ids[0]).unwrap();
    assert!(!Arc::ptr_eq(&reloaded, &edited));
    assert!(edited.remove_ca);

    let second = cache.read(&s, ids[1]).unwrap();
    let second_lens = second.lens.as_ref().unwrap();
    assert_eq!(second_lens.readout, LensReadout::FromFile);
    assert!(second.profile.iter().all(|row| row.parameter.enabled), "an embedded lens enables profile sliders");
    assert_eq!(optics::look_up_ids(&s, ids[0]), [ids[0], ids[3]]);

    cache.invalidate();
    let rebuilt = cache.read(&s, ids[0]).unwrap();
    assert!(!Arc::ptr_eq(&edited, &rebuilt));
    assert!(cache.read(&Session::new(), ids[0]).is_none());
    assert!(cache.read(&s, PhotoId(999)).is_none());
}

#[test]
fn commands_map_registered_edits_and_refuse_stale_or_host_only_requests() {
    let owned = Owned::new("commands");
    let (mut s, ids) = session(&owned);
    let photo = PhotoRef { library: s.library_generation(), id: ids[0].0 };
    let (cmd, params) = optics::command(&s, &Action::SetRemoveCa { photo, value: true }).unwrap().unwrap();
    assert_eq!(cmd, "develop.merge");
    assert_eq!(params, json!({"settings": {"optics": {"remove_ca": true}}, "label": "Remove CA"}));
    s.execute(cmd, &params).unwrap();
    assert!(s.develop_of(ids[0]).unwrap().optics.remove_ca);
    assert_eq!(optics::command(&s, &Action::SetRemoveCa { photo, value: true }).unwrap(), None);

    let third = PhotoRef { library: s.library_generation(), id: ids[2].0 };
    s.execute("library.select", &json!({"ids": [ids[2].0], "active": ids[2].0})).unwrap();
    let (cmd, params) = optics::command(&s, &Action::SetLensProfile { photo: third, value: true }).unwrap().unwrap();
    assert_eq!(cmd, "develop.merge");
    assert_eq!(params, json!({"settings": {"optics": {"lens_profile": true}}, "label": "Lens Corrections"}));
    s.execute(cmd, &params).unwrap();
    assert!(s.develop_of(ids[2]).unwrap().optics.lens_profile);
    assert_eq!(optics::command(&s, &Action::SetLensProfile { photo: third, value: true }).unwrap(), None);
    assert!(optics::look_up_ids(&s, ids[2]).contains(&ids[2]));

    let (cmd, params) = optics::command(&s, &Action::ChooseLens { photo: third, name: "  Chosen 50mm  ".into() }).unwrap().unwrap();
    assert_eq!(cmd, "photo.chooseLensProfile");
    assert_eq!(params, json!({"ids": [ids[2].0], "lens": "Chosen 50mm"}));
    assert!(optics::command(&s, &Action::ChooseLens { photo: third, name: "   ".into() }).is_err());

    s.execute("library.select", &json!({"ids": [ids[0].0], "active": ids[0].0})).unwrap();
    assert!(optics::command(&s, &Action::SetRemoveCa { photo: third, value: false }).is_err());
    let old_library = PhotoRef { library: third.library.wrapping_add(1), id: third.id };
    assert!(optics::command(&s, &Action::SetRemoveCa { photo: old_library, value: false }).is_err());
    assert_eq!(
        optics::command(&s, &Action::SetTool { photo, tool: Some(Tool::SampleFringe) }).unwrap_err(),
        "This optics request belongs to the host"
    );
    assert_eq!(optics::tool_name(Tool::SampleFringe), "tat:defringe");
    assert_eq!(optics::parse_tool("tat:defringe"), Some(Tool::SampleFringe));
    assert_eq!(optics::parse_tool("other"), None);
    assert!(optics::is_tool("tat:defringe", Tool::SampleFringe));
}

#[test]
fn readout_explains_the_profile_source_or_why_there_is_none() {
    let s = Session::new();
    let owned = Owned::new("readout");
    let mut photo = raw(&owned.root, 1, true, None, "Synthetic 50mm");
    assert_eq!(optics::readout(&s, &photo), LensReadout::NotFound("Synthetic 50mm".into()));
    photo.kind = MediaKind::Image;
    photo.format = "JPG".into();
    assert_eq!(optics::readout(&s, &photo), LensReadout::RenderedImage);
    photo.kind = MediaKind::Raw;
    photo.format = "DNG".into();
    photo.preview_only = Some("preview".into());
    assert_eq!(optics::readout(&s, &photo), LensReadout::PreviewOnly);
    photo.preview_only = None;
    photo.meta.lens.clear();
    assert_eq!(optics::readout(&s, &photo), LensReadout::NoLens);
    photo.kind = MediaKind::Video;
    assert_eq!(optics::readout(&s, &photo), LensReadout::Video);
    photo.kind = MediaKind::Raw;
    photo.embedded_lens = Some(Box::new(EmbeddedLens { source: LensSource::File, ..Default::default() }));
    assert_eq!(optics::readout(&s, &photo), LensReadout::FromFile);
    photo.meta.lens = "  Chosen lens  ".into();
    photo.embedded_lens = Some(Box::new(EmbeddedLens { source: LensSource::Chosen, ..Default::default() }));
    assert_eq!(optics::readout(&s, &photo), LensReadout::Chosen("Chosen lens".into()));
    photo.meta.lens = "Database lens".into();
    photo.embedded_lens = Some(Box::new(EmbeddedLens { source: LensSource::Database, ..Default::default() }));
    assert!(matches!(optics::readout(&s, &photo), LensReadout::Database(name) if !name.is_empty()));
}
