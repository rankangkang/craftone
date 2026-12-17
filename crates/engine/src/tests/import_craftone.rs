use lightcraft_catalog::PhotoId;
use serde_json::json;

use super::import_move::write_png;
use crate::Session;
use crate::tests_xmp::temp_dir;

#[test]
fn library_sort_file_modified_follows_reload_without_an_edit() {
    let src = temp_dir("original-modification");
    let file = src.join("one.png");
    write_png(&file, 54);
    let mut s = Session::new().with_fs();
    let r = s.execute("library.import", &json!({"paths":[file]})).unwrap();
    let id = PhotoId(r["imported"][0].as_u64().unwrap());
    let previous = s.catalog.photo(id).unwrap().clone();
    assert!(previous.file_modified.is_some());
    let copy = s.execute("photo.virtualCopy", &json!({"ids":[id]})).unwrap();
    let copy = PhotoId(copy["ids"][0].as_u64().unwrap());
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    std::fs::File::options().write(true).open(&file).unwrap().set_modified(t).unwrap();
    s.execute("photo.reload", &json!({"ids":[id]})).unwrap();
    let after = s.catalog.photo(id).unwrap();
    assert!(after.file_modified.is_some() && after.file_modified != previous.file_modified);
    assert_eq!(after.file_modified, s.catalog.photo(copy).unwrap().file_modified);
    assert_eq!(previous.edited, after.edited);
    let _ = std::fs::remove_dir_all(&src);
}
