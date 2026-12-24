//! Procedural PNGs and synthetic catalog records only.
use super::*;
use crate::{Selection, activity::Cancel};
use lightcraft_catalog::PhotoId;
use serde_json::json;

struct Sandbox(PathBuf);
impl Sandbox {
    fn new(label: &str) -> Self {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("lc-{label}-{stamp}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let p = path.canonicalize().unwrap();
        for sub in ["source", "output", "photos"] {
            fs::create_dir(p.join(sub)).unwrap();
        }
        Self(p)
    }
    fn photo(&self, folder: &str, seed: u8) -> PathBuf {
        let photo = self.0.join("photos").join(folder).join("one.png");
        fs::create_dir_all(photo.parent().unwrap()).unwrap();
        let img = lightcraft_raster::Rgba8 { width: 20, height: 12, data: (0..240).map(|n| [n as u8, seed, 80, 255]).collect() };
        let bytes = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&img), &Default::default()).unwrap();
        fs::write(&photo, bytes).unwrap();
        photo
    }
    fn session(&self) -> Session {
        let mut s = Session::new().with_fs();
        s.open_library(self.0.join("source"), false).unwrap();
        s
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn import(s: &mut Session, path: &Path) -> PhotoId {
    let r = s.execute("library.import", &json!({"paths":[path]})).unwrap();
    PhotoId(r["imported"][0].as_u64().unwrap())
}
fn original(s: &Session, id: PhotoId) -> PathBuf {
    let Source::File { path } = &s.catalog.photo(id).unwrap().source else { panic!("expected a file") };
    path.into()
}

#[test]
fn detached_archive_decodes_keeps_edits_shares_copies_and_disambiguates_names() {
    let sandbox = Sandbox::new("archive");
    let mut s = sandbox.session();
    let first = sandbox.photo("a", 12);
    let a = import(&mut s, &first);
    let b = import(&mut s, &sandbox.photo("b", 35));
    s.selection = Selection::single(a);
    s.execute("develop.set", &json!({"control":"light.exposure","value":1.0})).unwrap();
    let copy = s.execute("photo.virtualCopy", &json!({"ids":[a]})).unwrap()["ids"][0].as_u64().unwrap();
    fs::write(first.with_extension("XMP"), "synthetic stem sidecar").unwrap();
    fs::write(first.with_extension("png.xmp"), "synthetic file sidecar").unwrap();
    fs::write(first.with_file_name("unrelated.xmp"), "not part of the library").unwrap();
    let guard = s.activity.start("archive", "Archive", Cancel::Yes);
    let plan = Archive::capture(&s).unwrap();
    let result = plan.run(&sandbox.0.join("output"), &guard.handle()).unwrap();
    assert_eq!((result.originals, result.attachments), (2, 2));
    assert_eq!(original(&s, a), first);
    s.close_library().unwrap();
    drop(s);
    fs::rename(sandbox.0.join("photos"), sandbox.0.join("offline")).unwrap();
    fs::rename(sandbox.0.join("source"), sandbox.0.join("old")).unwrap();
    let mut out = Session::new().with_fs();
    out.open_library(&result.path, false).unwrap();
    let mapped = original(&out, a);
    assert!(mapped.starts_with(&result.path));
    assert_eq!(original(&out, PhotoId(copy)), mapped);
    assert_ne!(original(&out, b), mapped);
    assert!(mapped.with_extension("XMP").is_file() && mapped.with_extension("png.xmp").is_file());
    assert!(!mapped.with_file_name("unrelated.xmp").exists());
    assert!(lightcraft_codecs::decode(&fs::read(mapped).unwrap(), Default::default()).is_ok());
    out.selection = Selection::single(a);
    let previous = out.catalog.photo(a).unwrap().develop.light.exposure;
    assert!(previous > 0.);
    out.execute("develop.set", &json!({"control":"light.exposure","value":-0.5})).unwrap();
    assert!(out.catalog.photo(a).unwrap().develop.light.exposure < previous);
    assert_eq!(out.catalog.photo(PhotoId(copy)).unwrap().develop.light.exposure, previous);
}

#[test]
fn archived_stack_can_rebuild_with_original_library_and_photo_tree_offline() {
    let sandbox = Sandbox::new("archive-project");
    let mut s = sandbox.session();
    let ids = [12, 90, 211].map(|green| import(&mut s, &sandbox.photo(&green.to_string(), green)));
    let master = s
        .execute(
            "merge.stack",
            &json!({"ids":ids,"align":false,"mode":"mean","autoSettings":false,
        "disabled":[3],"strokes":[{"action":"keep","source":1,"radius":0.1,"points":[[0.25,0.5]]}]}),
        )
        .unwrap();
    let guard = s.activity.start("archive", "Archive", Cancel::Yes);
    let result = Archive::capture(&s).unwrap().run(&sandbox.0.join("output"), &guard.handle()).unwrap();
    s.close_library().unwrap();
    drop(s);
    fs::rename(sandbox.0.join("photos"), sandbox.0.join("offline")).unwrap();
    fs::rename(sandbox.0.join("source"), sandbox.0.join("old")).unwrap();
    let mut copy = Session::new().with_fs();
    copy.open_library(&result.path, false).unwrap();
    let id = &master["id"];
    let project = copy.execute("merge.project", &json!({"id":id})).unwrap();
    assert_eq!(project["ids"], json!(ids));
    assert_eq!(project["params"]["disabled"], json!([3]));
    let next = copy.execute("merge.rebuild", &json!({"id":id,"changes":{"disabled":[],"master":"tiff32"}})).unwrap();
    assert_ne!(next["id"], *id);
    let path = original(&copy, PhotoId(next["id"].as_u64().unwrap()));
    assert!(path.starts_with(&result.path));
    let decoded = lightcraft_codecs::decode(&fs::read(path).unwrap(), Default::default()).unwrap();
    assert!(decoded.float && decoded.bit_depth == 32);
    assert!(decoded.image.get(5, 6)[1] < decoded.image.get(15, 6)[1], "the kept region should use the darker source");
}

#[test]
fn closed_source_remains_untouched_and_a_bad_original_publishes_nothing() {
    let sandbox = Sandbox::new("missing");
    let mut s = sandbox.session();
    let file = sandbox.photo("a", 22);
    let id = import(&mut s, &file);
    assert!(s.catalog.photo(id).unwrap().content_hash.is_some());
    s.close_library().unwrap();
    let guard = s.activity.start("archive", "Archive", Cancel::Yes);
    let source = sandbox.0.join("source");
    let out = sandbox.0.join("output");
    assert!(Archive::from_disk(&source).is_err(), "a live session owns the library lock");
    drop(s);
    let catalog_before = fs::read(source.join(SNAPSHOT)).unwrap();
    let plan = Archive::from_disk(&source).unwrap();
    assert!(plan.run(&source, &guard.handle()).is_err());
    let mut replaced = fs::read(&file).unwrap();
    replaced.rotate_left(1);
    fs::write(&file, replaced).unwrap();
    assert!(Archive::from_disk(&source).unwrap().run(&out, &guard.handle()).is_err());
    fs::remove_file(file).unwrap();
    assert!(Archive::from_disk(&source).unwrap().run(&out, &guard.handle()).is_err());
    assert_eq!(fs::read(source.join(SNAPSHOT)).unwrap(), catalog_before);
    assert_eq!(fs::read_dir(out).unwrap().count(), 0);
}

#[test]
fn cancelling_leaves_existing_destination_files_alone() {
    let sandbox = Sandbox::new("cancel");
    let mut s = sandbox.session();
    import(&mut s, &sandbox.photo("a", 45));
    let out = sandbox.0.join("output");
    fs::write(out.join("notes"), "keep").unwrap();
    let guard = s.activity.start("archive", "Archive", Cancel::Yes);
    s.activity.cancel(guard.id()).unwrap();
    assert!(Archive::capture(&s).unwrap().run(&out, &guard.handle()).is_err());
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(out.join("notes")).unwrap(), "keep");
}

#[test]
fn backup_and_restore_work_offline_and_keep_the_source_editable() {
    let sandbox = Sandbox::new("backup");
    let mut s = sandbox.session();
    let original_path = sandbox.photo("a", 73);
    let id = import(&mut s, &original_path);
    s.selection = Selection::single(id);
    s.execute("develop.set", &json!({"control":"light.exposure","value":0.75})).unwrap();
    let first = s.catalog.photo(id).unwrap().develop.clone();
    let lut = sandbox.0.join("identity.cube");
    let mut table = String::from("LUT_3D_SIZE 2\n");
    for n in 0..8 {
        table += &format!("{} {} {}\n", n & 1, (n >> 1) & 1, n >> 2);
    }
    fs::write(&lut, &table).unwrap();
    s.lut_profiles.push(crate::cmd::lut_profiles::LutProfile {
        id: "lut:temp-archive".into(),
        name: "Identity".into(),
        group: "Test".into(),
        file: utf8(&lut).unwrap().into(),
    });
    let offline = sandbox.0.join("offline");
    fs::rename(original_path.parent().unwrap(), &offline).unwrap();
    let out = sandbox.0.join("output");
    let guard = s.activity.start("archive", "Backup", Cancel::Yes);
    let captured = Archive::capture(&s).unwrap();
    s.execute("develop.set", &json!({"control":"light.exposure","value":-1.25})).unwrap();
    let backup = captured.backup(&out, &guard.handle()).unwrap();
    assert!(!backup.path.join("Originals").exists() && !super::super::is_library(&backup.path));
    fs::remove_file(lut).unwrap();
    let moved = sandbox.0.join("moved");
    fs::rename(&backup.path, &moved).unwrap();
    let restored = restore(&moved, &out, &guard.handle()).unwrap();
    let mut new = Session::new().with_fs();
    new.open_library(&restored.path, false).unwrap();
    assert_eq!(original(&new, id), original_path);
    assert_eq!(new.catalog.photo(id).unwrap().develop, first);
    assert_ne!(s.catalog.photo(id).unwrap().develop, first);
    let profile = Path::new(&new.lut_profiles[0].file);
    assert!(profile.starts_with(&restored.path));
    assert_eq!(fs::read_to_string(profile).unwrap(), table);
    assert!(moved.join("catalog.backup").is_file());
}

#[test]
fn restore_rejects_altered_payloads_and_unlisted_paths_without_publishing() {
    let sandbox = Sandbox::new("damaged");
    let mut s = sandbox.session();
    import(&mut s, &sandbox.photo("a", 11));
    let guard = s.activity.start("archive", "Backup", Cancel::Yes);
    let out = sandbox.0.join("output");
    let backup = Archive::capture(&s).unwrap().backup(&out, &guard.handle()).unwrap().path;
    let manifest = backup.join("manifest.json");
    let mut files: Manifest = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    let orig = fs::read(&manifest).unwrap();
    files.files.insert("Profiles/../outside.cube".into(), Entry { size: 0, digest: String::new() });
    fs::write(&manifest, serde_json::to_vec(&files).unwrap()).unwrap();
    assert!(restore(&backup, &out, &guard.handle()).is_err());
    fs::write(manifest, orig).unwrap();
    let payload = backup.join("catalog.backup");
    let mut bytes = fs::read(&payload).unwrap();
    bytes.rotate_left(1);
    fs::write(payload, bytes).unwrap();
    assert!(restore(&backup, &out, &guard.handle()).is_err());
    assert_eq!(fs::read_dir(out).unwrap().count(), 1);
}
