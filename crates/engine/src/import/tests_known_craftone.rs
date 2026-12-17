use super::*;

#[test]
fn original_pairs_span_import_batches_and_undo_with_the_second_file() {
    use super::job::{PreparedItem, ReadyFile};
    let mut s = Session::new();
    let mut add = |name: &str, kind: MediaKind, format: &str| {
        let ready = ReadyFile {
            backup: None,
            path: name.into(),
            stored: name.into(),
            info: ProbeInfo { format: format.into(), kind, width: 8, height: 6, ..Default::default() },
            sidecar: None,
            placed: None,
        };
        let prepared = Prepared {
            scanned: 1,
            cut_short: false,
            skipped: Default::default(),
            merge_project: None,
            items: vec![PreparedItem::Ready(Box::new(ready))],
        };
        commit_prepared(&mut s, &ImportOptions::default(), "2026-01-01", prepared).unwrap()
    };
    let raw = add("album/a.dng", MediaKind::Raw, "DNG").imported[0];
    let imported = add("album/a.jpg", MediaKind::Image, "JPEG");
    let jpeg = imported.imported[0];
    assert_eq!(imported.paired, [(raw, jpeg)]);
    s.execute("edit.undo", &serde_json::json!({})).unwrap();
    assert!(s.catalog.photo(PhotoId(raw)).is_some() && s.catalog.photo(PhotoId(jpeg)).is_none());
    assert!(s.catalog.paired_original(PhotoId(raw)).is_none());
    s.execute("edit.redo", &serde_json::json!({})).unwrap();
    assert_eq!(s.catalog.paired_original(PhotoId(raw)), Some(PhotoId(jpeg)));
    assert!(s.catalog.stack_of(PhotoId(jpeg)).is_none());
}
