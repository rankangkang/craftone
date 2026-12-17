//! Synthetic wire data, not catalog.to_snapshot() with a different version number.
//! Fields are from the stock 4ddea79fa and workspace 8d2a58698 format tables.
//! Deliberately omit defaultable fields so new writers cannot update these cases
//! automatically. All paths are inert strings in a MemStore.
use super::{LOG, Refusing, SNAPSHOT, assert_refused_untouched, legacy_parts, snap_at, snapshot_version};
use crate::{Catalog, Journal, MemStore, Op, PhotoId, journal};
use lightcraft_develop::LensSource;
use serde_json::{Value, json};

// This literal must remain readable when the next writer gets a different stamp.
const FIRST_SPLIT: u32 = 1_017_001;

fn base() -> Value {
    json!({
        "photos":{
            "1":{"id":1,"source":{"type":"file","path":"scene.dng"},"file_name":"scene.dng","kind":"raw","format":"DNG",
                "width":120,"height":80,"imported":"2026-01-01","develop":{"light":{"exposure":0.5}}},
            "2":{"id":2,"source":{"type":"file","path":"scene.jpg"},"file_name":"scene.jpg","kind":"image","format":"JPEG",
                "width":120,"height":80,"imported":"2026-01-01","develop":{}},
            "3":{"id":3,"source":{"type":"file","path":"scene.dng"},"file_name":"scene.dng","kind":"raw","format":"DNG",
                "width":120,"height":80,"imported":"2026-01-01","copy_of":1,"copy_name":"First copy","develop":{}}
        },
        "albums":{},"next_photo":4,"next_album":1
    })
}

fn store(version: u32, catalog: Value, op: Value) -> MemStore {
    let m = MemStore::new();
    let snap = format!(r#"{{"format":"lightcraft-catalog","version":{version},"seq":3,"catalog":{catalog}}}"#);
    let body = op.to_string();
    let crc = crc32fast::hash(body.as_bytes());
    let log = format!(r#"{{"seq":4,"crc":{crc},"op":{body}}}"#);
    m.set(SNAPSHOT, format!("{snap}\n").into_bytes());
    m.set(LOG, format!("{log}\n").into_bytes());
    m
}

fn load_and_reopen(m: &MemStore, version: u32, check: impl Fn(&Catalog)) {
    let snap = m.get(SNAPSHOT).unwrap();
    let log = m.get(LOG).unwrap();
    let (mut j, c, r) = Journal::open(Box::new(m.clone())).unwrap();
    assert_eq!(r.replayed, 1);
    assert_eq!(r.upgraded_from, (version != journal::VERSION).then_some(version));
    if version != journal::VERSION {
        assert_eq!(m.get(&format!("{SNAPSHOT}.v{version}-4")), Some(snap));
        assert_eq!(m.get(&format!("{LOG}.v{version}-4")), Some(log));
    } else {
        assert!(r.kept.is_empty());
    }
    check(&c);
    j.snapshot(&c).unwrap();
    drop(j);
    assert_eq!(snapshot_version(m), u64::from(journal::VERSION));
    let (j, reopened, report) = Journal::open(Box::new(m.clone())).unwrap();
    assert_eq!(report.upgraded_from, None);
    assert_eq!(report.replayed, 0);
    assert_eq!(j.seq(), 4);
    check(&reopened);
    assert_eq!(c.to_snapshot(), reopened.to_snapshot());
}

fn stock_fields(c: &mut Value, version: u32) {
    let raw = &mut c["photos"]["1"];
    raw["develop"]["enhance"] = json!({"denoise":30.0,"denoise_model":{"id":"synthetic","version":"2"}});
    if version >= 16 {
        raw["lens_checked"] = json!("lens-db");
    }
    if version >= 17 {
        raw["embedded_lens"] = json!({"source":"chosen"});
    }
}

fn workspace_fields(c: &mut Value, version: u32) {
    c["original_pairs"] = json!({"1":2,"2":1});
    let raw = &mut c["photos"]["1"];
    raw["develop"]["masks"] = json!([{"id":1,"name":"Sky","on_photo":true,"sync":{"key":7,"received":[8,9]},
        "components":[{"shape":{"kind":"linear","start":{"x":0.1,"y":0.2},"end":{"x":0.8,"y":0.9}}}],
        "adjust":{"sharpen_radius":1.8,"nr_color":18.0}}]);
    if version >= 16 {
        raw["meta"] = json!({"camera_style":"synthetic-style"});
    }
    if version >= 17 {
        raw["file_modified"] = json!("2026-01-02");
    }
    if version >= 19 {
        raw["earlier_edits"] = json!([{"label":"Earlier","settings":{"light":{"exposure":-0.75}}}]);
    }
    if version >= 20 {
        c["photos"]["4"] = json!({"id":4,"source":{"type":"file","path":"stack.dng"},"file_name":"stack.dng","kind":"raw",
            "format":"DNG","width":120,"height":80,"imported":"2026-01-02","develop":{},
            "merge_project":{"version":1,"command":"merge.stack","sources":[[1,null],[2,null]],"params":{"mode":"mean"}}});
        c["next_photo"] = json!(5);
    }
}

fn check_workspace(c: &Catalog, version: u32) {
    let p = c.photo(PhotoId(1)).unwrap();
    assert_eq!(c.paired_original(p.id), Some(PhotoId(2)));
    assert_eq!(c.paired_original(PhotoId(2)), Some(p.id));
    assert_eq!(p.develop.masks[0].sync.unwrap().received, Some([8, 9]));
    assert_eq!(p.develop.masks[0].adjust.sharpen_radius, 1.8);
    assert_eq!(p.develop.masks[0].adjust.nr_color, 18.);
    if version >= 16 {
        assert_eq!(p.meta.camera_style.as_deref(), Some("synthetic-style"));
    }
    if version >= 17 {
        assert_eq!(p.file_modified.as_deref(), Some("2026-01-02"));
    }
    if version >= 18 {
        let copy = c.photo(PhotoId(3)).unwrap();
        assert_eq!(copy.copy_name.as_deref(), Some("Renamed"));
        assert_eq!(copy.source, p.source);
    }
    if version >= 19 {
        assert_eq!(p.earlier_edits[0].settings.light.exposure, -0.75);
    }
    if version >= 20 {
        let project = c.photo(PhotoId(4)).unwrap().merge_project.as_ref().unwrap();
        assert_eq!(project.sources, [(PhotoId(1), None), (PhotoId(2), None)]);
        assert_eq!(project.params["mode"], "mean");
    }
}

#[test]
fn identical_stamps_have_distinct_stock_and_workspace_payloads() {
    for version in 15..=19 {
        let mut data = base();
        stock_fields(&mut data, version);
        let m = store(version, data, json!({"op":"setRating","id":1,"rating":3}));
        load_and_reopen(&m, version, |c| {
            let p = c.photo(PhotoId(1)).unwrap();
            assert_eq!(p.rating, 3);
            assert_eq!(p.develop.enhance.denoise_model.as_ref().unwrap().id, "synthetic");
            assert_eq!(p.lens_checked == "lens-db", version >= 16);
            assert_eq!(p.embedded_lens.as_ref().map(|l| l.source), (version >= 17).then_some(LensSource::Chosen));
            assert_eq!(c.paired_original(p.id), None);
        });
    }
    for version in [15, 16, 17, 18, 19, FIRST_SPLIT] {
        let mut data = base();
        workspace_fields(&mut data, version);
        let op = if version >= 18 { json!({"op":"setCopyName","id":3,"name":"Renamed"}) } else { json!({"op":"setRating","id":1,"rating":4}) };
        let m = store(version, data, op);
        load_and_reopen(&m, version, |c| {
            check_workspace(c, version);
            assert!(c.photo(PhotoId(1)).unwrap().develop.enhance.denoise_model.is_none());
            if version < 18 {
                assert_eq!(c.photo(PhotoId(1)).unwrap().rating, 4);
            }
        });
    }
}

#[test]
fn first_split_snapshot_and_protected_batch_keep_both_families_of_edits() {
    let mut data = base();
    workspace_fields(&mut data, 20);
    stock_fields(&mut data, 17);
    let op = json!({"op":"workspaceV1","change":{"op":"batch","ops":[
        {"op":"setCopyName","id":3,"name":"Renamed"},
        {"op":"setLensChecked","id":2,"checked":"new-db"}
    ]}});
    let m = store(FIRST_SPLIT, data, op);
    load_and_reopen(&m, FIRST_SPLIT, |c| {
        check_workspace(c, 20);
        let p = c.photo(PhotoId(1)).unwrap();
        assert_eq!(p.embedded_lens.as_ref().unwrap().source, LensSource::Chosen);
        assert_eq!(p.develop.enhance.denoise_model.as_ref().unwrap().id, "synthetic");
        assert_eq!(c.photo(PhotoId(2)).unwrap().lens_checked, "new-db");
    });
}

#[test]
fn unknown_operation_in_a_valid_batch_is_never_partly_applied_or_compacted() {
    for v in [17, 18, 19, journal::VERSION, FIRST_SPLIT] {
        let m = store(v, base(), json!({"op":"batch","ops":[{"op":"setRating","id":1,"rating":5},{"op":"futureEdit"}]}));
        assert_refused_untouched(&m);
    }
}

#[test]
fn a_deferred_upgrade_protects_even_a_nested_edit_and_recovers_after_write_failure() {
    let m = store(17, base(), json!({"op":"setRating","id":1,"rating":2}));
    let snap = m.get(SNAPSHOT).unwrap();
    let (mut j, c, r) = Journal::open(Box::new(Refusing { files: m.clone(), refuse: |name| name == SNAPSHOT })).unwrap();
    assert!(r.upgraded_from.is_none());
    let id = PhotoId(1);
    let mut meta = c.photo(id).unwrap().meta.clone();
    meta.camera_style = Some("workspace".into());
    let edit = Op::Batch { ops: vec![Op::Batch { ops: vec![Op::SetMeta { id, meta: Box::new(meta) }] }] };
    j.append(std::slice::from_ref(&edit)).unwrap();
    drop(j);
    assert_eq!(m.get(SNAPSHOT), Some(snap));
    let bytes = m.get(LOG).unwrap();
    let line = std::str::from_utf8(&bytes).unwrap().lines().last().unwrap();
    let wire: Value = serde_json::from_str(line).unwrap();
    assert_eq!(wire["op"]["op"], "workspaceV2");
    assert_eq!(journal::decode_record(line), Some((5, edit)));
    let (_, c, r) = Journal::open(Box::new(m.clone())).unwrap();
    assert_eq!(r.upgraded_from, Some(17));
    assert_eq!(m.get("catalog.log.v17-5"), Some(bytes));
    assert_eq!(c.photo(id).unwrap().meta.camera_style.as_deref(), Some("workspace"));
    let (_, reopened, _) = Journal::open(Box::new(m)).unwrap();
    assert_eq!(c.to_snapshot(), reopened.to_snapshot());
}

#[test]
fn workspace_stamp_separates_stock_and_custom_snapshots() {
    let (base, _, _) = legacy_parts();
    for old in [14, 15, 16, 17, 18, 19, FIRST_SPLIT] {
        let m = MemStore::new();
        m.set(SNAPSHOT, snap_at(old, &base, ""));
        let (_, _, report) = Journal::open(Box::new(m.clone())).unwrap();
        assert_eq!(report.upgraded_from, Some(old));
        assert_eq!(snapshot_version(&m), u64::from(journal::VERSION));
        let (_, _, reopened) = Journal::open(Box::new(m.clone())).unwrap();
        assert_eq!(reopened.upgraded_from, None);
    }
    for unknown in [20, 21, journal::VERSION - 1, journal::VERSION + 1] {
        let m = MemStore::new();
        m.set(SNAPSHOT, snap_at(unknown, &base, ""));
        assert_refused_untouched(&m);
    }
}

#[test]
fn deferred_upgrade_protects_workspace_edits_without_a_denoiser_pin() {
    let (base, _, _) = legacy_parts();
    let m = MemStore::new();
    m.set(SNAPSHOT, snap_at(17, &base, ""));
    let (mut journal, _, report) = Journal::open(Box::new(Refusing { files: m.clone(), refuse: |name| name == SNAPSHOT })).unwrap();
    assert_eq!(report.upgraded_from, None);
    let change = Op::SetEarlierEdits { id: base.photos().next().unwrap().id, steps: vec![] };
    journal.append(std::slice::from_ref(&change)).unwrap();
    let log = String::from_utf8(m.get(LOG).unwrap()).unwrap();
    let line = log.lines().last().unwrap();
    assert_eq!(journal::decode_record(line), Some((journal.seq(), change)));
    let old_reader: serde_json::Value = serde_json::from_str(line).unwrap();
    assert!(serde_json::from_value::<Op>(old_reader["op"].clone()).is_err());
    assert_eq!(old_reader["op"]["op"], "workspaceV2");
}

#[test]
fn deferred_upgrade_from_first_split_uses_tag_unknown_to_1017001() {
    let (base, _, _) = legacy_parts();
    let m = MemStore::new();
    m.set(SNAPSHOT, snap_at(FIRST_SPLIT, &base, ""));
    let (mut journal, _, report) = Journal::open(Box::new(Refusing { files: m.clone(), refuse: |name| name == SNAPSHOT })).unwrap();
    assert_eq!(report.upgraded_from, None);
    let id = base.photos().next().unwrap().id;
    let mut settings = lightcraft_develop::DevelopSettings::default();
    settings.negative.measure_border = 0.12;
    let change = Op::SetDevelop { id, settings: std::sync::Arc::new(settings), label: "Border".into(), edited: None };
    journal.append(std::slice::from_ref(&change)).unwrap();
    let log = String::from_utf8(m.get(LOG).unwrap()).unwrap();
    let line = log.lines().last().unwrap();
    assert_eq!(journal::decode_record(line), Some((journal.seq(), change)));
    let raw: serde_json::Value = serde_json::from_str(line).unwrap();
    // 1_017_001 knows `workspaceV1` and would silently drop v19's `measure_border`.
    assert_eq!(raw["op"]["op"], "workspaceV2");
    // Legacy `workspaceV1` records written by 1_017_001 remain readable.
    let v1_body = serde_json::json!({"op":"workspaceV1","change":{"op":"setEarlierEdits","id":id,"steps":[]}}).to_string();
    let v1_line = format!("{{\"seq\":99,\"crc\":{},\"op\":{v1_body}}}", crc32fast::hash(v1_body.as_bytes()));
    assert_eq!(journal::decode_record(&v1_line), Some((99, Op::SetEarlierEdits { id, steps: vec![] })));
}
