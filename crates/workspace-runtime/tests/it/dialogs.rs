//! Core dialog models: export options/payloads, slideshow export, rename plans, and culling.

use lightcraft_engine::{
    Session,
    catalog::{Op, PhotoId},
    export as engine_export,
    rename::RenamePlan,
    slideshow_export as engine_slideshow,
};
use lightcraft_workspace_api::dialogs::{
    cull::{self as cull_api, CullSettings},
    export as api, merge as merge_api, rename as rename_api, rules_editor as rules_api, slideshow_export as slideshow_api,
};
use lightcraft_workspace_runtime::{
    delivery::ExportRows,
    dialogs::{cull, export, merge as merge_runtime, rename, rules_editor as rules_runtime, slideshow_export},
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
