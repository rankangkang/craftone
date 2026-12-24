use serde_json::json;

use crate::Session;
use crate::export::{Conflict, Destination, DestinationCheck, ExportOptions, Placement, export_batch, variants::MultiBatch, write_file_new};
use crate::tests_xmp::temp_dir;

#[test]
fn export_variants_validate_every_output_and_read_back_different_sizes_spaces_and_formats() {
    let mut s = Session::with_demo();
    let ids = s.visible_cloned();
    let root = temp_dir("multi-output");
    let small = json!({"subfolder":"Web","format":"jpeg","longEdge":72,"colorSpace":"srgb"});
    let large = json!({"subfolder":"Print","format":"png","longEdge":144,"colorSpace":"displayP3"});
    for bad in [
        json!({"subfolder":"web"}),
        json!({"subfolder":"../escape"}),
        json!({"subfolder":"Test","format":"invalid"}),
        json!({"subfolder":"Test","colour":"typo"}),
    ] {
        assert!(MultiBatch::prepare(&mut s, &json!({"ids":[ids[0]],"dir":root,"variants":[small,bad]})).is_err());
    }
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    let p = json!({"dir":root,"ids":[ids[1],ids[0]],"variants":[small,large]});
    let plan = MultiBatch::prepare(&mut s, &p).unwrap();
    let result = plan.run(&mut write_file_new, &mut |_, _, _| true).unwrap();
    assert_eq!(result["written"], 4, "{result}");
    let files = result["files"].as_array().unwrap();
    let mut profiles = Vec::new();
    for (i, item) in files.iter().enumerate() {
        let path = std::path::Path::new(item["path"].as_str().unwrap());
        let bytes = std::fs::read(path).unwrap();
        let header = lightcraft_codecs::read_header(&bytes).unwrap();
        let (folder, format, edge) =
            if i < 2 { ("Web", lightcraft_codecs::Format::Jpeg, 72) } else { ("Print", lightcraft_codecs::Format::Png, 144) };
        assert!(path.starts_with(root.join(folder)));
        assert_eq!(item["photo"], json!(ids[1 - i % 2]));
        assert_eq!(header.format, format);
        assert_eq!(header.width.max(header.height), edge);
        profiles.push(lightcraft_codecs::decode(&bytes, Default::default()).unwrap().icc);
    }
    assert_ne!(profiles[0], profiles[2]);
    let plan = MultiBatch::prepare(&mut s, &p).unwrap();
    let result = plan.run(&mut write_file_new, &mut |n, _, _| n < 2).unwrap();
    assert_eq!(result["cancelled"], true);
    assert_eq!(result["written"], 2);
    assert_eq!(std::fs::read_dir(root.join("Print")).unwrap().count(), 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn export_variants_saved_sets_survive_reopen_and_keep_the_new_target_independent() {
    let root = temp_dir("output-sets");
    let mut s = Session::new();
    s.open_library(&root, true).unwrap();
    let args = json!({"name":"Print and screen","variants":[{"subfolder":"Print","format":"tiff","longEdge":96},{"subfolder":"Small","format":"jpeg","longEdge":44}]});
    s.execute("export.saveSet", &args).unwrap();
    assert!(s.execute("export.saveSet", &args).is_err());
    let mut broken = args.clone();
    broken["replace"] = json!(true);
    broken["variants"][0]["subfolder"] = json!("../outside");
    assert!(s.execute("export.saveSet", &broken).is_err());
    drop(s);
    let mut s = Session::new();
    s.open_library(&root, false).unwrap();
    let sets = s.execute("export.sets", &json!({})).unwrap();
    assert_eq!(sets[0]["variants"][1]["longEdge"], 44);
    let output = root.join("Separate");
    let id = s.active().unwrap();
    let plan = MultiBatch::prepare(&mut s, &json!({"dir":output,"variantSet":"print and screen","id":id})).unwrap();
    let r = plan.run(&mut write_file_new, &mut |_, _, _| true).unwrap();
    assert_eq!(r["written"], 2);
    assert!(r["files"].as_array().unwrap().iter().all(|e| std::path::Path::new(e["path"].as_str().unwrap()).starts_with(&output)));
    s.execute("export.deleteSet", &json!({"name":"Print and screen"})).unwrap();
    assert!(s.export_sets.is_empty());
    drop(s);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn export_history_survives_restart_verifies_contents_and_recovers_only_missing_work() {
    let root = temp_dir("resume-outputs");
    let library = root.join("library");
    let out = root.join("delivery");
    let mut s = Session::new();
    s.open_library(&library, true).unwrap();
    let ids = s.visible_cloned()[..2].to_vec();
    let plan = MultiBatch::prepare(
        &mut s,
        &json!({"ids":ids,"dir":out,"variants":[{"subfolder":"One","format":"jpeg","longEdge":72},{"subfolder":"Two","format":"png","longEdge":80}]}),
    )
    .unwrap();
    let partial = plan.run(&mut write_file_new, &mut |i, _, _| i < 2).unwrap();
    assert_eq!(partial["cancelled"], true);
    let job = partial["job"].clone();
    let changed = std::path::Path::new(partial["files"][1]["path"].as_str().unwrap());
    let mut data = std::fs::read(changed).unwrap();
    data.rotate_left(1);
    std::fs::write(changed, &data).unwrap();
    s.close_library().unwrap();
    drop(s);
    let mut s = Session::new();
    s.open_library(&library, false).unwrap();
    let list = s.execute("export.history", &json!({})).unwrap();
    assert_eq!(list["jobs"][0]["id"], job);
    assert_eq!(list["jobs"][0]["last"]["cancelled"], true);
    assert_eq!(list["jobs"][0]["last"]["written"], 2);
    assert!(MultiBatch::prepare(&mut s, &json!({"dir":root,"resume":job})).is_err());
    let resume = json!({"dir":out,"resume":job});
    let result = MultiBatch::prepare(&mut s, &resume).unwrap().run(&mut write_file_new, &mut |_, _, _| true).unwrap();
    assert_eq!(result["verified"], 1, "{result}");
    assert_eq!(result["written"], 3);
    assert_eq!(std::fs::read(changed).unwrap(), data);
    let valid = MultiBatch::prepare(&mut s, &resume).unwrap().run(&mut |_, _| panic!("already delivered"), &mut |_, _, _| true).unwrap();
    assert_eq!(valid["verified"], 4);
    let list = s.execute("export.history", &json!({})).unwrap();
    assert_eq!(list["jobs"][0]["last"]["verified"], valid["verified"]);
    assert_eq!(list["jobs"][0]["last"]["cancelled"], false);
    assert_eq!(valid["written"], 0);
    s.execute("library.select", &json!({"ids":[ids[0]]})).unwrap();
    s.execute("develop.set", &json!({"control":"light.exposure","value":1.7})).unwrap();
    assert!(MultiBatch::prepare(&mut s, &resume).is_err());
    drop(s);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn export_history_covers_an_ordinary_rendered_batch_and_a_failed_writer() {
    let root = temp_dir("resume-single");
    let mut s = Session::new();
    s.open_library(root.join("library"), true).unwrap();
    let id = s.active().unwrap();
    let options = ExportOptions { resize: Some(crate::export::Resize::long_edge(72)), ..Default::default() };
    let to = Destination { dir: root.join("out").to_string_lossy().into_owned(), exact: None };
    let failed = export_batch(&mut s, &[id], &options, &to, &mut |_, _| Err("disk full".into()), crate::export::Disk::with_exists(&|_| false));
    assert!(failed.is_err());
    let jobs = s.execute("export.history", &json!({})).unwrap();
    let retry = json!({"dir":to.dir,"resume":jobs["jobs"][0]["id"]});
    let result = MultiBatch::prepare(&mut s, &retry).unwrap().run(&mut write_file_new, &mut |_, _, _| true).unwrap();
    assert_eq!(result["written"], 1);
    assert!(std::path::Path::new(result["files"][0]["path"].as_str().unwrap()).is_file());
    drop(s);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn destination_check_predicts_conflicts_without_writing() {
    let dir = std::env::temp_dir().join(format!("lc-file-check-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut session = Session::with_demo();
    let ids = session.visible_cloned();
    session.execute("library.select", &json!({"ids":[ids[0],ids[1]]})).unwrap();
    let opts = ExportOptions::default();
    let path = dir.join(opts.file_name_for(session.catalog.photo(ids[0]).unwrap(), 1));
    std::fs::write(&path, b"existing").unwrap();
    for (conflict, want) in [(Conflict::Unique, Placement::Renumber), (Conflict::Overwrite, Placement::Replace), (Conflict::Skip, Placement::Skip)] {
        let check = DestinationCheck::new(&mut session, ExportOptions { conflict, ..opts.clone() }, dir.to_str().unwrap().into());
        let results = check.check();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].action, want);
        assert_eq!(results[1].action, Placement::Write);
        assert_eq!(std::fs::read(&path).unwrap(), b"existing");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn preflight_keeps_the_actual_source_name_when_a_template_replaces_it() {
    let mut session = Session::with_demo();
    let id = session.active().unwrap();
    session.execute("library.select", &json!({"ids":[id]})).unwrap();
    let source = session.catalog.photo(id).unwrap().file_name.clone();
    let opts = ExportOptions { naming: "print-{seq}".to_string(), ..ExportOptions::default() };
    let expected = opts.file_name_for(session.catalog.photo(id).unwrap(), 1);
    let files = DestinationCheck::new(&mut session, opts, std::env::temp_dir().to_string_lossy().into_owned()).check();
    assert_eq!(files[0].source_name, source);
    assert_ne!(files[0].source_name, expected);
    assert!(std::path::Path::new(&files[0].path).ends_with(&expected));
}
