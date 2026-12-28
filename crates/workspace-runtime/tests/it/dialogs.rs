//! Core dialog models: export options/payloads, slideshow export, rename plans, and culling.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use lightcraft_engine::cmd::keywords::KeywordSet;
use lightcraft_engine::segment::DownloadStatus;
use lightcraft_engine::{
    Session,
    catalog::{Op, PhotoId},
    export as engine_export,
    import::{ImportCandidate, ImportUprightMode, ImportWarning, ImportWarningCode},
    rename::RenamePlan,
    slideshow_export as engine_slideshow,
};
use lightcraft_workspace_api::dialogs::{
    credits as credits_api,
    cull::{self as cull_api, CullSettings},
    export as api, faces as faces_api, import as import_api, keymap as keymap_api, keyword_set as keyword_api,
    lightroom_destination as lightroom_api, merge as merge_api, rename as rename_api, rules_editor as rules_api, sam_model as sam_api,
    slideshow_export as slideshow_api, updates as updates_api,
};
use lightcraft_workspace_api::files::ImportDraft;
use lightcraft_workspace_runtime::{
    delivery::ExportRows,
    dialogs::{
        credits as credits_runtime, cull, export, faces as faces_runtime, import as import_runtime, keymap as keymap_runtime,
        keyword_set as keyword_runtime, lightroom_destination as lightroom_runtime, merge as merge_runtime, rename, rules_editor as rules_runtime,
        sam_model as sam_runtime, slideshow_export, updates as updates_runtime,
    },
    intake::AlbumChoices,
    saved::PresetCache,
};
use serde_json::{Value, json};

fn all_export_options() -> api::ExportOptions {
    api::ExportOptions {
        format: api::ExportFormat::Tiff,
        quality: 77,
        resize: Some(api::Resize::long_edge(1600)),
        ppi: 300,
        limit_kb: Some(250),
        sharpen: api::SharpenFor::Glossy,
        sharpen_amount: api::SharpenAmount::High,
        naming: "Trip-{seq}".into(),
        start_number: 5,
        destination_mode: api::DestinationMode::SameAsOriginal,
        subfolder: "{date}".into(),
        conflict: api::Conflict::Overwrite,
        tiff_compression: api::TiffCompression::Lzw,
        png_compression: api::PngCompression::Best,
        dng_compression: api::DngCompression::Deflate,
        metadata: api::MetadataPolicy::AllExceptCamera,
        remove_location: true,
        rights: Some(api::RightsOverride {
            creator: Some("Ada".into()),
            copyright: Some("Studio".into()),
            copyright_status: Some(api::CopyrightStatus::Copyrighted),
            usage_terms: Some("Web".into()),
            copyright_url: Some("https://example.invalid/rights".into()),
        }),
        watermark: Some(api::Watermark {
            text: "{caption} {copyright}".into(),
            photo_tags: true,
            vertical: true,
            size: 0.05,
            opacity: 0.4,
            anchor: api::WatermarkAnchor::TopLeft,
            inset_x: 0.03,
            inset_y: 0.04,
            rotation: 90,
            color: [10, 20, 30],
            shadow: false,
            image: "logo.png".into(),
            image_width: 0.25,
        }),
        color_space: api::OutputSpace::DisplayP3,
        bit_depth: Some(32),
        hdr: true,
        jxl_lossless: true,
        jxl_effort: api::JxlEffort::Fast,
        jxl_progressive: true,
        add_to_photos: false,
        photos_album: "Trips".into(),
        hdr_transfer: api::HdrCurve::Hlg,
        preserve_alpha: true,
        jpeg_matte: api::MatteColor::Black,
    }
}

#[test]
fn export_options_roundtrip_validate_and_carry_watermark_rights_in_params() {
    let options = all_export_options();
    let engine = export::options_to_engine(&options);
    assert_eq!(export::options_from_engine(&engine), options, "every option crosses the API boundary unchanged");
    for (anchor, _) in api::WM_POSITIONS {
        let mut varied = options.clone();
        varied.watermark.as_mut().unwrap().anchor = anchor;
        let restored = export::options_from_engine(&export::options_to_engine(&varied));
        assert_eq!(restored.watermark.unwrap().anchor, anchor);
    }

    let valid = api::ExportOptions {
        format: api::ExportFormat::Png,
        metadata: api::MetadataPolicy::None,
        rights: Some(api::RightsOverride { copyright: Some("Studio".into()), ..Default::default() }),
        watermark: Some(api::Watermark { text: "{copyright}".into(), photo_tags: true, ..Default::default() }),
        ..Default::default()
    };
    assert!(export::validate_options(&valid).is_ok());
    let mut invalid = valid.clone();
    invalid.quality = 0;
    assert!(export::validate_options(&invalid).unwrap_err().contains("quality"));
    let mut invalid = valid.clone();
    invalid.bit_depth = Some(10);
    assert!(export::validate_options(&invalid).unwrap_err().contains("bitDepth"));

    let draft = api::ExportDraft { options: valid, full_size: false, resize: api::Resize::long_edge(1600), limit_kb: 250, ..Default::default() };
    let params = export::draft_params(&draft);
    assert_eq!(params["rights"], json!({"copyright": "Studio"}), "metadata off keeps only rights drawn in the watermark");
    let parsed = engine_export::ExportOptions::from_params(&params).unwrap();
    assert_eq!(parsed.resize, Some(engine_export::Resize::long_edge(1600)));
    assert_eq!(parsed.limit_kb, Some(250));

    let full = api::ExportDraft { full_size: true, limit_kb: 0, ..draft };
    let parsed = engine_export::ExportOptions::from_params(&export::draft_params(&full)).unwrap();
    assert!(parsed.resize.is_none() && parsed.limit_kb.is_none(), "full size and an unlimited file size omit resize/limit params");
}

#[test]
fn tiff_lzw_notes_use_the_runtime_truth_at_each_depth_and_preset_shape() {
    let tiff = engine_export::ExportOptions {
        format: engine_export::ExportFormat::Tiff,
        tiff_compression: engine_export::TiffCompression::Lzw,
        ..Default::default()
    };
    assert_eq!(export::tiff_lzw_note(&tiff), Some(api::TIFF_LZW_NOTE_16));
    assert_eq!(export::tiff_lzw_note(&engine_export::ExportOptions { bit_depth: Some(8), ..tiff.clone() }), Some(api::TIFF_LZW_NOTE));
    for other in [engine_export::TiffCompression::None, engine_export::TiffCompression::Deflate] {
        let no_note = engine_export::ExportOptions { tiff_compression: other, ..tiff.clone() };
        assert_eq!(export::tiff_lzw_note(&no_note), None);
    }
    let jpeg = api::ExportOptions { format: api::ExportFormat::Jpeg, tiff_compression: api::TiffCompression::Lzw, ..Default::default() };
    assert_eq!(api::tiff_lzw_note(&jpeg), None, "compression only matters for TIFF");
    assert_eq!(export::preset_lzw_note(&json!({"format": "tiff", "tiffCompression": "lzw"})), Some(api::TIFF_LZW_NOTE_16));
    assert_eq!(export::preset_lzw_note(&json!({"format": "tiff", "tiffCompression": "lzw", "bitDepth": 8})), Some(api::TIFF_LZW_NOTE));
    assert_eq!(export::preset_lzw_note(&json!({"format": "tiff", "tiffCompression": "zip"})), None);
}

#[test]
fn export_variants_roundtrip_validate_and_build_output_set_commands() {
    let defaults = api::Variant::defaults();
    assert!(export::validate_variants(&defaults).is_ok());
    let engine_variant = export::variant_to_engine(&defaults[0]);
    assert_eq!(export::variant_from_engine(&engine_variant), defaults[0]);
    let engine_set = engine_export::variants::VariantSet { name: "Web".into(), variants: defaults.iter().map(export::variant_to_engine).collect() };
    assert_eq!(export::variant_set_from_engine(&engine_set), api::VariantSet { name: "Web".into(), variants: defaults.clone() });

    let saved = export::save_set_params("Web", &defaults, true);
    assert_eq!((saved["name"].as_str(), saved["replace"].as_bool()), (Some("Web"), Some(true)));
    assert_eq!((saved["variants"][0]["subfolder"].as_str(), saved["variants"][0]["format"].as_str()), (Some("Small"), Some("jpeg")));
    assert_eq!(export::delete_set_params("Web"), json!({"name": "Web"}));

    assert_eq!(export::validate_variants(&[]).unwrap_err(), "Add at least one output");
    let duplicate =
        vec![api::Variant { subfolder: "Same".into(), ..Default::default() }, api::Variant { subfolder: "same".into(), ..Default::default() }];
    assert_eq!(export::validate_variants(&duplicate).unwrap_err(), "Each output needs a different subfolder");
    let unsupported = vec![api::Variant { subfolder: "Web".into(), format: api::ExportFormat::Webp, ..Default::default() }];
    assert_eq!(export::validate_variants(&unsupported).unwrap_err(), "Choose JPEG, PNG or TIFF for each output");
}

#[test]
fn export_history_and_last_batch_group_errors_skips_and_writes_without_losing_order() {
    let records = json!({
        "jobs": [{
            "id": "job-1",
            "created": "2026-01-02 10:00",
            "dir": "/out",
            "photos": 2,
            "total": 3,
            "last": {"written": 1, "verified": 2, "failed": 1, "cancelled": true}
        }],
        "unreadable": 1
    });
    let history = export::history(&records).unwrap();
    assert_eq!(history.unreadable, 1);
    let job = &history.jobs[0];
    assert_eq!((job.id.as_str(), job.photos, job.total), ("job-1", 2, 3));
    let last = job.last.as_ref().unwrap();
    assert_eq!((last.written, last.verified, last.failed, last.cancelled), (1, 2, 1, true));
    assert_eq!(export::resume_params(job), json!({"dir": "/out", "resume": "job-1", "background": true}));
    assert!(export::history(&json!({})).is_none());

    let result = json!({
        "files": [
            {"file": "a.png", "path": "/out/a.png"},
            {"file": "b.png", "skipped": "/out/b.png"},
            {"file": "c.png", "error": "disk full"}
        ]
    });
    let mut rows = ExportRows::default();
    rows.index(&result, true);
    assert_eq!(rows.groups, [vec![2], vec![1], vec![0]]);
    let view = export::last_export_view(&result, rows.batch, rows.groups.clone());
    assert!(view.files && !view.cancelled && view.error.is_none());
    assert_eq!(view.batch, rows.batch);
    assert_eq!(
        view.rows.iter().map(|row| row.status).collect::<Vec<_>>(),
        [api::ExportRowStatus::Written, api::ExportRowStatus::Skipped, api::ExportRowStatus::Error]
    );
    assert_eq!(view.rows[0].path, "/out/a.png");
    assert_eq!(view.rows[1].path, "/out/b.png");
    assert_eq!((view.rows[2].name.as_deref(), view.rows[2].error.as_deref()), (Some("c.png"), Some("disk full")));
    assert_eq!(view.groups, rows.groups);

    let failed = export::last_export_view(&json!({"error": "no destination"}), 9, Default::default());
    assert!(failed.error.as_deref() == Some("no destination") && !failed.files && failed.rows.is_empty());
    let cancelled = export::last_export_view(&json!({"cancelled": true}), 10, Default::default());
    assert!(cancelled.cancelled && !cancelled.files);
}

#[test]
fn slideshow_export_validates_each_format_and_emits_an_engine_accepted_payload() {
    for (format, size, quality) in
        [(slideshow_api::Format::Pdf, 1920, 90), (slideshow_api::Format::Jpeg, 1920, 90), (slideshow_api::Format::Video, 720, 75)]
    {
        let settings = slideshow_api::ExportSettings::for_format(format);
        assert_eq!((settings.format, settings.size, settings.quality), (format, size, quality));
        assert_eq!(slideshow_export::settings_from_engine(&slideshow_export::settings_to_engine(&settings)), settings);
        assert!(slideshow_export::validate(&settings).is_ok());
    }

    let settings = slideshow_api::ExportSettings {
        format: slideshow_api::Format::Video,
        size: 1080,
        quality: 73,
        fps: 60,
        container: "webm".into(),
        full_screen: false,
        speed: 4,
    };
    let payload = slideshow_export::payload(&settings);
    assert_eq!(payload, json!({"format": "video", "size": 1080, "quality": 73, "fps": 60, "container": "webm", "fullScreen": false, "speed": 4}));
    let mut request = payload;
    request["path"] = json!("/tmp/show.webm");
    let parsed = engine_slideshow::Request::parse(&request).unwrap();
    assert_eq!(slideshow_export::settings_from_engine(&parsed.settings), settings);
    assert_eq!(settings.extension(), Some("webm"));

    let base = slideshow_api::ExportSettings { size: 63, ..Default::default() };
    assert!(slideshow_export::validate(&base).unwrap_err().contains("64"));
    let mut video = slideshow_api::ExportSettings::for_format(slideshow_api::Format::Video);
    video.size = 2161;
    assert!(slideshow_export::validate(&video).unwrap_err().contains("2160"));
    for (bad, needle) in [
        (slideshow_api::ExportSettings { quality: 0, ..Default::default() }, "quality"),
        (slideshow_api::ExportSettings { quality: 101, ..Default::default() }, "quality"),
        (slideshow_api::ExportSettings { fps: 29, ..Default::default() }, "fps"),
        (slideshow_api::ExportSettings { container: "mov".into(), ..Default::default() }, "container"),
        (slideshow_api::ExportSettings { speed: 0, ..Default::default() }, "speed"),
        (slideshow_api::ExportSettings { speed: 11, ..Default::default() }, "speed"),
    ] {
        assert!(slideshow_export::validate(&bad).unwrap_err().contains(needle));
    }
}

fn set_faces(session: &mut Session, id: PhotoId, names: &[&str]) {
    let mut meta = session.catalog.photo(id).unwrap().meta.clone();
    let regions: Vec<Value> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let x = 0.1 + index as f64 * 0.12;
            json!({"rect": {"x0": x, "y0": 0.2, "x1": x + 0.08, "y1": 0.4}, "kind": "Face", "name": name, "description": null})
        })
        .collect();
    meta.regions = serde_json::from_value(Value::Array(regions)).unwrap();
    session.commit("setup", Op::SetMeta { id, meta: Box::new(meta) }).unwrap();
}

#[test]
fn rename_preview_person_plan_and_keyword_count_match_session_rules() {
    let plans = vec![
        RenamePlan { id: 1, from: "IMG_1.CR3".into(), to: "Trip-001.CR3".into(), from_path: None, to_path: None },
        RenamePlan { id: 2, from: "IMG_2.CR3".into(), to: "Trip-002.CR3".into(), from_path: None, to_path: None },
    ];
    assert_eq!(
        rename::preview_rows(&plans),
        vec![
            rename_api::RenamePreviewRow { id: 1, from: "IMG_1.CR3".into(), to: "Trip-001.CR3".into() },
            rename_api::RenamePreviewRow { id: 2, from: "IMG_2.CR3".into(), to: "Trip-002.CR3".into() },
        ]
    );

    let mut session = Session::with_demo();
    let ids: Vec<PhotoId> = session.visible().to_vec();
    set_faces(&mut session, ids[0], &["Ann", "Ann", "Bea"]);
    set_faces(&mut session, ids[1], &["ann"]);
    let rename_ann = rename::person_plan(&session.catalog, " ann ", "Anne");
    assert_eq!((rename_ann.faces, rename_ann.needs_merge, rename_ann.block), (3, false, None));
    let merge = rename::person_plan(&session.catalog, "Ann", "Bea");
    assert_eq!((merge.faces, merge.needs_merge, merge.block), (3, true, None));
    let missing = rename::person_plan(&session.catalog, "Nobody", "Bea");
    assert_eq!((missing.block, missing.needs_merge), (Some(rename_api::BLOCK_MISSING), false));
    let same = rename::person_plan(&session.catalog, "Bea", "Bea");
    assert_eq!(same.block, Some(rename_api::BLOCK_SAME));
    assert_eq!(rename::person_plan(&session.catalog, "Ann", "  ").block, Some(rename_api::BLOCK_EMPTY));
    assert_eq!(rename::person_plan(&session.catalog, "Ann", "Bad\nName").block, Some(rename_api::BLOCK_INVALID));
    assert_eq!(rename::person_plan(&session.catalog, "Ann", &"x".repeat(201)).block, Some(rename_api::BLOCK_INVALID));

    session.execute("photo.setMeta", &json!({"ids": [ids[0].0], "addKeywords": ["RunTest|Italy", "RunTest|Spain"]})).unwrap();
    session.execute("photo.setMeta", &json!({"ids": [ids[1].0], "addKeywords": ["RunTest"]})).unwrap();
    assert_eq!(rename::keyword_count(&session.catalog, "RunTest"), 2);
    assert_eq!(rename::keyword_count(&session.catalog, "RunTest|Italy"), 1);
    assert_eq!(rename::keyword_count(&session.catalog, "Other"), 0);

    assert_eq!(rename::batch_params("{name}-{seq}", 12), json!({"template": "{name}-{seq}", "start": 12}));
    assert_eq!(rename::keyword_params("Old", "New"), json!({"from": "Old", "to": "New"}));
    assert_eq!(rename::person_params("Old", " New ", true), json!({"from": "Old", "to": "New", "merge": true}));
}

#[test]
fn cull_gap_parsing_clamping_and_parameter_payloads_preserve_exact_values() {
    for (value, text) in [
        (0.0, "0 s"),
        (59.0, "59 s"),
        (60.0, "1 min"),
        (90.0, "1 min 30 s"),
        (3600.0, "1 h"),
        (3660.0, "1 h 1 min"),
        (3601.0, "1 h 0 min 1 s"),
        (86400.0, "1 day"),
    ] {
        assert_eq!(cull::fmt_gap(value, "1 day"), text);
        assert_eq!(cull::parse_gap(text, "1 day"), Some(value), "{text}");
    }
    assert_eq!(cull::parse_gap("1 Tag", "1 Tag"), Some(86400.0));
    assert_eq!(cull::parse_gap("1.5 min", "1 day"), Some(90.0));
    assert_eq!(cull::parse_gap("2 h 5 min", "1 day"), Some(7500.0));
    for bad in ["", "abc", "5 parsecs", "NaN", "1 min x"] {
        assert_eq!(cull::parse_gap(bad, "1 day"), None, "{bad:?}");
    }

    let (mut gap, mut similarity) = (-4.0, 2.0);
    cull_api::clamp_cull_burst(&mut gap, &mut similarity);
    assert_eq!((gap, similarity), (0.0, 1.0));
    (gap, similarity) = (200_000.0, -1.0);
    cull_api::clamp_cull_burst(&mut gap, &mut similarity);
    assert_eq!((gap, similarity), (cull_api::MAX_BURST_GAP, 0.0));
    (gap, similarity) = (f32::NAN, f32::INFINITY);
    cull_api::clamp_cull_burst(&mut gap, &mut similarity);
    assert_eq!((gap, similarity), (10.0, 0.93));

    let settings = CullSettings { reject_below: 30.0, pick_best: false, stack_groups: true, burst_gap: 3600.0, similarity: 0.55, reset_bursts: true };
    let params = cull::analyze_params(&settings);
    assert_eq!(params["pickBest"], false);
    assert_eq!(params["burstGap"], 3600.0);
    assert!((params["similarity"].as_f64().unwrap() - 0.55).abs() < 1e-6);
    assert_eq!(params["rejectBelow"], 30.0);
    assert_eq!((params["stackGroups"].as_bool(), params["resetBursts"].as_bool()), (Some(true), Some(true)));
    let idle = CullSettings { reject_below: 0.0, ..settings };
    assert!(cull::cull_params(idle.reject_below, idle.pick_best, idle.burst_gap, idle.similarity).get("rejectBelow").is_none());
}

#[test]
fn merge_options_roundtrip_and_validation() {
    let options = merge_api::MergeOptions {
        command: "merge.stack".into(),
        mode: merge_api::StackMode::StarTrails,
        dark_frame: Some(4),
        gap_pixels: 3,
        trail_decay: 12,
        sequence: true,
        master: merge_api::Master::Tiff32,
        strokes: vec![merge_api::Stroke { source: 2, action: merge_api::BrushAction::Exclude, radius: 0.1, points: vec![[0.25, 0.5], [0.3, 0.55]] }],
        disabled: vec![5],
        align: false,
        deghost: "medium".into(),
        show_overlay: true,
        auto_settings: false,
        stack: true,
        projection: "cylindrical".into(),
        boundary_warp: 37.0,
        auto_crop: false,
        fill_edges: true,
        bracket: 5,
        max_megapixels: Some(250.0),
        inspect_source: Some(2),
    };
    let params = merge_runtime::params(&options);
    assert_eq!(params["command"], "merge.stack");
    assert_eq!(params["mode"], "starTrails");
    assert_eq!(params["master"], "tiff32");
    assert_eq!(params["darkFrame"], 4);
    assert_eq!(params["strokes"][0]["action"], "exclude");
    assert!(params.get("inspectSource").is_none(), "the 100% inspection source is preview-only");

    let mut expected = options.clone();
    expected.inspect_source = None;
    assert_eq!(merge_runtime::options_from_json(&params).unwrap(), expected);
    assert!(merge_runtime::validate(&options).is_ok());

    let bad_deghost = merge_api::MergeOptions { deghost: "extreme".into(), ..Default::default() };
    assert!(merge_runtime::validate(&bad_deghost).unwrap_err().contains("deghost"));
    let tiny_pano = merge_api::MergeOptions { max_megapixels: Some(0.01), ..merge_api::MergeOptions::for_command("merge.panorama") };
    assert!(merge_runtime::validate(&tiny_pano).unwrap_err().contains("maxMegapixels"));
}

#[test]
fn merge_saved_defaults_ignore_session_choices_and_snapshot_sources() {
    let options = merge_api::MergeOptions {
        command: "merge.stack".into(),
        mode: merge_api::StackMode::StarTrails,
        dark_frame: Some(4),
        trail_decay: 12,
        sequence: true,
        strokes: vec![merge_api::Stroke { source: 2, action: merge_api::BrushAction::Exclude, radius: 0.1, points: vec![[0.25, 0.5]] }],
        disabled: vec![5],
        boundary_warp: 37.0,
        inspect_source: Some(2),
        ..Default::default()
    };
    let saved = merge_runtime::defaults_to_save(&options);
    let restored = merge_runtime::options_from_json(&saved).unwrap();
    assert_eq!(restored.mode, merge_api::StackMode::StarTrails);
    assert_eq!(restored.boundary_warp, 37.0);
    assert!(restored.strokes.is_empty(), "strokes stay with the open dialog");
    assert!(restored.disabled.is_empty() && restored.dark_frame.is_none());
    assert!(!restored.sequence && restored.inspect_source.is_none());

    let last = merge_runtime::last_options("merge.stack", Some(&saved));
    assert_eq!(last.command, "merge.stack");
    assert_eq!(last.mode, merge_api::StackMode::StarTrails);
    assert!(last.strokes.is_empty() && last.inspect_source.is_none());
    assert_eq!(merge_runtime::last_options("merge.hdr", Some(&json!({"align": "not a boolean"}))), merge_api::MergeOptions::for_command("merge.hdr"));
    let partial = merge_runtime::options_from_json(&json!({"align": false, "futureField": 1})).unwrap();
    assert!(!partial.align && partial.command == "merge.hdr", "unknown keys are ignored and omitted keys take defaults");
    assert!(merge_runtime::options_from_json(&json!({"darkFrame": "one"})).unwrap_err().contains("darkFrame"));

    let mut session = Session::with_demo();
    let ids: Vec<PhotoId> = session.visible().iter().take(2).copied().collect();
    let sources = merge_runtime::source_snapshot(&session, &ids);
    assert_eq!(sources.len(), ids.len());
    for (row, id) in sources.iter().zip(&ids) {
        let expected = session.catalog.photo(*id).unwrap().file_name.clone();
        assert_eq!((row.id, row.name.as_deref()), (id.0, Some(expected.as_str())));
    }
    assert_eq!(merge_runtime::source_snapshot(&session, &[PhotoId(99_999)]), [merge_api::SourcePhoto { id: 99_999, name: None }]);
}

#[test]
fn merge_preview_info_keeps_typed_statistics_and_omitted_total() {
    let info = merge_runtime::preview_info(&json!({
        "used": [1, 2],
        "omitted": [{"id": 3, "path": "/photos/c.jpg"}, {"id": 4}],
        "projection": "spherical",
        "fov": [120.5, 60.25],
        "ev": [0.0, 1.5],
        "frames": 5,
        "unaligned": 2,
        "linearReason": "sameExposure"
    }));
    assert_eq!(info.used, 2);
    assert_eq!(info.omitted, ["/photos/c.jpg"]);
    assert_eq!(info.omitted_total, 2, "entries without a path still count as omitted photos");
    assert_eq!((info.projection.as_str(), info.fov), ("spherical", [120.5, 60.25]));
    assert_eq!((info.frames, info.unaligned, info.linear_reason.as_deref()), (5, 2, Some("sameExposure")));
    assert_eq!(info.ev, [0.0, 1.5]);
}

fn api_kind(kind: lightcraft_engine::catalog::rules::Kind) -> rules_api::Kind {
    use lightcraft_engine::catalog::rules::Kind;
    match kind {
        Kind::Text => rules_api::Kind::Text,
        Kind::Keywords => rules_api::Kind::Keywords,
        Kind::Number => rules_api::Kind::Number,
        Kind::Date => rules_api::Kind::Date,
        Kind::Album => rules_api::Kind::Album,
        Kind::Choice(choices) => rules_api::Kind::Choice(choices),
        Kind::Bool => rules_api::Kind::Bool,
        Kind::Area => rules_api::Kind::Area,
        Kind::Circle => rules_api::Kind::Circle,
    }
}

#[test]
fn rules_editor_runtime_field_catalog_matches_catalog() {
    use lightcraft_engine::catalog::rules::{self as catalog_rules, FIELD_GROUPS, FIELDS, Kind, TOP_LEVEL_FIELDS, ops_for};
    let catalog = rules_runtime::field_catalog();
    assert_eq!(catalog.top_level, TOP_LEVEL_FIELDS);
    assert_eq!(catalog.groups, FIELD_GROUPS);
    for (id, label, kind) in FIELDS {
        let field = catalog.field(id).unwrap_or_else(|| panic!("missing field {id}"));
        assert_eq!((field.label, field.kind), (*label, api_kind(*kind)));
        assert_eq!(field.operators, ops_for(*kind));
        assert_eq!(catalog.label(id), Some(*label));
        assert_eq!(catalog.choice_label(id, "pick"), catalog_rules::choice_label(id, "pick"));
        let (op, op_label) = ops_for(*kind)[0];
        assert_eq!(catalog.operator_label(id, op), Some(op_label));
    }
    assert_eq!(catalog.operators("not a field"), catalog.text_operators);
    assert_eq!(catalog.text_operators, ops_for(Kind::Text));
}

#[test]
fn rules_editor_runtime_roundtrips_rules_and_defaults() {
    use lightcraft_engine::catalog::{
        self,
        rules::{self as catalog_rules, FIELDS, Kind, ops_for},
    };
    let nested = catalog_rules::RuleSet {
        mode: catalog_rules::Match::Any,
        rules: vec![
            catalog_rules::Rule::Field { field: "rating".into(), op: "gte".into(), value: json!(3) },
            catalog_rules::Rule::Group {
                group: catalog_rules::RuleSet {
                    mode: catalog_rules::Match::All,
                    rules: vec![
                        catalog_rules::Rule::Field {
                            field: "gpsArea".into(),
                            op: "inside".into(),
                            value: json!({"south": 10.5, "west": -5.0, "north": 20.0, "east": 8.25}),
                        },
                        catalog_rules::Rule::Group {
                            group: catalog_rules::RuleSet {
                                mode: catalog_rules::Match::None,
                                rules: vec![
                                    catalog_rules::Rule::Field {
                                        field: "captureDate".into(),
                                        op: "inLast".into(),
                                        value: json!({"n": 7, "unit": "weeks"}),
                                    },
                                    catalog_rules::Rule::Field { field: "caption".into(), op: "contains".into(), value: json!(null) },
                                ],
                            },
                        },
                    ],
                },
            },
        ],
    };
    let api_tree = rules_runtime::rule_set_to_api(&nested);
    assert_eq!(api_tree.mode, rules_api::Match::Any);
    assert!(matches!(&api_tree.rules[0], rules_api::Rule::Field { value: rules_api::RuleValue::Number(rules_api::RuleNumber::Int(3)), .. }));
    assert_eq!(rules_runtime::rule_set_from_api(&api_tree), nested);
    assert_eq!(rules_runtime::rule_from_api(&rules_runtime::rule_to_api(&nested.rules[1])), nested.rules[1]);

    assert_eq!(
        rules_runtime::rule_from_api(&rules_runtime::new_rule()),
        catalog_rules::Rule::Field { field: "rating".into(), op: "gte".into(), value: json!(3) }
    );
    let year = catalog_rules::now().get(..4).unwrap().to_owned();
    assert_eq!(
        rules_runtime::rule_value_to_json(&rules_runtime::default_value("captureDate", "between")),
        json!([format!("{year}-01"), format!("{year}-12")])
    );
    let area = rules_runtime::rule_value_to_json(&rules_runtime::default_value("gpsArea", "inside"));
    assert_eq!(
        catalog_rules::GpsArea::parse(&area).map(|area| (area.south, area.west, area.north, area.east)).ok(),
        Some((-90.0, -180.0, 90.0, 180.0))
    );

    let library = catalog::Catalog::new();
    let photo = catalog::Photo::new(PhotoId(1), catalog::Source::Demo { scene: 0 }, "a.jpg", "JPEG", 10, 10, "2026-10-01T00:00:00");
    for (field, _, kind) in FIELDS {
        for (op, _) in ops_for(*kind) {
            let rule = catalog_rules::Rule::Field {
                field: (*field).into(),
                op: (*op).into(),
                value: rules_runtime::rule_value_to_json(&rules_runtime::default_value(field, op)),
            };
            let set = catalog_rules::RuleSet { mode: catalog_rules::Match::All, rules: vec![rule] };
            let problems = set.check(&library);
            let waits_for_user = matches!(kind, Kind::Text | Kind::Keywords) || *field == "album";
            assert!(problems.is_empty() || waits_for_user && !matches!(*op, "isEmpty" | "isNotEmpty"), "{field} {op}: {problems:?}");
            let _ = set.matches(&photo, &library);
        }
    }
}

#[test]
fn rules_editor_runtime_roundtrips_every_problem_issue() {
    use lightcraft_engine::catalog::rules as catalog_rules;
    for (index, issue) in catalog_rules::Issue::ALL.into_iter().enumerate() {
        let original = catalog_rules::Problem { path: vec![index, 0], field: Some("rating".into()), issue, message: format!("problem {index}") };
        let converted = rules_runtime::problems_to_api(std::slice::from_ref(&original));
        assert!(!converted[0].issue.text().is_empty());
        assert_eq!(rules_runtime::problem_to_catalog(&converted[0]), original);
    }
}

#[test]
fn rules_move_refuses_groups_that_nest_too_deep_or_enter_themselves() {
    use lightcraft_engine::catalog::rules as catalog_rules;
    use lightcraft_workspace_api::dialogs::rules_editor::rules_move::{self, Refusal, Verdict};
    let leaf = || catalog_rules::Rule::Field { field: "rating".into(), op: "gte".into(), value: json!(3) };
    let tall = catalog_rules::Rule::Group {
        group: catalog_rules::RuleSet {
            mode: catalog_rules::Match::All,
            rules: vec![catalog_rules::Rule::Group {
                group: catalog_rules::RuleSet {
                    mode: catalog_rules::Match::All,
                    rules: vec![catalog_rules::Rule::Group {
                        group: catalog_rules::RuleSet { mode: catalog_rules::Match::All, rules: vec![leaf()] },
                    }],
                },
            }],
        },
    };
    let sibling = catalog_rules::Rule::Group { group: catalog_rules::RuleSet { mode: catalog_rules::Match::Any, rules: vec![leaf()] } };
    let mut moved = rules_runtime::rule_set_to_api(&catalog_rules::RuleSet { mode: catalog_rules::Match::All, rules: vec![tall, sibling] });
    assert_eq!(rules_move::judge(&moved, &[0], &[0, 0]), Verdict::Refused(Refusal::IntoItself));
    assert!(rules_move::move_node(&mut moved, &[0], &[0, 0]).is_none());
    assert_eq!(rules_move::judge(&moved, &[0], &[1, 0]), Verdict::Refused(Refusal::TooDeep));
    assert!(rules_move::move_node(&mut moved, &[0], &[1, 0]).is_none());
    assert_eq!(rules_move::judge(&moved, &[0], &[2]), Verdict::Moves);
    assert_eq!(rules_move::move_node(&mut moved, &[0], &[2]), Some(vec![1]));
    let shape = rules_runtime::rule_set_from_api(&moved);
    assert!(matches!(&shape.rules[1], catalog_rules::Rule::Group { group } if group.rules.len() == 1));
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("lc-workspace-dialogs-{tag}-{}-{}", std::process::id(), TEMP_SEQ.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn faces_runtime_parses_models_and_downloads() {
    let list = json!({
        "dir": "/models",
        "enabled": true,
        "embedder": "embed-selected",
        "runtime": true,
        "gpu": {
            "cpuOnly": false,
            "detection": {"device": "Metal"},
            "recognition": {"checking": true}
        },
        "catalog": {"models": 2, "errors": ["broken entry"]},
        "models": [
            {
                "id": "detect-a",
                "name": "Detector",
                "role": "detector",
                "installed": true,
                "selected": false,
                "sizeBytes": 1_500_000,
                "downloadHost": "example.invalid",
                "source": "https://example.invalid/detector.onnx",
                "provenance": "Open detection corpus",
                "speedText": "4x faster",
                "licence": {
                    "name": "MIT",
                    "commercial": "yes",
                    "notice": "Keep the notice",
                    "url": "https://example.invalid/licence"
                },
                "accepted": {"selfTest": {"ok": true}},
                "known": true
            },
            {
                "id": "embed-selected",
                "name": "Embedder in use",
                "role": "embedder",
                "installed": true,
                "selected": true,
                "sizeBytes": 1_800_000,
                "licence": {"name": "Apache-2.0", "commercial": "yes"},
                "known": true
            },
            {
                "id": "embed-a",
                "name": "Embedder to download",
                "role": "embedder",
                "installed": false,
                "selected": false,
                "sizeBytes": 2_000_000,
                "downloadHost": "mirror.invalid",
                "licence": {"name": "Research", "commercial": "no"},
                "known": true
            }
        ]
    });
    let downloads = json!({"downloads": [
        {"id": "embed-a", "state": "running", "bytes": 500, "total": 2000},
        {"id": "gone", "state": "failed", "error": "offline"}
    ]});
    let snap = faces_runtime::parse_models_list(&list, &downloads);
    assert!(snap.dir_available && snap.enabled && snap.runtime);
    assert_eq!(snap.embedder.as_deref(), Some("embed-selected"));
    assert_eq!(snap.gpu.detection, faces_api::GpuDevice::Device("Metal".into()));
    assert_eq!(snap.gpu.recognition, faces_api::GpuDevice::Checking);
    assert_eq!(snap.catalog_errors, ["broken entry"]);
    assert_eq!(snap.detectors().count(), 1);
    assert_eq!(snap.embedders().count(), 2);
    assert!(snap.usable_embedder());
    assert_eq!(snap.setup(false), faces_api::Setup::Running);
    assert_eq!(faces_api::ModelsSnapshot { enabled: false, ..snap.clone() }.setup(false), faces_api::Setup::TurnOn);
    assert_eq!(faces_api::ModelsSnapshot { runtime: false, ..snap.clone() }.setup(false), faces_api::Setup::Unavailable);

    let detector = snap.detector().unwrap();
    assert_eq!(detector.role, faces_api::Role::Detector);
    assert!(detector.installed && !detector.selected && detector.known);
    assert_eq!(detector.licence.commercial, faces_api::Commercial::Yes);
    assert_eq!(detector.licence.line_parts(), ("MIT", "commercial use allowed"));
    assert_eq!(detector.self_test, Some(faces_api::SelfTest { ok: true }));
    assert_eq!(detector.speed_text.as_deref(), Some("4x faster"));
    assert_eq!(snap.model("embed-selected").unwrap().role, faces_api::Role::Embedder);
    assert_eq!(snap.download("embed-a").unwrap().state, faces_api::DownloadState::Running);
    assert_eq!(snap.download("gone").unwrap().error.as_deref(), Some("offline"));
    assert_eq!(faces_runtime::parse_role(&json!("other")), faces_api::Role::Other);
    assert_eq!(faces_runtime::parse_commercial(&json!("maybe")), faces_api::Commercial::Unknown);
}

#[test]
fn faces_runtime_parses_terms_and_plans_install_commands() {
    let list = json!({"models": [
        {"id": "detect-a", "role": "detector", "installed": true, "sizeBytes": 1_500_000,
         "downloadHost": "example.invalid", "source": "https://example.invalid/detector.onnx",
         "provenance": "Open detection corpus", "licence": {"name": "MIT", "commercial": "yes"}},
        {"id": "embed-a", "name": "Embedder to download", "role": "embedder", "sizeBytes": 2_000_000,
         "downloadHost": "mirror.invalid", "licence": {"name": "Research", "commercial": "no"}}
    ]});
    let detector_terms = faces_runtime::parse_terms(&faces_runtime::download_info(&list["models"][0]));
    assert_eq!(detector_terms.kind, faces_api::InspectKind::Known);
    assert!(detector_terms.is_download() && detector_terms.can_accept());
    assert_eq!(detector_terms.source_url(), Some("https://example.invalid/detector.onnx"));
    assert_eq!(detector_terms.provenance(), Some("Open detection corpus"));
    let download_terms = faces_runtime::parse_terms(&list["models"][1]);
    assert_eq!(download_terms.kind, faces_api::InspectKind::Unsupported);
    assert!(!download_terms.can_accept());
    let download_terms = faces_runtime::parse_terms(&faces_runtime::download_info(&list["models"][1]));
    assert_eq!(download_terms.kind, faces_api::InspectKind::Known);
    assert_eq!(download_terms.file_name, "embed-a");
    assert_eq!(download_terms.host.as_deref(), Some("mirror.invalid"));
    assert!(download_terms.is_download());
    assert!(faces_runtime::install_command("", &download_terms, false).unwrap_err().contains("accept"));
    assert_eq!(
        faces_runtime::install_command("", &download_terms, true).unwrap(),
        ("faces.models.download", json!({"id": "embed-a", "acknowledged": true}))
    );
    let file_terms = faces_runtime::parse_terms(&json!({
        "kind": "draft",
        "fileName": "family.onnx",
        "sizeBytes": 1234,
        "model": {"id": "family", "role": "embedder", "licence": {"name": "Own terms", "commercial": "unknown"}},
        "assumptions": ["recognition model"],
        "reason": "unknown manifest"
    }));
    assert!(file_terms.can_accept() && !file_terms.is_download());
    assert_eq!(file_terms.assumptions, ["recognition model"]);
    assert_eq!(
        faces_runtime::install_command("/models/family.onnx", &file_terms, true).unwrap(),
        ("faces.models.install", json!({"path": "/models/family.onnx", "acknowledged": true}))
    );
    assert_eq!(faces_runtime::parse_install_outcome(&json!({"installed": {"name": "Detector", "role": "detector"}})), ("Detector".into(), true));
    assert_eq!(faces_runtime::parse_install_outcome(&json!({"installed": {"name": "Embedder", "role": "embedder"}})), ("Embedder".into(), false));
}

#[test]
fn faces_runtime_parses_suggestions_pump_and_command_payloads() {
    let hints = faces_runtime::parse_suggestions(&json!({"photos": [{"faces": [
        {
            "index": 0,
            "suggestion": {"name": "Ada", "score": 0.91},
            "candidates": [{"name": "Ada", "score": 0.91}, {"name": "Bea", "score": 0.4}]
        },
        {"index": "invalid", "suggestion": {"name": "Nope", "score": 1.0}}
    ]}]}));
    assert_eq!(hints.by_index.len(), 1);
    assert_eq!(hints.by_index[&0].suggestion.as_ref().map(|(name, _)| name.as_str()), Some("Ada"));
    assert_eq!(hints.by_index[&0].candidates.len(), 2);

    let pump = faces_runtime::parse_pump(&json!({
        "active": true, "indexedFaces": 12, "pendingPhotos": 3, "inFlight": 1, "peak": 20, "saveError": "disk full"
    }));
    assert_eq!(
        pump,
        faces_api::PumpSnapshot { active: true, indexed_faces: 12, pending_photos: 3, save_error: Some("disk full".into()), peak: 20, in_flight: 1 }
    );
    let busy = pump.schedule(true);
    assert!(busy.busy);
    assert_eq!((busy.wait_secs, busy.next_pump_secs), (Some(0.05), 0.05));
    let idle = faces_runtime::parse_pump(&json!({"active": true})).schedule(true);
    assert!(!idle.busy);
    assert_eq!((idle.wait_secs, idle.next_pump_secs), (Some(5.0), 1.0));
    let off = pump.schedule(false);
    assert!(!off.busy);
    assert_eq!((off.wait_secs, off.next_pump_secs), (None, 0.0));

    let rows = vec![
        json!({"id": "run", "state": "running"}),
        json!({"id": "done", "state": "done"}),
        json!({"id": "installed", "state": "installed"}),
        json!({"id": "failed", "state": "failed"}),
        json!({"id": "cancelled", "state": "cancelled"}),
        json!({"id": "unknown", "state": "weird"}),
    ];
    let watched = ["run", "done", "installed", "failed", "cancelled", "unknown", "vanished"].map(String::from).to_vec();
    assert_eq!(faces_runtime::due(&rows, watched), (vec!["installed".into()], vec!["run".into(), "done".into()]));
    assert_eq!(faces_runtime::enable_params(true), json!({"enabled": true}));
    assert_eq!(faces_runtime::gpu_params(true), json!({"cpuOnly": true}));
    assert_eq!(faces_runtime::remove_params("m"), json!({"id": "m"}));
    assert_eq!(faces_runtime::select_params("m"), json!({"id": "m"}));
    assert_eq!(faces_runtime::cancel_params("m"), json!({"id": "m"}));
    assert_eq!(faces_runtime::pump_command("light"), ("faces.pump", json!({"pace": "light"})));
    assert_eq!(faces_runtime::suggest_params(42), json!({"ids": [42], "budgetMs": 0}));
}

#[test]
fn faces_runtime_snapshots_a_live_session() {
    let dir = TempDir::new("faces");
    let mut session = Session::new();
    session.face_models_dir = Some(dir.0.join("models"));
    let live = faces_runtime::read_models(&mut session);
    let live_snapshot = faces_runtime::snapshot(&mut session, &live);
    assert!(live_snapshot.dir_available && live_snapshot.runtime);
    assert!(!live_snapshot.models.is_empty());
    assert!(live_snapshot.downloads.is_empty());
    assert_eq!(session.execute("faces.enable", &faces_runtime::enable_params(false)).unwrap()["enabled"], false);
    session.execute("faces.gpu", &faces_runtime::gpu_params(true)).unwrap();
    assert_eq!(session.execute("faces.gpu", &json!({})).unwrap()["cpuOnly"], true);
    assert!(faces_runtime::read_downloads(&mut session)["downloads"].is_array());
    drop(session);
}

#[test]
fn sam_runtime_reads_the_segmenter_and_uses_the_shared_by_hand_policy() {
    let dir = TempDir::new("sam");
    let model_dir = dir.0.join("sam3");
    let mut session = Session::new();
    session.segmenter.dir = Some(model_dir.clone());
    let snap = sam_runtime::snapshot(&session, true);
    assert_eq!(snap.model_bytes, sam_api::MODEL_BYTES);
    assert_eq!(snap.license_name, sam_api::LICENSE_NAME);
    assert_eq!(snap.license_url, sam_api::LICENSE_URL);
    assert_eq!(snap.dir, Some(model_dir.display().to_string()));
    assert_eq!(snap.mirrors, session.segmenter.mirrors());
    assert!(snap.can_open_folder);
    assert_eq!(snap.installed, session.segmenter.installed());
    assert_eq!(snap.download, sam_runtime::download_snapshot(&session.segmenter.download_status()));
    assert_eq!(snap.by_hand(), sam_runtime::sam_by_hand_segmenter(&session.segmenter));
    assert_eq!(sam_runtime::sam_by_hand(&session), snap.by_hand());
    assert_eq!(snap.by_hand(), !snap.installed && !snap.download.running && snap.mirrors.is_empty());

    let status = DownloadStatus {
        running: true,
        done: 500_000_000,
        total: 2_000_000_000,
        file: "model.safetensors".into(),
        error: Some("retry later".into()),
        cancelled: false,
        finished: false,
    };
    let download = sam_runtime::download_snapshot(&status);
    assert!(download.running && !download.finished);
    assert!((download.done_gb() - 0.5).abs() < 1e-9);
    assert!((download.total_gb() - 2.0).abs() < 1e-9);
    assert_eq!(download.file, "model.safetensors");
    assert_eq!(download.error.as_deref(), Some("retry later"));
    assert_eq!(sam_runtime::download_command(), ("segment.model.download", json!({"acknowledged": true})));
}

#[test]
fn updates_runtime_builds_shared_models_and_enforces_the_nightly_channel() {
    let info = updates_api::UpdateInfo {
        app: "Craftone".into(),
        developer: "Craftone".into(),
        version: "1.2.3".into(),
        releases_url: "https://example.invalid/releases".into(),
        ready_text: "Restart to finish installing.".into(),
    };
    let failed = updates_runtime::model(info.clone(), updates_api::UpdateStatus::Failed("offline".into()));
    assert_eq!(failed.title, "Craftone Updates");
    assert_eq!(failed.app_version(), "Craftone v1.2.3");
    assert_eq!(failed.developer_line(), "by Craftone");
    assert!(!failed.modeless && !failed.is_spinner());
    assert_eq!(failed.error(), Some("offline"));
    assert_eq!(failed.error_heading(), Some("Could not check for updates."));
    assert_eq!(
        failed.choices.iter().map(|choice| (choice.id, choice.action)).collect::<Vec<_>>(),
        [("button:updatesOk", updates_api::Action::Close), ("button:updatesCheckAgain", updates_api::Action::CheckAgain)]
    );
    let ready = updates_runtime::model(info.clone(), updates_api::UpdateStatus::Ready);
    assert_eq!(ready.choices.last().map(|choice| choice.action), Some(updates_api::Action::RestartToUpdate));
    let updated = updates_runtime::model(info.clone(), updates_api::UpdateStatus::Updated("1.3.0".into()));
    assert!(updated.modeless);
    assert_eq!(updated.choices.len(), 1);
    let checking = updates_runtime::model(info, updates_api::UpdateStatus::Checking);
    assert!(checking.is_spinner() && checking.choices.is_empty());

    assert_eq!(updates_runtime::check_request(false), Ok(()));
    assert_eq!(updates_runtime::check_request(true), Err(updates_runtime::NIGHTLY_ERROR));
    let web = updates_runtime::web_check();
    assert_eq!(web.status, updates_api::UpdateStatus::Idle);
    assert_eq!(web.info.app, "Craftone");
    assert_eq!(updates_runtime::WEB_CHECK_MESSAGE, "Update check is not supported in the web browser.");
    assert!(!updates_api::result_window_shows(&web.status, false));
    assert!(updates_api::blocks_input(&updates_api::UpdateStatus::Failed("offline".into()), false, false));
    assert!(!updates_api::blocks_input(&updates_api::UpdateStatus::Failed("offline".into()), false, true));
}

#[test]
fn keymap_runtime_builds_rows_fixed_keys_and_shortcut_payloads() {
    let bindables = [
        keymap_api::Bindable { id: "view.survey", label: "Survey", default: Some("N") },
        keymap_api::Bindable { id: "view.detail", label: "Detail", default: Some("D") },
        keymap_api::Bindable { id: "view.hidden", label: "Unbound", default: None },
    ];
    let mut keymap = BTreeMap::new();
    keymap.insert("view.survey".into(), "F9".into());
    let rows = keymap_runtime::rows(&bindables, &keymap, Some("view.detail"), |id, default| match id {
        "view.survey" => Some("F9".into()),
        "view.detail" => None,
        _ => default.map(str::to_owned),
    });
    assert_eq!(rows.len(), 3);
    assert_eq!((rows[0].shortcut.as_deref(), rows[0].changed, rows[0].recording), (Some("F9"), true, false));
    assert_eq!((rows[1].shortcut.as_deref(), rows[1].changed, rows[1].recording), (None, true, true));
    assert_eq!((rows[2].shortcut.as_deref(), rows[2].changed, rows[2].recording), (None, false, false));

    let fixed = keymap_runtime::fixed_rows(&[("R", "Pick")], |shortcut| shortcut == "1");
    assert_eq!(fixed.len(), keymap_api::FIXED_KEY_DEFS.len() + 1);
    assert_eq!((fixed[0].shortcut.as_str(), fixed[0].label, fixed[0].struck), ("R", "Pick", false));
    assert!(fixed.iter().find(|row| row.shortcut == "1").unwrap().struck);
    assert!(!fixed.iter().find(|row| row.shortcut == "0").unwrap().struck);
    assert_eq!(keymap_api::menu_text("Cmd+Shift+Z", true), "⇧⌘Z");
    assert_eq!(keymap_api::menu_text("Cmd+Shift+Z", false), "Ctrl+Shift+Z");

    assert_eq!(keymap_runtime::set_shortcut_params("view.survey", Some("F9")), json!({"id": "view.survey", "shortcut": "F9"}));
    assert_eq!(keymap_runtime::set_shortcut_params("view.survey", None), json!({"id": "view.survey", "shortcut": null}));
    assert_eq!(keymap_runtime::reset_shortcut_params("view.survey"), json!({"id": "view.survey", "reset": true}));
    assert_eq!(keymap_runtime::reset_all_params(), json!({}));
    assert_eq!(
        keymap_runtime::parse_set_response(&json!({
            "id": "view.survey", "shortcut": "F9", "removedFrom": ["view.detail", 3]
        })),
        keymap_runtime::ShortcutResponse { id: "view.survey".into(), shortcut: Some("F9".into()), removed_from: vec!["view.detail".into()] }
    );
}

#[test]
fn credits_runtime_orders_contributors_and_formats_model_rows() {
    let people = [
        credits_api::Contributor {
            login: "zed",
            display_name: None,
            real_name: None,
            prs: 2,
            commits: 4,
            lines_added: 1200,
            lines_deleted: 50,
            binary_added: 0,
            binary_deleted: 0,
            first_commit: "2026-01-02T00:00:00Z",
            last_commit: "2026-02-01T00:00:00Z",
        },
        credits_api::Contributor {
            login: "alice",
            display_name: Some("Alice"),
            real_name: None,
            prs: 5,
            commits: 8,
            lines_added: 100,
            lines_deleted: 200,
            binary_added: 2,
            binary_deleted: 1,
            first_commit: "",
            last_commit: "2026-03-01T00:00:00Z",
        },
    ];
    let names = |list: Vec<&credits_api::Contributor>| list.into_iter().map(|person| person.login).collect::<Vec<_>>();
    assert_eq!(names(credits_runtime::sorted(&people, credits_api::NameMode::Username, credits_api::SortKey::Name, true)), ["alice", "zed"]);
    assert_eq!(names(credits_runtime::sorted(&people, credits_api::NameMode::Username, credits_api::SortKey::Commits, false)), ["alice", "zed"]);
    assert_eq!(names(credits_runtime::sorted(&people, credits_api::NameMode::Username, credits_api::SortKey::FirstCommit, false)), ["zed", "alice"]);
    let summary = credits_runtime::summary(&people[0]);
    assert!(summary.starts_with("@zed: 2 PRs, 4 commits, +1,200 / −50 lines (Δ +1,150)"), "{summary}");
    assert!(summary.contains("+0 / −0 binary assets, 2026-01-02 – 2026-02-01"), "{summary}");

    let models = [
        credits_api::Model { company: "Anthropic", model: "Claude", version: "4", commits: 1200, lines_added: 3000, lines_deleted: 500 },
        credits_api::Model { company: "OpenAI", model: "GPT", version: "5", commits: 800, lines_added: 1000, lines_deleted: 250 },
    ];
    let rows = credits_runtime::model_rows(&models, 2000);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].company, "Anthropic");
    assert_eq!(rows[0].model, "Claude");
    assert_eq!(rows[0].version, "4");
    assert_eq!(rows[0].commits, "1,200");
    assert_eq!(rows[0].share, "60%");
    assert_eq!(rows[0].lines, "+3,000 / −500");
    assert_eq!((rows[1].commits.as_str(), rows[1].share.as_str()), ("800", "40%"));
}

#[test]
fn keyword_set_runtime_validates_names_and_builds_engine_accepted_commands() {
    let mut session = Session::new();
    session.keyword_sets = vec![
        KeywordSet { name: "Travel".into(), keywords: vec!["beach".into()] },
        KeywordSet { name: "Weddings".into(), keywords: vec!["ceremony".into()] },
    ];
    assert_eq!(keyword_runtime::existing_names(&session), ["Travel", "Weddings"]);

    let draft = keyword_api::Draft { name: "  Summer  ".into(), slots: vec!["sun".into()], as_new: false };
    let (command, params) = keyword_runtime::save_command(&session, &draft, None).unwrap();
    assert_eq!(command, "keyword.saveSet");
    assert_eq!(params["name"], "Summer");
    assert_eq!(params["keywords"].as_array().unwrap().len(), keyword_api::SLOT_COUNT);
    assert_eq!(params["new"], true);
    assert!(params.get("replace").is_none());
    session.execute(command, &params).unwrap();
    let saved = session.keyword_sets.iter().find(|set| set.name == "Summer").unwrap();
    assert_eq!(saved.keywords, ["sun"], "the engine keeps the typed slot and trims trailing empty slots");

    let rename = keyword_api::Draft::new("Ceremonies", &["vows".into()], false);
    let (_, params) = keyword_runtime::save_command(&session, &rename, Some("Weddings")).unwrap();
    assert_eq!(params["replace"], "Weddings");
    assert!(params.get("new").is_none());
    session.execute("keyword.saveSet", &params).unwrap();
    assert_eq!(session.keyword_sets.iter().find(|set| set.name == "Ceremonies").unwrap().keywords[0], "vows");
    assert!(session.keyword_sets.iter().all(|set| set.name != "Weddings"));

    let copy = keyword_api::Draft::new("Travel Copy", &["sea".into()], true);
    let (_, params) = keyword_runtime::save_command(&session, &copy, Some("Travel")).unwrap();
    assert_eq!(params["new"], true);
    assert!(params.get("replace").is_none());
    session.execute("keyword.saveSet", &params).unwrap();
    assert!(session.keyword_sets.iter().any(|set| set.name == "Travel"));
    assert!(session.keyword_sets.iter().any(|set| set.name == "Travel Copy"));

    let vanished = keyword_api::Draft::new("Deleted", &[], false);
    let (_, params) = keyword_runtime::save_command(&session, &vanished, Some("Deleted")).unwrap();
    assert_eq!(params["new"], true);
    assert!(params.get("replace").is_none());

    assert_eq!(keyword_runtime::save_command(&session, &keyword_api::Draft::new("  ", &[], false), None).unwrap_err(), keyword_api::NameError::Empty);
    assert_eq!(
        keyword_runtime::save_command(&session, &keyword_api::Draft::new("recent keywords", &[], false), None).unwrap_err(),
        keyword_api::NameError::BuiltIn
    );
    assert_eq!(
        keyword_runtime::save_command(&session, &keyword_api::Draft::new("travel", &[], false), None).unwrap_err(),
        keyword_api::NameError::Duplicate("travel".into())
    );
}

#[test]
fn lightroom_destination_runtime_uses_session_context() {
    let temp = TempDir::new("lightroom");
    let library = temp.0.join("Library");
    let mut session = Session::new().with_fs();
    session.open_library(&library, false).unwrap();
    assert!(lightroom_runtime::on_disk(&session));
    assert_eq!(lightroom_runtime::library_photos(&session), 0);
    assert_eq!(lightroom_runtime::library_dir(&session), Some(library.clone()));
    assert_eq!(lightroom_runtime::default_location(&session), Some(temp.0.clone()));
    assert_eq!(lightroom_runtime::decide(lightroom_api::ImportSetting::Ask, &session, None), lightroom_api::Plan::Ask { new_library: false });
    assert_eq!(
        lightroom_runtime::decide(lightroom_api::ImportSetting::Ask, &session, Some(lightroom_api::Destination::Open)),
        lightroom_api::Plan::Merge
    );
    assert_eq!(
        lightroom_runtime::decide(lightroom_api::ImportSetting::Ask, &session, Some(lightroom_api::Destination::New)),
        lightroom_api::Plan::NewLibrary
    );
    assert_eq!(lightroom_runtime::decide(lightroom_api::ImportSetting::AlwaysMerge, &session, None), lightroom_api::Plan::Merge);

    let full = temp.0.join("Full");
    session.open_library(&full, true).unwrap();
    assert!(lightroom_runtime::library_photos(&session) > 0);
    assert_eq!(lightroom_runtime::library_dir(&session), Some(full));
    assert_eq!(lightroom_runtime::decide(lightroom_api::ImportSetting::Ask, &session, None), lightroom_api::Plan::Ask { new_library: true });
    let generation = session.library_generation();
    assert_eq!(lightroom_runtime::check_generation(generation, generation), Ok(()));
    assert_eq!(lightroom_runtime::check_generation(generation, generation.wrapping_add(1)), Err(lightroom_api::STALE_ERROR));
    let _ = session.close_library();

    let memory = Session::new();
    assert!(!lightroom_runtime::on_disk(&memory));
    assert_eq!(lightroom_runtime::decide(lightroom_api::ImportSetting::Ask, &memory, None), lightroom_api::Plan::Merge);
}

#[test]
fn lightroom_destination_runtime_parses_requests_and_resolves_locations_and_names() {
    let temp = TempDir::new("lightroom-paths");
    assert_eq!(lightroom_runtime::parse_request(&json!({})).unwrap(), lightroom_api::Request::default());
    assert_eq!(
        lightroom_runtime::parse_request(&json!({"into": null, "name": "Trips", "location": "/abs"})).unwrap(),
        lightroom_api::Request { into: None, name: Some("Trips".into()), location: Some("/abs".into()) }
    );
    assert_eq!(
        lightroom_runtime::parse_request(&json!({"into": "new", "name": "Trips", "location": "/abs"})).unwrap(),
        lightroom_api::Request { into: Some(lightroom_api::Destination::New), name: Some("Trips".into()), location: Some("/abs".into()) }
    );
    assert_eq!(lightroom_runtime::parse_request(&json!({"into": "open"})).unwrap().into, Some(lightroom_api::Destination::Open));
    for bad in [json!({"into": "elsewhere"}), json!({"into": 1}), json!({"name": 3}), json!({"location": ["a"]})] {
        let error = lightroom_runtime::parse_request(&bad).unwrap_err();
        assert!(error.starts_with("file.importLightroom:"), "{bad}: {error}");
    }

    let abs = temp.0.to_str().unwrap();
    assert_eq!(lightroom_runtime::resolve_location(Some(&format!("  {abs}  ")), None).unwrap(), temp.0);
    assert_eq!(lightroom_runtime::resolve_location(None, Some(temp.0.clone())).unwrap(), temp.0);
    assert!(lightroom_runtime::resolve_location(Some("relative/dir"), None).unwrap_err().contains("full folder path"));
    assert!(lightroom_runtime::resolve_location(Some("   "), None).unwrap_err().contains("choose where"));
    assert!(lightroom_runtime::resolve_location(None, None).unwrap_err().contains("no library is open on disk"));

    assert_eq!(lightroom_runtime::default_name("/x/Travel.lrcat", None, |_, _| PathBuf::new()), "Travel");
    assert_eq!(lightroom_runtime::default_name("/x/Backups/Travel.zip", None, |_, _| PathBuf::new()), "Travel");
    assert_eq!(lightroom_runtime::default_name("", None, |_, _| PathBuf::new()), "Lightroom Catalog");
    let probed = std::cell::Cell::new(false);
    let name = lightroom_runtime::default_name("/x/Travel.lrcat", Some(&temp.0), |location, stem| {
        probed.set(true);
        assert_eq!(location, temp.0);
        assert_eq!(stem, "Travel");
        location.join("Travel 2")
    });
    assert_eq!(name, "Travel 2");
    assert!(probed.get());
}

#[test]
fn lightroom_destination_runtime_builds_import_params() {
    let temp = TempDir::new("lightroom-params");
    let catalog = "/x/Travel.lrcat";
    let then = ["/x/Second.lrcat".to_string()];
    assert_eq!(
        lightroom_runtime::confirm_params(catalog, true, "Trips", "/dest", &then),
        json!({
            "path": catalog,
            "into": "new",
            "name": "Trips",
            "location": "/dest",
            "paths": [catalog, "/x/Second.lrcat"]
        })
    );
    assert_eq!(lightroom_runtime::confirm_params(catalog, false, "ignored", "/ignored", &[]), json!({"path": catalog, "into": "open"}));
    assert_eq!(lightroom_runtime::merge_params(catalog), json!({"path": catalog}));
    assert_eq!(lightroom_runtime::new_library_params(Path::new(&temp.0), "Trips"), json!({"path": temp.0.to_string_lossy(), "name": "Trips"}));
    assert_eq!(lightroom_api::ok_label_key(true), "Create Library and Import");
    assert_eq!(lightroom_api::ok_label_key(false), "Import");
}

#[test]
fn import_runtime_snapshots_candidates_and_initializes_review_selection() {
    let mut session = Session::with_demo();
    let deleted = session.catalog.photos().next().unwrap().id;
    session.execute("photo.delete", &json!({"ids": [deleted.0]})).unwrap();
    let album = session.execute("album.create", &json!({"name": "P7 Import Destination"})).unwrap()["id"].as_u64().unwrap();
    let candidates = vec![
        ImportCandidate {
            path: "browsed.png".into(),
            name: "browsed.png".into(),
            format: "PNG".into(),
            duplicate: Some("content".into()),
            existing: Some(deleted.0),
            local: true,
            ..Default::default()
        },
        ImportCandidate {
            path: "twin.png".into(),
            name: "twin.png".into(),
            format: "PNG".into(),
            duplicate: Some("content".into()),
            browsed_twin: Some("browsed.png".into()),
            ..Default::default()
        },
        ImportCandidate {
            path: "copy.png".into(),
            name: "copy.png".into(),
            format: "JPG".into(),
            duplicate: Some("content".into()),
            ..Default::default()
        },
        ImportCandidate {
            path: "kept.jpg".into(),
            name: "kept.jpg".into(),
            format: "JPG".into(),
            width: 640,
            height: 480,
            file_size: 1234,
            captured: Some("2024-05-06T07:08:09".into()),
            ..Default::default()
        },
    ];

    assert!(!import_runtime::candidate(&candidates[0]).in_trash);
    assert!(import_runtime::candidate_with_trash(&candidates[0], true).in_trash);
    let flags = import_runtime::trashed_flags(&session, &candidates);
    assert_eq!(flags, [true, false, false, false]);
    let snap = import_runtime::candidates(&candidates, &flags);
    assert_eq!((snap[0].path, snap[0].in_trash), ("browsed.png", true));
    assert_eq!((snap[3].width, snap[3].height, snap[3].file_size), (640, 480, 1234));
    assert_eq!(snap[3].captured, Some("2024-05-06T07:08:09"));
    assert_eq!(import_api::dup_counts(snap.iter().copied(), &flags, false), (0, 2, 1));

    let in_place = import_runtime::scan_state(&session, &candidates, false, Some(album));
    assert_eq!(in_place.album, Some(album));
    assert_eq!(in_place.selection.selected_paths(&snap), ["browsed.png", "kept.jpg"]);
    assert_eq!(in_place.selection.trashed, flags);

    let copied = import_runtime::scan_state(&session, &candidates, true, Some(u64::MAX));
    assert_eq!(copied.album, None, "an album that no longer exists is not offered");
    assert_eq!(copied.selection.selected_paths(&snap), ["twin.png", "kept.jpg"]);
    assert!(copied.selection.copy && !copied.selection.move_files);

    let other = Session::new();
    assert!(import_runtime::in_library(&other, None));
    assert!(import_runtime::in_library(&other, Some(other.library_generation())));
    assert!(!import_runtime::in_library(&other, Some(session.library_generation())));
    assert!(import_runtime::check_library(&other, Some(other.library_generation())).is_ok());
    assert_eq!(import_runtime::check_library(&other, Some(session.library_generation())).unwrap_err(), import_runtime::STALE_LIBRARY);
}

#[test]
fn import_runtime_preflights_refuse_busy_states() {
    assert_eq!(import_runtime::sync_preflight(true), Err(import_runtime::Blocker::Synchronizing));
    assert_eq!(import_runtime::sync_preflight(false), Ok(()));
    assert_eq!(import_runtime::open_preflight(true, true), Err(import_runtime::Blocker::ScanRunning));
    assert_eq!(import_runtime::open_preflight(false, true), Err(import_runtime::Blocker::ReviewPending));
    assert_eq!(import_runtime::open_preflight(false, false), Ok(()));
    assert_eq!(import_runtime::browse_preflight(false, false), Ok(()));
    assert_eq!(import_runtime::browse_preflight(true, false), Err(import_runtime::Blocker::BrowseImportRunning));
    assert_eq!(import_runtime::browse_preflight(false, true), Err(import_runtime::Blocker::BrowseImportRunning));
    assert_eq!(import_runtime::start_preflight(false, true, true, false, false), Err(import_runtime::Blocker::LightroomImport));
    assert_eq!(import_runtime::start_preflight(false, false, false, false, false), Err(import_runtime::Blocker::StaleLibrary));
    assert_eq!(import_runtime::start_preflight(true, true, false, true, true), Err(import_runtime::Blocker::Synchronizing));
    assert_eq!(import_runtime::start_preflight(false, false, true, false, false), Ok(()));
    assert_eq!(import_runtime::start_preflight(false, false, true, true, false), Err(import_runtime::Blocker::ImportRunning));
    assert_eq!(import_runtime::start_preflight(false, false, true, false, true), Err(import_runtime::Blocker::ImportRunning));
    assert_eq!(import_runtime::start_paths_preflight(true, false, false, false), Err(import_runtime::Blocker::Synchronizing));
    assert_eq!(import_runtime::start_paths_preflight(false, false, true, false), Err(import_runtime::Blocker::ImportRunning));
    assert_eq!(import_runtime::start_paths_preflight(false, false, false, false), Ok(()));
}

#[test]
fn import_runtime_builds_options_and_example_paths() {
    let mut session = Session::with_demo();
    let album = session.execute("album.create", &json!({"name": "P7 Import Album"})).unwrap()["id"].as_u64().unwrap();
    session.execute("preset.saveRecipe", &json!({"name": "P7 Import Recipe", "recipe": [{"id": "light.exposure", "value": 0.4}]})).unwrap();
    session
        .metadata_presets
        .push(lightcraft_engine::cmd::metadata::MetadataPreset { name: "P7 Metadata Preset".into(), fields: json!({"copyright": "Ada"}) });
    let mut album_cache = AlbumChoices::default();
    let albums = import_runtime::albums(&session, &mut album_cache);
    assert!(albums.iter().any(|a| a.id == album && a.name == "P7 Import Album"));
    assert!(std::sync::Arc::ptr_eq(&albums, &import_runtime::albums(&session, &mut album_cache)));
    let mut preset_cache = PresetCache::default();
    let presets = import_runtime::presets(&mut preset_cache, &session);
    assert!(presets.entries.iter().any(|p| p.name == "P7 Import Recipe"));
    assert!(std::sync::Arc::ptr_eq(&presets, &import_runtime::presets(&mut preset_cache, &session)));
    assert_eq!(import_runtime::metadata_presets(&session), ["P7 Metadata Preset"]);
    assert!(import_runtime::recipe_options().iter().any(|control| control.id == "light.exposure"));
    assert!(import_runtime::template_help().tokens.iter().any(|token| token.tag == "{name}"));

    let mut draft = ImportDraft::default();
    assert!(!import_runtime::has_options(&draft));
    draft.keywords = " , ".into();
    assert!(!import_runtime::has_options(&draft));
    draft.keywords = "travel".into();
    assert!(import_runtime::has_options(&draft));
    draft.keywords.clear();
    draft.preset = "p7-preset".into();
    assert!(import_runtime::has_options(&draft));
    draft.preset.clear();
    draft.metadata_preset = "P7 Metadata Preset".into();
    assert!(import_runtime::has_options(&draft));

    let candidate = import_api::Candidate {
        path: "/source/photo.png",
        name: "photo.png",
        format: "PNG",
        width: 640,
        height: 480,
        captured: Some("2024-05-06T07:08:09"),
        ..Default::default()
    };
    let relative = "{date:%Y}/{date:%Y%m%d}";
    let destination = import_runtime::example_destination(&session, Some(candidate), "/photos/out/", "custom", relative, "frame-{seq}").unwrap();
    assert!(Path::new(&destination).starts_with("/photos/out"), "{destination}");
    assert!(destination.contains("2024/20240506") && destination.contains("frame-"), "{destination}");
    let backup = import_runtime::example_backup(&session, Some(candidate), "/backup/", "custom", relative, "frame-{seq}").unwrap();
    assert!(Path::new(&backup).starts_with("/backup"), "{backup}");
    assert_eq!(
        Path::new(&backup).strip_prefix("/backup").unwrap(),
        Path::new(&destination).strip_prefix("/photos/out").unwrap(),
        "the backup mirrors the destination's folders and name"
    );
    assert_eq!(import_runtime::example_backup(&session, Some(candidate), "   ", "custom", relative, "frame-{seq}"), None);
    assert_eq!(import_runtime::example_destination(&session, None, "/photos/out", "custom", relative, ""), None);
}

#[test]
fn import_runtime_start_task_accepts_engine_payloads_and_creates_no_album_on_refusal() {
    let mut session = Session::with_demo();
    let candidates = vec![
        ImportCandidate { path: "one.png".into(), name: "one.png".into(), format: "PNG".into(), ..Default::default() },
        ImportCandidate { path: "two.png".into(), name: "two.png".into(), format: "PNG".into(), ..Default::default() },
    ];
    let snap = import_runtime::candidates(&candidates, &[]);
    let mut selection = import_api::Selection::new(&snap);
    selection.checked[1] = false;
    let mut draft = ImportDraft {
        keywords: "travel, night".into(),
        recipe: BTreeMap::from([("light.exposure".into(), 0.5)]),
        new_album: "P7 Imported Photos".into(),
        ..Default::default()
    };
    let generation = session.library_generation();
    let before = session.catalog.albums().count();
    let task = import_runtime::start_task(&mut session, &candidates, &selection, &draft, Some(generation)).unwrap();
    assert_eq!(task.total, 1, "only the checked candidate is queued");
    assert_eq!(session.catalog.albums().count(), before + 1);
    let created = session.catalog.albums().find(|a| a.name == "P7 Imported Photos").unwrap().id.0;
    assert_eq!(task.params["album"].as_u64(), Some(created));
    assert_eq!(task.params["keywords"], json!(["travel", "night"]));
    assert_eq!(task.params["recipe"], json!([{"id": "light.exposure", "value": 0.5}]));
    let mut check = task.params.clone();
    check["paths"] = json!(["one.png"]);
    lightcraft_engine::cmd::library::import_params(&session, &check).expect("the engine accepts the reviewed payload");

    let stale_generation = session.library_generation();
    let mut other = Session::new();
    let albums = other.catalog.albums().count();
    assert_eq!(
        import_runtime::start_task(&mut other, &candidates, &selection, &draft, Some(stale_generation)).unwrap_err(),
        import_runtime::STALE_LIBRARY
    );
    assert_eq!(other.catalog.albums().count(), albums, "a stale review creates no album");

    draft.keywords = "travel*".into();
    draft.new_album = "P7 Refused Album".into();
    let albums = other.catalog.albums().count();
    let current_generation = other.library_generation();
    assert!(import_runtime::start_task(&mut other, &candidates, &selection, &draft, Some(current_generation)).is_err());
    assert_eq!(other.catalog.albums().count(), albums, "a refused import creates no album");
}

fn import_warning(path: &str, code: ImportWarningCode, profile: Option<&str>, mode: Option<ImportUprightMode>, fields: &[&str]) -> ImportWarning {
    ImportWarning {
        path: path.into(),
        code,
        profile: profile.map(str::to_owned),
        mode,
        fields: fields.iter().map(|field| (*field).to_owned()).collect(),
    }
}

#[test]
fn import_runtime_groups_xmp_warnings_and_caps_lines_and_fields() {
    let mut warnings = vec![
        import_warning("a.ARW", ImportWarningCode::CameraProfile, Some("Faithful"), None, &[]),
        import_warning("b.ARW", ImportWarningCode::CameraProfile, Some("Faithful"), None, &[]),
        import_warning("c.ARW", ImportWarningCode::UnmappedXmp, None, None, &["F10", "F02", "F09", "F01", "F08", "F03", "F07", "F04", "F06", "F05"]),
        import_warning("d.ARW", ImportWarningCode::UprightGeometry, None, Some(ImportUprightMode::Off), &[]),
        import_warning("e.ARW", ImportWarningCode::UprightGeometry, None, Some(ImportUprightMode::Guided), &[]),
    ];
    for i in 0..7 {
        warnings.push(import_warning("p.ARW", ImportWarningCode::CameraProfile, Some(&format!("P{i}")), None, &[]));
    }
    let summary = import_runtime::warning_summary(&warnings);
    assert_eq!(summary.total, warnings.len());
    assert_eq!(summary.lines.len(), import_api::MAX_WARNING_LINES);
    assert_eq!(summary.more, 4);
    assert_eq!(
        summary.lines.iter().map(|line| (line.warning.code, line.warning.profile.as_deref(), line.count)).take(3).collect::<Vec<_>>(),
        [
            (import_api::WarningCode::CameraProfile, Some("Faithful"), 2),
            (import_api::WarningCode::UnmappedXmp, None, 1),
            (import_api::WarningCode::UprightGeometry, None, 2),
        ]
    );
    let (fields, omitted) = import_api::warning_fields(&summary.lines[1].warning.fields);
    assert_eq!((fields.len(), omitted), (import_api::MAX_WARNING_FIELDS, 2));
    assert!(fields.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(summary.lines[0].warning.profile.as_deref(), Some("Faithful"));
    assert_eq!(summary.lines[3].warning.profile.as_deref(), Some("P0"), "first-seen group order survives the cap");
    assert_eq!(import_runtime::warning_summary(&[]), import_api::WarningSummary { total: 0, lines: Vec::new(), more: 0 });
}

mod confirm_dialog_planning {
    use super::*;
    use lightcraft_engine::catalog::{Album, AlbumId, Catalog, ColorLabel, Filter};
    use lightcraft_engine::cmd::mask_effects::MaskEffect;
    use lightcraft_engine::export::Resize;
    use lightcraft_workspace_api::dialogs::common::{
        ALBUM_CYCLE_REASON, ALBUM_EDITING_REASON, CaptureMode, CaptureTimeDraft, KeywordTagDraft, LightroomImportMode, NewAlbumDraft,
    };
    use lightcraft_workspace_api::edit::Transfer;
    use lightcraft_workspace_runtime::dialogs::confirm::{self, ConfirmError, KeywordFollow, TextPromptRequest};

    fn prompt<'a>(value: &'a str, command: &'a str, params: &'a Value, key: &'a str) -> TextPromptRequest<'a> {
        TextPromptRequest { value, command, params, key, scope: None }
    }

    #[test]
    fn album_and_prompt_plans_keep_unchanged_names_and_reject_stale_libraries() {
        let session = Session::with_demo();
        let generation = session.library_generation();

        let album = confirm::new_album(&NewAlbumDraft {
            name: "Trip".into(),
            folder: false,
            parent: Some(7),
            include_selected: true,
            ids: Some(vec![4, 5]),
            selected: 2,
        });
        assert_eq!(album.commands.len(), 1);
        assert_eq!(album.commands[0].0, "album.create");
        assert_eq!(album.commands[0].1, json!({"name": "Trip", "folder": false, "addSelected": true, "parent": 7, "ids": [4, 5]}));
        let folder_album = confirm::new_album(&NewAlbumDraft {
            name: "Folder".into(),
            folder: true,
            include_selected: true,
            ids: Some(vec![4]),
            ..Default::default()
        });
        assert_eq!(folder_album.commands[0].1["addSelected"], false);
        assert!(folder_album.commands[0].1.get("ids").is_none(), "a folder never binds pin photos as album members");
        assert_eq!(confirm::rename_album(9, "Renamed").commands, [("album.rename".into(), json!({"id": 9, "name": "Renamed"}))]);

        let folder_params = json!({"path": "/photos/Trip/"});
        assert!(
            confirm::text_prompt(&session, &prompt("Trip", "folder.rename", &folder_params, "name")).unwrap().commands.is_empty(),
            "confirming a folder's own name renames nothing"
        );
        let renamed = confirm::text_prompt(&session, &prompt(" Holiday ", "folder.rename", &folder_params, "name")).unwrap();
        assert_eq!(renamed.commands, [("folder.rename".into(), json!({"path": "/photos/Trip/", "name": "Holiday"}))]);

        let current_group = json!({"name": "Old", "library": generation});
        let stale_group = json!({"name": "Old", "library": generation.wrapping_add(1)});
        assert!(
            confirm::text_prompt(&session, &prompt("Old", "preset.renameGroup", &current_group, "to")).unwrap().commands.is_empty(),
            "confirming a group's exact name renames nothing"
        );
        let stale = confirm::text_prompt(&session, &prompt("New", "preset.renameGroup", &stale_group, "to")).unwrap_err();
        assert!(matches!(stale, ConfirmError::Key(message) if message.contains("Another library")), "{stale:?}");
        let renamed_group = confirm::text_prompt(&session, &prompt(" New ", "preset.renameGroup", &current_group, "to")).unwrap();
        assert_eq!(renamed_group.commands, [("preset.renameGroup".into(), json!({"name": "Old", "to": "New"}))]);

        let options = engine_export::ExportOptions::default();
        let resize = Resize::long_edge(1600);
        let ids = [1_u64, 2];
        let stale_export = confirm::export(&options, false, &resize, 0, "/out", Some((generation.wrapping_add(1), &ids)), generation).unwrap_err();
        assert!(matches!(stale_export, ConfirmError::Key(message) if message.contains("Another library")), "{stale_export:?}");
        let export = confirm::export(&options, false, &resize, 0, "/out", Some((generation, &ids)), generation).unwrap();
        assert_eq!(export.commands[0].0, "app.export");
        assert_eq!(export.commands[0].1["ids"], json!([1, 2]));
        assert_eq!(export.commands[0].1["dir"], "/out");
        assert_eq!(export.commands[0].1["background"], true);
    }

    fn capture_time_plans() {
        let session = Session::with_demo();
        let active = session.active().unwrap();

        let set = CaptureTimeDraft { mode: "set".into(), time: "2026-09-30 14:05:00".into(), each: true, ..Default::default() };
        assert_eq!(set.mode(), CaptureMode::Set);
        assert_eq!(confirm::capture_time(&set).commands, [("photo.setCaptureTime".into(), json!({"time": "2026-09-30 14:05:00", "each": true}))]);
        let shift = CaptureTimeDraft { mode: "shift".into(), days: 1, hours: -2, minutes: 15, ..Default::default() };
        assert_eq!(shift.mode(), CaptureMode::Shift);
        assert_eq!(confirm::capture_time(&shift).commands, [("photo.setCaptureTime".into(), json!({"shift": 80_100}))]);
        let zone = CaptureTimeDraft { mode: "zone".into(), zone: -3.5, ..Default::default() };
        assert_eq!(zone.mode(), CaptureMode::Zone);
        assert_eq!(confirm::capture_time(&zone).commands, [("photo.setCaptureTime".into(), json!({"hours": -3.5}))]);

        let snapshot = confirm::capture_time_snapshot(&session, &CaptureTimeDraft { mode: "shift".into(), days: 1, ..Default::default() });
        assert_eq!(snapshot.selected, session.selected().len());
        let preview = snapshot.preview.expect("the active demo photo has a preview");
        assert_eq!(preview.name, session.catalog.photo(active).unwrap().file_name);
        assert!(!preview.unreadable);
        assert!(preview.after.is_some_and(|after| after != preview.current), "a one-day shift changes the shown capture time");
    }

    fn keyword_plans() {
        let create = confirm::keyword_tag(
            &KeywordTagDraft {
                name: "Travel".into(),
                parent: Some("Places".into()),
                inside: true,
                synonyms: " sun, , sea ".into(),
                include_on_export: true,
                add_to_selected: true,
                ..Default::default()
            },
            true,
        );
        assert_eq!(create.plan.commands[0].0, "keyword.create");
        assert_eq!(create.plan.commands[0].1["synonyms"], json!(["sun", "sea"]));
        assert_eq!(create.plan.commands[0].1["parent"], json!("Places"));
        assert!(create.plan.commands[0].1["addToSelected"].as_bool().unwrap());
        assert!(create.reveal && create.follow.is_none());
        let edit =
            confirm::keyword_tag(&KeywordTagDraft { editing: Some("Places|Travel".into()), name: " Trip ".into(), ..Default::default() }, true);
        assert_eq!(edit.plan.commands[0].0, "keyword.edit");
        assert_eq!(edit.follow, Some(KeywordFollow { from: "Places|Travel".into(), to: "Places|Trip".into() }));
        assert!(!edit.reveal);
        assert_eq!(confirm::rename_keyword("old", "new").commands[0].0, "keyword.rename");
        assert_eq!(confirm::delete_keyword("old").commands[0], ("keyword.delete".into(), json!({"keyword": "old"})));
        assert_eq!(confirm::move_keyword("Places|Travel", Some("World")).follow.to, "World|Travel");
    }

    fn label_and_preset_plans() {
        let mut session = Session::with_demo();
        let names: Vec<String> = [" Keep ", "", "  ", "Approved", "Print"].map(str::to_owned).to_vec();
        let labels = confirm::label_names(&names, " Studio ");
        assert_eq!(labels.commands.len(), 2);
        assert_eq!(labels.commands[0].0, "label.setNames");
        assert_eq!(labels.commands[0].1["names"], json!({"red": "Keep", "yellow": null, "green": null, "blue": "Approved", "purple": "Print"}));
        assert_eq!(labels.commands[1], ("label.saveSet".into(), json!({"name": "Studio"})));
        assert_eq!(confirm::label_names(&names, "  ").commands.len(), 1, "an empty set name skips saving a set");
        for (command, params) in &labels.commands {
            session.execute(command, params).unwrap();
        }
        assert_eq!(session.catalog.custom_label_name(ColorLabel::Red), Some("Keep"));
        assert!(session.label_sets.iter().any(|set| set.name == "Studio"));
        assert!(confirm::label_sets(&session).iter().any(|set| set.name == "Colors"));

        let preset = confirm::create_preset("  ", "  ", &["light".into()]);
        assert_eq!(preset.commands[0].0, "preset.create");
        assert_eq!(preset.commands[0].1["name"], "My Preset");
        assert_eq!(preset.commands[0].1["group"], "User Presets");
    }

    fn transfer_plans() {
        let copy = confirm::settings_transfer(Transfer::Copy, &["masks".into()], true);
        assert_eq!(copy.commands, [("develop.copy".into(), json!({"groups": ["masks"]}))]);
        let paste = confirm::settings_transfer(Transfer::Paste, &["masks".into()], true);
        assert_eq!(paste.commands[0].0, "develop.paste");
        assert_eq!(paste.commands[0].1["localMode"], "replace");
        let sync = confirm::settings_transfer(Transfer::Sync, &["light".into()], false);
        assert_eq!(sync.commands, [("develop.sync".into(), json!({"groups": ["light"]}))]);
    }

    #[test]
    fn capture_keyword_label_preset_and_transfer_plans_build_engine_commands() {
        capture_time_plans();
        keyword_plans();
        label_and_preset_plans();
        transfer_plans();
    }

    #[test]
    fn album_entries_block_editing_and_cycles_and_snapshots_follow_live_state() {
        let mut session = Session::with_demo();
        // Saved libraries can hold smart albums that test each other; the picker must still block a loop.
        let mut catalog = Catalog::new();
        let beta_rules: Filter = serde_json::from_value(json!({"ruleSet": {"rules": [{"field": "album", "op": "is", "value": 2}]}})).unwrap();
        catalog.apply(Op::AddAlbum { album: Album { folder: true, ..Album::new(AlbumId(1), "Folder") } }).unwrap();
        catalog.apply(Op::AddAlbum { album: Album { smart: Some(Box::new(Filter::default())), ..Album::new(AlbumId(2), "Alpha") } }).unwrap();
        catalog.apply(Op::AddAlbum { album: Album { smart: Some(Box::new(beta_rules)), ..Album::new(AlbumId(3), "Beta") } }).unwrap();
        let entries = confirm::album_entries(&catalog, Some(2));
        let editing = entries.iter().find(|entry| entry.id == 2).unwrap();
        assert_eq!(editing.blocked.as_deref(), Some(ALBUM_EDITING_REASON));
        let cycling = entries.iter().find(|entry| entry.id == 3).unwrap();
        assert_eq!(cycling.blocked.as_deref(), Some(ALBUM_CYCLE_REASON));
        let folder = entries.iter().find(|entry| entry.folder).unwrap();
        assert!(folder.blocked.is_none(), "a folder is not an album-rule target");
        assert!(confirm::album_entries(&catalog, None).iter().all(|entry| entry.blocked.is_none()));

        let rows = json!({
            "exif": [
                {"group": "Camera", "name": "Model", "value": "X100"},
                {"group": "Exposure", "name": "ISO", "value": "200"}
            ],
            "xmp": [{"name": "Creator", "value": "Ada"}],
            "note": "No metadata"
        });
        let metadata = confirm::all_metadata_snapshot("All Metadata", &rows, "x100");
        assert_eq!(metadata.title, "All Metadata");
        assert_eq!(metadata.search, "x100");
        assert_eq!((metadata.exif.len(), metadata.xmp.len()), (2, 1));
        assert_eq!(metadata.groups("x100").len(), 1);
        assert_eq!(metadata.groups("x100")[0].rows, [("Model".into(), "X100".into())]);
        let empty = confirm::all_metadata_snapshot("All Metadata", &json!({}), "");
        assert_eq!(empty.note, "No metadata found");
        assert!(empty.exif.is_empty() && empty.xmp.is_empty());

        assert!(confirm::lens_database_snapshot().size_mb >= 1);
        let catalog = confirm::lightroom_catalog_snapshot("/photos", Some("/photos/cat.lrcat"), LightroomImportMode::Ask, true);
        assert_eq!(catalog.catalog.as_deref(), Some("/photos/cat.lrcat"));
        assert!(catalog.asks_destination);
        assert!(!confirm::lightroom_catalog_snapshot("/photos", None, LightroomImportMode::Ask, false).asks_destination);
        assert!(!confirm::lightroom_catalog_snapshot("/photos", None, LightroomImportMode::AlwaysMerge, true).asks_destination);

        session.mask_effects.push(MaskEffect { name: "Glow".into(), group: "Looks".into(), favorite: true, ..Default::default() });
        let effects = confirm::manage_effects_snapshot(&session, true);
        assert_eq!(effects.total, 1);
        assert!(effects.export_enabled);
        let glow = effects.entry("Glow").expect("the live effect appears in the snapshot");
        assert_eq!(glow.group, "Looks");
        assert!(glow.favorite);
        assert!(effects.contains("Glow"));
    }
}
