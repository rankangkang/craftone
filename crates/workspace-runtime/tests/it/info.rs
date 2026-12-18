//! Info panel display model, mixed metadata, copyright and rename-copy command mapping.
use lightcraft_engine::{
    Session,
    catalog::{self, CopyrightStatus, Op, Photo, PhotoId, Source},
};
use lightcraft_workspace_api::{
    Label,
    info::{Action, CopyrightStatus as ApiStatus},
};
use lightcraft_workspace_runtime::metadata;
use serde_json::json;

fn photo(s: &mut Session, name: &str, title: &str) -> PhotoId {
    let id = s.catalog.alloc_photo_id();
    let mut p = Photo::new(id, Source::Demo { scene: 0 }, name, "JPEG", 300, 200, "2026-05-01T12:00:00");
    p.meta.title = title.to_owned();
    p.meta.caption = "Shared caption".into();
    p.meta.camera = "Test Camera".into();
    p.meta.lens = "Test Lens".into();
    p.meta.focal_mm = Some(50.0);
    p.meta.shutter = "1/125".into();
    p.meta.aperture = Some(2.8);
    p.meta.iso = Some(100);
    s.catalog.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
    id
}

fn selected_pair() -> (Session, PhotoId, PhotoId) {
    let mut s = Session::new();
    let a = photo(&mut s, "a.jpg", "Title A");
    let b = photo(&mut s, "b.jpg", "Title B");
    let mut meta = s.catalog.photo(b).unwrap().meta.clone();
    meta.copyright_status = CopyrightStatus::Copyrighted;
    meta.gps = Some((3.0, 4.0));
    s.catalog.apply(Op::SetMeta { id: b, meta: Box::new(meta) }).unwrap();
    let mut meta_a = s.catalog.photo(a).unwrap().meta.clone();
    meta_a.copyright_status = CopyrightStatus::Unknown;
    meta_a.gps = Some((1.0, 2.0));
    s.catalog.apply(Op::SetMeta { id: a, meta: Box::new(meta_a) }).unwrap();
    s.execute("library.select", &json!({"ids":[a,b],"active":a})).unwrap();
    (s, a, b)
}

fn assert_selected_model(info: &lightcraft_workspace_api::info::Info, a: PhotoId, b: PhotoId, library: u64) {
    assert_eq!(info.photo.id, a.0);
    assert_eq!(info.photo.library, library);
    assert!(info.several && info.batch);
    assert_eq!(info.targets.as_ref(), [a.0, b.0]);
    assert_eq!(info.field("title").map(|f| f.value.as_str()), Some("Title A"));
    assert_eq!(info.field("caption").map(|f| f.value.as_str()), Some("Shared caption"));
    assert!(info.is_mixed("title"), "different titles are mixed");
    assert!(info.is_mixed("copyrightStatus"));
    assert!(info.is_mixed("gps"));
    assert!(!info.is_mixed("caption"), "equal values are shared");
    assert_eq!(info.copyright, ApiStatus::Unknown);
    assert_eq!(info.gps, Some([1.0, 2.0]));
    assert_eq!(info.map_gps, Some([1.0, 2.0]));
    assert!(info.map_available);
    assert_eq!(info.gps_text(), "", "mixed GPS has no single shared coordinate");
    assert_eq!(info.gps_pretty(), None);
    assert_eq!(info.camera().camera, "Test Camera");
    assert_eq!(info.camera().lens, "Test Lens");
    assert_eq!(info.camera().width, 300);
    assert_eq!(info.camera().format, "JPEG");
    assert_eq!(info.camera().focal_mm, Some(50.0));
    assert_eq!(info.camera().iso, Some(100));
    assert_eq!(info.rating, 0);
    assert_eq!(info.label, None);
    assert_eq!(info.labels.len(), 5);
    assert!(info.labels.iter().any(|l| l.label == Label::Red && l.key == "Red"));
}

fn assert_single_model(single: &lightcraft_workspace_api::info::Info, a: PhotoId) {
    assert_eq!(single.targets.as_ref(), [a.0]);
    assert!(single.mixed.is_empty());
    assert!(!single.batch);
    assert_eq!(single.gps_text(), "1.000000, 2.000000");
    assert_eq!(single.gps_pretty().as_deref(), Some("1.00000° N, 2.00000° E"));
}

#[test]
fn info_model_reads_fields_camera_and_mixed_metadata() {
    let (mut s, a, b) = selected_pair();
    let mut cache = metadata::Cache::default();
    let info = cache.info(&s, 11, true).expect("selected photos show Info");
    assert_selected_model(&info, a, b, s.library_generation());

    // The same selection and catalog reuses the cached display model.
    let again = cache.info(&s, 11, true).expect("cache reuse");
    assert!(std::sync::Arc::ptr_eq(&info, &again));

    // Without Selected Photos mode the panel is the active photo alone.
    let single = cache.info(&s, 11, false).expect("active photo");
    assert_single_model(&single, a);

    // Editing one photo updates both the mixed list and the cached snapshot.
    let mut meta_b = s.catalog.photo(b).unwrap().meta.clone();
    meta_b.title = "Title A".into();
    s.catalog.apply(Op::SetMeta { id: b, meta: Box::new(meta_b) }).unwrap();
    let updated = cache.info(&s, 11, true).expect("revision invalidates the cache");
    assert!(!std::sync::Arc::ptr_eq(&info, &updated));
    assert!(!updated.is_mixed("title"), "the titles now agree");
    assert!(!updated.is_mixed("caption"));
    assert!(updated.is_mixed("copyrightStatus"));
}

#[test]
fn copyright_and_metadata_actions_map_to_registered_commands() {
    let mut s = Session::new();
    let a = photo(&mut s, "a.jpg", "A");
    let b = photo(&mut s, "b.jpg", "B");
    s.execute("library.select", &json!({"ids":[a,b],"active":a})).unwrap();

    assert_eq!(metadata::copyright_status(CopyrightStatus::Unknown), ApiStatus::Unknown);
    assert_eq!(metadata::copyright_status(CopyrightStatus::Copyrighted), ApiStatus::Copyrighted);
    assert_eq!(metadata::copyright_status(CopyrightStatus::PublicDomain), ApiStatus::PublicDomain);

    let ids: std::sync::Arc<[u64]> = [a.0, b.0].into();
    assert_eq!(
        metadata::commands(&s, &Action::SetCopyright { ids: ids.clone(), status: ApiStatus::PublicDomain }).unwrap(),
        vec![("photo.setMeta", json!({"ids":[a.0,b.0], "copyrightStatus":"publicDomain"}))]
    );
    assert_eq!(
        metadata::commands(&s, &Action::SetMeta { key: "title", ids: ids.clone(), value: "New".into() }).unwrap(),
        vec![("photo.setMeta", json!({"ids":[a.0,b.0], "title":"New"}))]
    );
    assert!(metadata::commands(&s, &Action::SetMeta { key: "title", ids: [].into(), value: "x".into() }).is_err());
    assert!(metadata::commands(&s, &Action::SetCopyright { ids: [999].into(), status: ApiStatus::Unknown }).is_err(), "a missing photo is refused");
    assert_eq!(metadata::commands(&s, &Action::SetScope(true)).unwrap(), vec![("view.infoSelectedPhotos", json!({"on":true}))]);
    assert_eq!(metadata::commands(&s, &Action::Rename).unwrap(), vec![("dialog.rename", json!({}))]);
    assert_eq!(metadata::commands(&s, &Action::Reveal(a.0)).unwrap(), vec![("app.showInFinder", json!({"id":a.0}))]);
    assert!(metadata::commands(&s, &Action::Reveal(999)).is_err());
    assert_eq!(metadata::commands(&s, &Action::Rate { rating: 4 }).unwrap(), vec![("photo.rate", json!({"rating":4}))]);
    assert_eq!(metadata::commands(&s, &Action::SetLabel { label: Some(Label::Red) }).unwrap(), vec![("photo.label", json!({"label":"red"}))]);
    assert_eq!(metadata::commands(&s, &Action::SetLabel { label: None }).unwrap(), vec![("photo.label", json!({"label":"none"}))]);
    assert_eq!(metadata::commands(&s, &Action::AutoPair { id: a.0 }).unwrap(), vec![("photo.autoPair", json!({"id":a.0}))]);
    assert_eq!(
        metadata::commands(&s, &Action::CompareOriginals { active: a.0, peer: b.0 }).unwrap(),
        vec![("library.select", json!({"ids":[a.0,b.0],"active":a.0}))]
    );
    assert_eq!(
        metadata::commands(&s, &Action::PairOriginals { ids: [a.0, b.0], linked: false, mismatch: true }).unwrap(),
        vec![("photo.pairOriginals", json!({"ids":[a.0,b.0],"confirmMismatch":true}))]
    );
    assert_eq!(
        metadata::commands(&s, &Action::PairOriginals { ids: [a.0, b.0], linked: true, mismatch: false }).unwrap(),
        vec![("photo.unpairOriginals", json!({"ids":[a.0,b.0],"confirmMismatch":false}))]
    );
    assert_eq!(metadata::commands(&s, &Action::AllMetadata).unwrap(), vec![("dialog.allMetadata", json!({}))]);
    assert_eq!(metadata::commands(&s, &Action::EditCaptureTime).unwrap(), vec![("dialog.captureTime", json!({}))]);
    assert_eq!(metadata::commands(&s, &Action::FillLocation).unwrap(), vec![("metadata.reverseGeocode", json!({}))]);
}

#[test]
fn rename_copy_and_virtual_copy_note_map_and_show() {
    let mut s = Session::new();
    let original = photo(&mut s, "original.jpg", "Original");
    let copy = s.catalog.alloc_photo_id();
    let mut p = Photo::new(copy, Source::Demo { scene: 1 }, "copy.jpg", "JPEG", 300, 200, "2026-05-01T12:00:00");
    p.copy_of = Some(original);
    p.copy_name = Some("Black & White".into());
    s.catalog.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
    s.execute("library.select", &json!({"ids":[copy],"active":copy})).unwrap();

    let mut cache = metadata::Cache::default();
    let info = cache.info(&s, 5, false).expect("copy info");
    assert!(info.can_rename_copy);
    let note = info.copy.as_ref().expect("copy note");
    assert_eq!(note.name, "Black & White");
    assert_eq!(note.of.as_deref(), Some("original.jpg"));

    assert_eq!(metadata::rename_copy(copy.0, None), ("photo.renameCopy", json!({"id": copy.0})));
    assert_eq!(metadata::rename_copy(copy.0, Some("Sepia")), ("photo.renameCopy", json!({"id": copy.0, "name": "Sepia"})));
    assert_eq!(metadata::commands(&s, &Action::RenameCopy { id: copy.0 }).unwrap(), vec![("photo.renameCopy", json!({"id": copy.0}))]);
}

#[test]
fn focus_text_joins_named_words_and_has_a_fallback() {
    assert_eq!(lightcraft_workspace_api::info::focus_text(&[], "Focus point"), "Focus point");
    assert_eq!(
        lightcraft_workspace_api::info::focus_text(&["AF-C", "Wide", "Animal Eye Tracking"], "Focus point"),
        "AF-C · Wide · Animal Eye Tracking"
    );
    assert_eq!(catalog::keywords::SEP, '|');
}
