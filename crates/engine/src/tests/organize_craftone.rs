use serde_json::json;

use crate::Session;

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("lc-organize-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn open(dir: &std::path::Path) -> Session {
    let mut s = Session::new();
    s.open_library(dir, true).unwrap();
    s
}

#[test]
fn virtual_copy_from_a_past_step_or_version_leaves_history_and_cursor_alone() {
    let mut s = Session::with_demo();
    let id = s.active().unwrap();
    s.execute("develop.set", &json!({"control":"light.exposure","value":0.75})).unwrap();
    let step = s.catalog.photo(id).unwrap().history.len() - 1;
    let saved = s.develop_of(id).unwrap();
    s.execute("version.create", &json!({"name":"Proof"})).unwrap();
    let version = s.catalog.photo(id).unwrap().versions.len() - 1;
    s.execute("develop.set", &json!({"control":"light.exposure","value":-0.25})).unwrap();
    let before = s.catalog.photo(id).unwrap().clone();
    for key in ["historyIndex", "versionIndex"] {
        let result = s.execute("photo.virtualCopy", &json!({"id":id,(key):if key=="historyIndex"{step}else{version}})).unwrap();
        let copy = lightcraft_catalog::PhotoId(result["ids"][0].as_u64().unwrap());
        let p = s.catalog.photo(copy).unwrap();
        assert_eq!(p.develop, saved);
        assert_eq!(p.history_index(), Some(0));
        assert_eq!(s.active(), Some(id));
        assert_eq!(s.catalog.photo(id), Some(&before));
        s.execute("edit.undo", &json!({})).unwrap();
        assert!(s.catalog.photo(copy).is_none());
        s.execute("library.select", &json!({"ids":[id]})).unwrap();
    }
    let count = s.catalog.len();
    for args in [json!({"historyIndex":99999}), json!({"versionIndex":version,"historyIndex":step}), json!({"historyIndex":-1})] {
        assert!(s.execute("photo.virtualCopy", &args).is_err());
    }
    assert_eq!(s.catalog.len(), count);
    assert_eq!(s.catalog.photo(id), Some(&before));
}

#[test]
fn virtual_copy_rename_is_searchable_reversible_and_does_not_rename_the_file() {
    use lightcraft_catalog::{Filter, PhotoId};
    let dir = temp_dir("copy-rename");
    let mut s = open(&dir);
    let master = s.active().unwrap();
    let result = s.execute("photo.virtualCopy", &json!({"id":master,"name":"Inkwash"})).unwrap();
    let copy = PhotoId(result["ids"][0].as_u64().unwrap());
    let old = s.catalog.photo(copy).unwrap().clone();
    let filter = |word: &str| Filter { text: word.into(), ..Default::default() };
    assert_eq!(s.catalog.count(&filter("inkwash")), 1);
    for p in [json!({"id":master,"name":"original"}), json!({"id":copy,"name":"   "}), json!({"id":"bad","name":"bad"})] {
        assert!(s.execute("photo.renameCopy", &p).is_err());
    }
    s.execute("photo.renameCopy", &json!({"id":copy,"name":"  蓝调  "})).unwrap();
    assert_eq!(s.catalog.count(&filter("inkwash")), 0);
    assert_eq!(s.catalog.count(&filter("蓝调")), 1);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.catalog.photo(copy), Some(&old));
    s.execute("edit.redo", &json!({})).unwrap();
    drop(s);
    let s = open(&dir);
    let after = s.catalog.photo(copy).unwrap();
    assert_eq!(after.copy_name.as_deref(), Some("蓝调"));
    assert_eq!(after.source, old.source);
    assert_eq!(after.file_name, old.file_name);
    assert_eq!(after.develop, old.develop);
    drop(s);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn stack_review_respects_album_boundaries_while_looking_inside_a_collapsed_stack() {
    let mut s = Session::with_demo();
    let ids = s.visible_cloned();
    let group = &ids[..3];
    let album = s.execute("album.create", &json!({"name":"Stack scope","addSelected":false})).unwrap()["id"].clone();
    s.execute("album.addPhotos", &json!({"id":album,"ids":[group[0],group[2]]})).unwrap();
    s.execute("stack.group", &json!({"ids":group,"top":group[0],"collapsed":true})).unwrap();
    s.execute("library.source", &json!({"kind":"album","id":album})).unwrap();
    assert_eq!(s.visible(), &[group[0]]);
    let info = s.execute("stack.review", &json!({"id":group[0]})).unwrap();
    assert_eq!(info["members"], json!([group[0], group[2]]));
    assert_eq!(s.visible(), &[group[0]]);
    assert!(s.execute("stack.review", &json!({"id":group[0],"direction":"next"})).is_err());
}

#[test]
fn review_rejected_includes_hidden_members_but_never_another_album_and_undo_restores_the_stack() {
    let mut s = Session::with_demo();
    let ids = s.visible_cloned();
    let (keep, hidden, other, visible) = (ids[0], ids[1], ids[2], ids[3]);
    let album = s.execute("album.create", &json!({"name":"Check","addSelected":false})).unwrap()["id"].clone();
    s.execute("album.addPhotos", &json!({"id":album,"ids":[keep,hidden,visible]})).unwrap();
    s.execute("stack.group", &json!({"ids":[keep,hidden,other],"top":keep,"collapsed":true})).unwrap();
    s.execute("photo.flag", &json!({"ids":[keep],"flag":"pick"})).unwrap();
    s.execute("photo.flag", &json!({"ids":[hidden,other,visible],"flag":"reject"})).unwrap();
    s.execute("library.source", &json!({"kind":"album","id":album})).unwrap();
    let review = s.execute("library.reviewRejected", &json!({})).unwrap();
    assert_eq!(review["hidden"], 1);
    assert_eq!(review["count"], 2);
    assert!(s.execute("library.removeRejected", &review).is_err());
    let mut args = json!({"token":review["token"],"ids":review["ids"],"confirm":true});
    s.execute("photo.flag", &json!({"ids":[hidden],"flag":"pick"})).unwrap();
    assert!(s.execute("library.removeRejected", &args).is_err());
    assert!(!s.catalog.photo(visible).unwrap().deleted);
    s.execute("photo.flag", &json!({"ids":[hidden],"flag":"reject"})).unwrap();
    let reviewed = s.execute("library.reviewRejected", &json!({})).unwrap();
    args["token"] = reviewed["token"].clone();
    args["ids"] = reviewed["ids"].clone();
    let changed = s.execute("library.removeRejected", &args).unwrap();
    assert_eq!(changed["changed"], 2);
    assert!(s.catalog.photo(visible).unwrap().deleted && s.catalog.photo(hidden).unwrap().deleted);
    assert!(!s.catalog.photo(keep).unwrap().deleted && !s.catalog.photo(other).unwrap().deleted);
    assert!(s.catalog.stack_of(hidden).is_none());
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.catalog.stack_of(hidden).unwrap().collapsed);
    assert!(!s.catalog.photo(visible).unwrap().deleted && !s.catalog.photo(hidden).unwrap().deleted);
}
