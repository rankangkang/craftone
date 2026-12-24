//! Settings read models, search indexing, preference adaptation and validation.

use lightcraft_engine::Session;
use lightcraft_engine::agent_settings::{AgentSettings as EngineAgentSettings, WhenAppClosed as EngineWhenAppClosed};
use lightcraft_engine::catalog::{MediaKind, Op, Photo, Source};
use lightcraft_engine::cmd::metadata::MetadataPreset;
use lightcraft_engine::import::CameraDefault as EngineCameraDefault;
use lightcraft_workspace_api::settings::{
    ARCGIS_SIGN_UP, AgentAction, AgentSettings, AgentsSettings, AiMaskRunOn, AiMasksSettings, Anchor, AppearanceAction, AppearanceMode,
    AppearanceSettings, AutoImportError, CACHE_SIZES, DisplayAction, DisplayKind, DrawnPage, EditFile, FORGET_LOCAL_DAYS, GeneralAction,
    GeneralSettings, GridBadges, HOT_PIXEL_LIMIT_DEFAULT, HOT_PIXEL_LIMITS, ImportAction, ImportSettings, InfoOverlay, InterfaceAction,
    InterfaceSettings, LanguageOption, LaunchLibrary, LayoutAction, LayoutSliderKey, LensDatabase, LibraryAction, LibraryLaunch, LightroomImport,
    LoupeAction, LoupeInfo, LoupeInfoField, LoupeSettings, MAP_DOCS, MAX_TEXTS, MAX_ZOOM_ERROR, MEMORY_LIMITS_MB, MapAction, MapCacheInfo,
    MapSettings, OverlayAction, OverlayEdit, OverlaySettings, PREP_AHEAD_DEVELOP, PREP_AHEAD_LIBRARY, PREVIEW_LIMITS, PerformanceAction,
    PerformanceSettings, PlateField, PlaybackAction, PlaybackKey, PlaybackSettings, PrepChange, PrepMode, PrepScope, RecentLibrary, RegionFrame,
    Section, SlideAspect, SlideSettings, SlideTitle, SlideshowExportFormat, SlideshowLook, SmartPreviewExisting, StarsField, StartupView,
    SwitchBlockers, SystemTheme, TemplateAction, TextChange, TextOverlay, ThemeId, TitleAction, TitleContent, TitleSettings, ValueStep,
    WatermarkField, WhenAppClosed, XmpNaming,
};
use lightcraft_workspace_runtime::settings::{self, DisplayProfileRequest, RECENT_LIMIT, SectionIndex};
use serde_json::json;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

fn section(tab: &'static str, name: &str, texts: &[&str]) -> Section {
    Section { tab, tab_name: "Tab".into(), name: name.into(), texts: texts.iter().map(|text| (*text).to_owned()).collect() }
}

#[test]
fn indexed_pages_become_ordered_sections_under_their_headings() {
    let pages = [
        DrawnPage {
            tab: "import",
            tab_name: "Import".into(),
            headings: vec![(10.0, "Raw defaults".into()), (100.0, "XMP sidecars".into()), (200.0, "Unused".into())],
            texts: vec![
                (5.0, "Intro text".into()),
                (10.0, "Raw defaults".into()),
                (20.0, "Camera default".into()),
                (100.5, "XMP sidecars".into()),
                (110.0, "Write sidecar files".into()),
                (130.0, "   ".into()),
            ],
        },
        DrawnPage {
            tab: "display",
            tab_name: "Display".into(),
            headings: vec![(12.0, "Monitor profile".into())],
            texts: vec![(15.0, "None (sRGB)".into())],
        },
    ];
    let sections = settings::index_pages(&pages);
    assert_eq!(sections.len(), 4, "empty trailing sections are left out: {sections:?}");
    assert_eq!(
        sections.iter().map(|s| (s.tab, s.name.as_str())).collect::<Vec<_>>(),
        [("import", ""), ("import", "Raw defaults"), ("import", "XMP sidecars"), ("display", "Monitor profile"),]
    );
    assert_eq!(sections[0].texts, ["Intro text"]);
    assert_eq!(sections[1].texts, ["Raw defaults", "Camera default"]);
    assert_eq!(sections[2].texts, ["XMP sidecars", "Write sidecar files"]);

    assert_eq!(settings::search(&sections, "import sidecar").len(), 1);
    assert_eq!(settings::search(&sections, "import sidecar")[0].name, "XMP sidecars");
    assert_eq!(settings::search(&sections, "intro")[0].name, "");
    assert!(settings::search(&sections, "sidecar display").is_empty(), "every word must be in the section");
    assert!(settings::search(&sections, "zebra").is_empty());
}

#[test]
fn section_index_rebuilds_only_when_its_source_key_changes_or_is_cleared() {
    let sections = vec![section("import", "XMP sidecars", &["Write sidecars"])];
    let mut builds = 0;
    let mut index = SectionIndex::default();
    let first = index.refresh("en|/one", || {
        builds += 1;
        sections.clone()
    });
    assert_eq!(builds, 1);
    assert_eq!(index.sections(), first.as_slice());
    let again = index.refresh("en|/one", || {
        builds += 1;
        Vec::new()
    });
    assert_eq!(builds, 1, "same key reuses the cached sections");
    assert_eq!(again, first);
    index.refresh("de|/one", || {
        builds += 1;
        sections.clone()
    });
    assert_eq!(builds, 2);
    assert_eq!(index.found("write").len(), 1);
    index.clear();
    index.refresh("de|/one", || {
        builds += 1;
        Vec::new()
    });
    assert_eq!(builds, 3, "cleared sections are rebuilt even for the same key");
    assert!(index.sections().is_empty());
    let fresh = SectionIndex::new(sections.clone());
    assert_eq!(fresh.sections(), sections.as_slice());
}

fn general_settings() -> GeneralSettings {
    GeneralSettings {
        languages: vec![LanguageOption { code: "en".into(), name: "English".into() }, LanguageOption { code: "de".into(), name: "Deutsch".into() }],
        language: "en".into(),
        library: LibraryLaunch { location: "/photos".into(), can_pick_folder: true, at_launch: LaunchLibrary::Last },
        lightroom_import: LightroomImport::Ask,
        startup_view: StartupView::Last,
        show_update_check: true,
        check_for_updates_at_start: false,
        auto_advance: true,
        confirm_delete: true,
        ask_before_move: true,
        close_dialogs_outside: false,
        photocraft_path: String::new(),
        photocraft_file: EditFile::default(),
        external_editor: String::new(),
        external_file: EditFile::default(),
        lens_database: Some(LensDatabase { status: "installed".into(), can_download: true, offer: true }),
    }
}

#[test]
fn general_actions_validate_adapt_commands_and_update_preferences() {
    let mut state = general_settings();
    assert_eq!(settings::general_command(&state, &GeneralAction::OpenLibrary).unwrap().unwrap().0, "app.openLibrary");
    assert_eq!(settings::general_command(&state, &GeneralAction::NewLibrary).unwrap().unwrap().0, "app.newLibrary");
    assert!(settings::general_command(&state, &GeneralAction::SetAutoAdvance(false)).unwrap().is_none());
    assert!(settings::validate_general_action(&state, &GeneralAction::SetLanguage("zz".into())).is_err());
    assert!(settings::validate_general_action(&state, &GeneralAction::SetPhotocraftFile(EditFile { bit_depth: 12, ..Default::default() })).is_err());
    assert!(settings::validate_general_action(&state, &GeneralAction::DownloadLensDatabase).is_ok());
    let unavailable = GeneralSettings { lens_database: None, ..general_settings() };
    assert!(settings::validate_general_action(&unavailable, &GeneralAction::SetLensOffer(false)).is_err());
    assert!(settings::validate_general_action(&unavailable, &GeneralAction::DownloadLensDatabase).is_err());

    assert!(settings::apply_general_action(&mut state, &GeneralAction::SetLanguage("de".into())).unwrap());
    assert_eq!(state.language, "de");
    assert!(settings::apply_general_action(&mut state, &GeneralAction::SetAutoAdvance(false)).unwrap());
    assert!(!state.auto_advance);
    assert!(!settings::apply_general_action(&mut state, &GeneralAction::SetAutoAdvance(false)).unwrap(), "unchanged action is not a change");
    assert!(settings::apply_general_action(&mut state, &GeneralAction::SetLensOffer(false)).unwrap());
    assert_eq!(state.lens_database.as_ref().map(|lens| lens.offer), Some(false));
    assert!(!settings::apply_general_action(&mut state, &GeneralAction::OpenLibrary).unwrap(), "IO action stays for the host");
    assert!(!settings::apply_general_action(&mut state, &GeneralAction::DownloadLensDatabase).unwrap());
}

#[test]
fn appearance_validation_and_preferences_follow_mode_and_system_theme() {
    let mut state = AppearanceSettings::default();
    assert!(settings::validate_appearance_action(&state, &AppearanceAction::SetLightTheme(ThemeId::Charcoal)).is_err());
    assert!(settings::validate_appearance_action(&state, &AppearanceAction::SetDarkTheme(ThemeId::Silver)).is_err());
    assert!(settings::validate_appearance_action(&state, &AppearanceAction::SetLightTheme(ThemeId::Paper)).is_ok());

    assert!(settings::apply_appearance_action(&mut state, &AppearanceAction::SetMode(AppearanceMode::Auto)).unwrap());
    state.system = SystemTheme::Light;
    assert_eq!(state.active_theme(), state.light_theme);
    state.system = SystemTheme::Dark;
    assert_eq!(state.active_theme(), state.dark_theme);
    assert!(settings::apply_appearance_action(&mut state, &AppearanceAction::ToggleFavorite(ThemeId::Paper)).unwrap());
    assert!(state.favorites.contains(&"paper".into()));
    assert!(settings::apply_appearance_action(&mut state, &AppearanceAction::ToggleFavorite(ThemeId::Paper)).unwrap());
    assert!(!state.favorites.contains(&"paper".into()));
    assert!(settings::apply_appearance_action(&mut state, &AppearanceAction::ToggleFavorite(ThemeId::Paper)).unwrap());
    assert!(state.favorites.contains(&"paper".into()));
}

fn interface_settings() -> InterfaceSettings {
    InterfaceSettings {
        reduce_motion: false,
        reduce_motion_override: false,
        reduce_motion_system_available: true,
        film_names: false,
        film_badges: true,
        grid_badges: GridBadges::Auto,
        show_filenames: false,
        keyword_chips: lightcraft_workspace_api::settings::KeywordChips::Paths,
        navigator: true,
        info_overlay: InfoOverlay::Off,
        temp_scale: lightcraft_workspace_api::settings::TempScale::Standard,
    }
}

#[test]
fn interface_actions_update_motion_and_presentation_preferences() {
    let mut state = interface_settings();
    assert!(settings::apply_interface_action(&mut state, &InterfaceAction::SetReduceMotion(true)).unwrap());
    assert!(state.reduce_motion && state.reduce_motion_override);
    assert!(settings::apply_interface_action(&mut state, &InterfaceAction::FollowSystemReduceMotion).unwrap());
    assert!(!state.reduce_motion_override);
    assert!(settings::apply_interface_action(&mut state, &InterfaceAction::SetGridBadges(GridBadges::Never)).unwrap());
    assert_eq!(state.grid_badges, GridBadges::Never);
    assert!(settings::apply_interface_action(&mut state, &InterfaceAction::SetFilmNames(true)).unwrap());
    assert!(state.film_names);
    assert!(settings::apply_interface_action(&mut state, &InterfaceAction::SetInfoOverlay(InfoOverlay::Exposure)).unwrap());
    assert_eq!(state.info_overlay, InfoOverlay::Exposure);

    state.reduce_motion_system_available = false;
    assert!(settings::apply_interface_action(&mut state, &InterfaceAction::FollowSystemReduceMotion).is_err());
}

#[test]
fn display_profiles_validate_parse_and_adapt_selection_actions() {
    let describe = json!({
        "path": "/profiles/p3.icc",
        "description": "Display P3",
        "kind": "matrix",
        "primaries": {"red": [0.68, 0.32], "green": [0.265, 0.69], "blue": [0.15, 0.06]},
    });
    let info = settings::display_profile_info(&describe, false).unwrap();
    assert_eq!(info.description, "Display P3");
    assert_eq!(info.kind, DisplayKind::MatrixTrc);
    assert_eq!(info.primaries[1], [0.265, 0.69]);
    let mut wrong_kind = describe.clone();
    wrong_kind["kind"] = json!("curved");
    assert!(settings::display_profile_info(&wrong_kind, false).is_err());
    let mut wrong_primary = describe.clone();
    wrong_primary["primaries"] = json!({"red": [0.1, 0.2], "green": [0.1, 0.2], "blue": ["x", 0.2]});
    assert!(settings::display_profile_info(&wrong_primary, false).is_err());
    assert!(settings::display_profile_info(&json!({"kind": "matrix", "primaries": {}}), false).is_err());

    let mut screen = describe.clone();
    screen["screen"] = json!(true);
    let mut state = settings::display_settings(Some(&screen), "/profiles/p3.icc", Some("diagnostic"), true, true, true).unwrap();
    assert!(state.profile.as_ref().is_some_and(|profile| profile.is_screen));
    assert_eq!(state.error.as_deref(), Some("diagnostic"));
    assert!(state.can_pick && state.has_screen_profile && state.linux_profile_hint);

    assert_eq!(settings::parse_display_profile_request(&json!({})).unwrap(), DisplayProfileRequest::Query);
    assert_eq!(settings::parse_display_profile_request(&json!({"path": null})).unwrap(), DisplayProfileRequest::Set(String::new()));
    assert_eq!(
        settings::parse_display_profile_request(&json!({"path": "  /profiles/p3.icc  "})).unwrap(),
        DisplayProfileRequest::Set("/profiles/p3.icc".into())
    );
    assert!(settings::parse_display_profile_request(&json!({"path": 3})).is_err());
    assert!(settings::display_command(DisplayAction::ChooseProfile).unwrap().is_none());

    assert!(settings::apply_display_action(&mut state, &DisplayAction::ClearProfile).unwrap());
    assert!(state.selected_profile.is_empty());
    assert!(settings::validate_display_action(&state, &DisplayAction::ClearProfile).is_err());
    state.can_pick = false;
    assert!(settings::validate_display_action(&state, &DisplayAction::ChooseProfile).is_err());
    assert!(settings::display_settings(Some(&describe), "", None, true, false, false).is_ok());
    assert!(settings::display_settings(Some(&json!({"description": "missing kind"})), "", None, true, false, false).is_err());
}

#[test]
fn loupe_view_options_actions_update_fields_and_messages() {
    let mut state = LoupeSettings { info_overlay: InfoOverlay::Off, info: LoupeInfo::default(), messages: true };
    assert!(settings::apply_loupe_action(&mut state, &LoupeAction::SetInfoOverlay(InfoOverlay::Basic)).unwrap());
    assert_eq!(state.info_overlay, InfoOverlay::Basic);
    let info1 = [LoupeInfoField::FileName, LoupeInfoField::Camera, LoupeInfoField::None];
    assert!(settings::apply_loupe_action(&mut state, &LoupeAction::SetInfo1(info1)).unwrap());
    assert_eq!(state.info.info1, info1);
    let info2 = [LoupeInfoField::Exposure, LoupeInfoField::Lens, LoupeInfoField::Dimensions];
    assert!(settings::apply_loupe_action(&mut state, &LoupeAction::SetInfo2(info2)).unwrap());
    assert_eq!(state.info.info2, info2);
    assert!(settings::apply_loupe_action(&mut state, &LoupeAction::SetBriefly(InfoOverlay::Exposure)).unwrap());
    assert_eq!(state.info.briefly, InfoOverlay::Exposure);
    assert!(settings::apply_loupe_action(&mut state, &LoupeAction::SetMessages(false)).unwrap());
    assert!(!state.messages);
    assert!(!settings::apply_loupe_action(&mut state, &LoupeAction::SetMessages(false)).unwrap());
}

#[test]
fn library_names_recent_lists_and_switch_blockers_are_validated_and_adapted() {
    assert_eq!(settings::validate_library_name("  Trip  ").unwrap(), "Trip");
    for bad in ["", "   ", ".", "..", "Trip.", "Trip. ", "a/b", "a\\b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "li\nne"] {
        assert!(settings::validate_library_name(bad).is_err(), "{bad:?} must be refused");
    }
    let error = settings::validate_library_name(" bad/ ").unwrap_err();
    assert!(error.contains("\" bad/ \""), "the error names what was typed: {error}");
    assert_eq!(settings::library_name(Path::new("/photos/Trip")), "Trip");

    let mut recent = Vec::new();
    for i in 0..(RECENT_LIMIT + 3) {
        settings::remember_library(&mut recent, &format!("/photos/{i}"));
    }
    assert_eq!(recent.len(), RECENT_LIMIT);
    assert_eq!(recent[0], format!("/photos/{}", RECENT_LIMIT + 2));
    settings::remember_library(&mut recent, "/photos/4");
    assert_eq!(recent[0], "/photos/4");
    assert_eq!(recent.iter().filter(|path| *path == "/photos/4").count(), 1);
    assert!(settings::forget_library(&mut recent, "/photos/4"));
    assert!(!settings::forget_library(&mut recent, "/photos/4"));

    assert!(settings::can_switch_library(SwitchBlockers::default()).is_ok());
    for (blockers, part) in [
        (SwitchBlockers { lightroom_import: true, ..Default::default() }, "Lightroom"),
        (SwitchBlockers { import_or_scan: true, ..Default::default() }, "import"),
        (SwitchBlockers { moving_folder: true, ..Default::default() }, "Move Folder"),
        (SwitchBlockers { waiting_import: true, ..Default::default() }, "waiting"),
    ] {
        let error = settings::can_switch_library(blockers).unwrap_err();
        assert!(error.contains(part), "{blockers:?}: {error}");
    }
}

#[test]
fn recent_library_requests_rows_and_commands_are_adapted() {
    assert_eq!(settings::recent_libraries_request(&json!({})).unwrap(), (None, false));
    assert_eq!(settings::recent_libraries_request(&json!({"remove": "/photos/1", "clear": true})).unwrap(), (Some("/photos/1".into()), true));
    assert!(settings::recent_libraries_request(&json!({"remove": 4})).is_err());
    let row: RecentLibrary = settings::recent_library_row("/photos/Trip", Some(true), false, true, Some("2026-12-20T08:00:00Z".into()));
    assert_eq!(row.name, "Trip");
    assert_eq!(row.exists, Some(true));
    assert!(row.open && !row.checking);
    assert_eq!(row.last_opened.as_deref(), Some("2026-12-20T08:00:00Z"));

    assert_eq!(settings::library_command(&LibraryAction::Open).unwrap().unwrap().0, "app.openLibrary");
    assert_eq!(settings::library_command(&LibraryAction::OpenPath("/photos/Trip".into())).unwrap().unwrap().1, json!({"path": "/photos/Trip"}));
    assert_eq!(settings::library_command(&LibraryAction::Forget("/photos/Trip".into())).unwrap().unwrap().1, json!({"remove": "/photos/Trip"}));
    assert_eq!(settings::library_command(&LibraryAction::ClearRecent).unwrap().unwrap().1, json!({"clear": true}));
    assert_eq!(settings::library_command(&LibraryAction::Backup).unwrap().unwrap().0, "file.backupLibrary");
    assert_eq!(settings::library_command(&LibraryAction::Restore).unwrap().unwrap().0, "file.restoreLibrary");
    assert_eq!(settings::library_command(&LibraryAction::Archive).unwrap().unwrap().0, "file.archiveLibrary");
    assert!(settings::library_command(&LibraryAction::SetAtLaunch(LaunchLibrary::Ask)).unwrap().is_none());
    assert!(settings::library_command(&LibraryAction::Remember("/photos/Trip".into())).unwrap().is_none());
    assert_eq!(settings::set_at_launch(LaunchLibrary::Ask), LibraryAction::SetAtLaunch(LaunchLibrary::Ask));
}

fn agent_settings() -> AgentSettings {
    AgentSettings {
        allow_agent_control: false,
        control_port: 4444,
        read_root: "/agents/in".into(),
        write_root: "/agents/out".into(),
        when_app_closed: WhenAppClosed::Headless,
    }
}

#[test]
fn agent_settings_round_trip_and_reject_invalid_ports_and_paths() {
    let engine: EngineAgentSettings = serde_json::from_value(json!({
        "allowAgentControl": false,
        "controlPort": 4444,
        "readRoot": "/agents/in",
        "writeRoot": "/agents/out",
        "whenAppClosed": "headless",
    }))
    .unwrap();
    assert_eq!(engine.when_app_closed, EngineWhenAppClosed::Headless);
    let state = settings::agent_settings_from_engine(&engine);
    assert_eq!(state, agent_settings());
    assert_eq!(settings::agent_settings_to_engine(&state).unwrap(), engine);
    for choice in WhenAppClosed::ALL {
        let mut candidate = state.clone();
        candidate.when_app_closed = choice;
        let back = settings::agent_settings_from_engine(&settings::agent_settings_to_engine(&candidate).unwrap());
        assert_eq!(back.when_app_closed, choice);
    }

    let mut bad = state.clone();
    bad.control_port = u32::from(u16::MAX) + 1;
    assert!(settings::validate_agent_settings(&bad).is_err());
    bad.control_port = u32::from(u16::MAX);
    assert!(settings::validate_agent_settings(&bad).is_ok());
    bad.read_root = "bad\0path".into();
    assert!(settings::validate_agent_settings(&bad).is_err());
}

#[test]
fn agent_actions_are_validated_and_control_input_refuses_saving() {
    let mut state = AgentsSettings { supported: true, ..Default::default() };
    state.settings = agent_settings();
    assert!(settings::apply_agent_action(&mut state, &AgentAction::SetControlPort(5555)).unwrap());
    assert_eq!(state.settings.control_port, 5555);
    assert!(settings::apply_agent_action(&mut state, &AgentAction::SetReadRoot("/agents/new".into())).unwrap());
    assert_eq!(state.settings.read_root, "/agents/new");
    assert!(settings::apply_agent_action(&mut state, &AgentAction::SetAllowAgentControl(true)).unwrap());
    assert!(state.settings.allow_agent_control);
    assert!(settings::apply_agent_action(&mut state, &AgentAction::SetWhenAppClosed(WhenAppClosed::Error)).unwrap());
    assert_eq!(state.settings.when_app_closed, WhenAppClosed::Error);

    let before = state.clone();
    assert!(settings::apply_agent_action(&mut state, &AgentAction::SetControlPort(65_536)).is_err());
    assert_eq!(state, before, "an invalid port leaves the snapshot unchanged");
    assert!(settings::apply_agent_action(&mut state, &AgentAction::SetWriteRoot("bad\0path".into())).is_err());
    assert_eq!(state, before, "a NUL path leaves the snapshot unchanged");

    assert!(settings::agent_save_refusal(false, false).is_none());
    assert!(settings::agent_save_refusal(true, false).is_some_and(|message| message.contains("not saved")));
    assert!(settings::agent_save_refusal(false, true).is_some());
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("lc-workspace-settings-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn performance_option_relations_are_sane() {
    assert!(CACHE_SIZES.contains(&0));
    assert!(PREVIEW_LIMITS.contains(&0) && MEMORY_LIMITS_MB.contains(&0));
    assert!(HOT_PIXEL_LIMITS.contains(&HOT_PIXEL_LIMIT_DEFAULT));
    assert!(FORGET_LOCAL_DAYS.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(PREP_AHEAD_LIBRARY.windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(PREP_AHEAD_DEVELOP.windows(2).all(|pair| pair[0] <= pair[1]));
}

fn performance_snapshot_fixture() -> (Session, PerformanceSettings) {
    let mut s = Session::with_demo();
    s.set_cache_mb(3000).unwrap();
    s.forget_local_days = 0;
    let cache = settings::preview_cache_settings(&s);
    assert_eq!(cache.cache_mb, s.cache_mb);
    assert!(cache.automatic_gb > 0);
    assert_eq!(cache.used_bytes, None);

    s.execute(
        "prefs.setBackgroundPrep",
        &json!({"settings": {
            "culling": {"previews": false, "ahead": 3, "scope": "marked"},
            "library": {"previews": true, "ahead": 10, "scope": "onScreen"},
            "develop": {"ahead": 5, "scope": "marked"}
        }}),
    )
    .unwrap();
    let (prep, prep_own, library_open) = settings::prep_snapshot(&s);
    assert!(!prep.culling.previews);
    assert_eq!((prep.culling.ahead, prep.culling.scope), (3, PrepScope::Marked));
    assert_eq!((prep.library.ahead, prep.library.scope), (10, PrepScope::OnScreen));
    assert_eq!((prep.develop_ahead, prep.develop_scope), (5, PrepScope::Marked));
    assert!(!prep_own && !library_open);

    assert!(settings::smart_previews_snapshot(&json!(null), SmartPreviewExisting::Move, true).is_none());
    let smart = settings::smart_previews_snapshot(
        &json!({"path": "/photos/smart", "available": false, "custom": true, "count": 3, "bytes": 4_000_000}),
        SmartPreviewExisting::Leave,
        false,
    )
    .unwrap();
    assert_eq!(smart.path, "/photos/smart");
    assert!(!smart.available && smart.custom && !smart.can_pick);
    assert_eq!((smart.count, smart.bytes, smart.existing), (3, 4_000_000, SmartPreviewExisting::Leave));
    assert_eq!(
        settings::smart_previews_command(Some("/picked"), SmartPreviewExisting::Discard),
        ("library.smartPreviewsLocation", json!({"path": "/picked", "existing": "discard"}))
    );
    assert_eq!(
        settings::smart_previews_command(None, SmartPreviewExisting::Move),
        ("library.smartPreviewsLocation", json!({"reset": true, "existing": "move"}))
    );
    assert_eq!(settings::ai_masks_snapshot(&s).is_some(), lightcraft_engine::segment::Segmenter::AVAILABLE);

    let host = settings::PerformanceHost {
        compose_window: Some(false),
        gpu_enabled: true,
        gpu_starting: false,
        gpu_status: "GPU: test adapter".into(),
        preview_limit: 2560,
        memory_mb: 1024,
        hot_pixel_limit: HOT_PIXEL_LIMIT_DEFAULT,
        can_pick_folder: true,
        smart_previews: Some(smart.clone()),
        ai_masks: Some(AiMasksSettings { run_on: AiMaskRunOn::Auto, device: "GPU".into(), last_photo: "0.4 s".into() }),
    };
    let state = settings::performance_settings(&s, host);
    assert!(state.gpu_enabled, "the saved GPU preference is preserved independently of the probe status");
    assert_eq!(state.gpu_status, "GPU: test adapter");
    assert_eq!((state.preview_limit, state.memory_mb), (2560, 1024));
    assert_eq!(state.hot_pixel_limit, HOT_PIXEL_LIMIT_DEFAULT);
    assert!(state.automatic_memory_mb > 0);
    assert_eq!(state.cache.cache_mb, 3000);
    assert_eq!(state.prep, prep);
    assert!(state.smart_previews.is_some() && state.ai_masks.is_some());
    (s, state)
}

fn performance_validation_checks(state: &PerformanceSettings) {
    for (action, valid) in [
        (PerformanceAction::SetComposeWindow(true), true),
        (PerformanceAction::SetPreviewLimit(2560), true),
        (PerformanceAction::SetPreviewLimit(1234), false),
        (PerformanceAction::SetMemoryMb(0), true),
        (PerformanceAction::SetMemoryMb(63), false),
        (PerformanceAction::SetMemoryMb(1_048_577), false),
        (PerformanceAction::SetHotPixelLimit(0.001), true),
        (PerformanceAction::SetHotPixelLimit(100.0), true),
        (PerformanceAction::SetHotPixelLimit(0.0), false),
        (PerformanceAction::SetHotPixelLimit(f32::NAN), false),
        (PerformanceAction::SetCacheMb(1_048_576), true),
        (PerformanceAction::SetCacheMb(1_048_577), false),
        (PerformanceAction::SetForgetLocalDays(36_500), true),
        (PerformanceAction::SetForgetLocalDays(36_501), false),
        (PerformanceAction::SetPrep(PrepChange::Ahead { mode: PrepMode::Culling, ahead: 20 }), true),
        (PerformanceAction::SetPrep(PrepChange::Ahead { mode: PrepMode::Culling, ahead: 21 }), false),
        (PerformanceAction::SetPrep(PrepChange::DevelopAhead(21)), false),
        (PerformanceAction::SetAiMasksRunOn(AiMaskRunOn::Cpu), true),
    ] {
        assert_eq!(settings::validate_performance_action(state, &action).is_ok(), valid, "{action:?}");
    }
    let mut no_compose = (*state).clone();
    no_compose.compose_window = None;
    assert!(settings::validate_performance_action(&no_compose, &PerformanceAction::SetComposeWindow(true)).is_err());
    let mut no_ai = (*state).clone();
    no_ai.ai_masks = None;
    assert!(settings::validate_performance_action(&no_ai, &PerformanceAction::SetAiMasksRunOn(AiMaskRunOn::Cpu)).is_err());
}

fn performance_apply_preferences(state: &mut PerformanceSettings) {
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetGpu(false)).unwrap());
    assert!(!state.gpu_enabled);
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetPreviewLimit(0)).unwrap());
    assert_eq!(state.preview_limit, 0);
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetMemoryMb(2048)).unwrap());
    assert_eq!(state.memory_mb, 2048);
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetHotPixelLimit(0.5)).unwrap());
    assert_eq!(state.hot_pixel_limit, 0.5);
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetCacheMb(2048)).unwrap());
    assert_eq!(state.cache.cache_mb, 2048);
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetForgetLocalDays(30)).unwrap());
    assert_eq!(state.forget_local_days, 30);
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetSmartExisting(SmartPreviewExisting::Discard)).unwrap());
    assert_eq!(state.smart_previews.as_ref().map(|location| location.existing), Some(SmartPreviewExisting::Discard));
}

fn performance_apply_prep_and_invalid(state: &mut PerformanceSettings) {
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetPrepOwn(true)).unwrap());
    assert!(state.prep_own);
    assert!(
        settings::apply_performance_action(state, &PerformanceAction::SetPrep(PrepChange::Previews { mode: PrepMode::Culling, on: true })).unwrap()
    );
    assert!(state.prep.culling.previews);
    assert!(
        !settings::apply_performance_action(state, &PerformanceAction::SetPrep(PrepChange::Ahead { mode: PrepMode::Library, ahead: 10 })).unwrap()
    );
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetPrep(PrepChange::DevelopAhead(2))).unwrap());
    assert_eq!(state.prep.develop_ahead, 2);
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetPrep(PrepChange::DevelopScope(PrepScope::OnScreen))).unwrap());
    assert_eq!(state.prep.develop_scope, PrepScope::OnScreen);
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetAiMasksRunOn(AiMaskRunOn::Cpu)).unwrap());
    assert_eq!(state.ai_masks.as_ref().map(|ai| ai.run_on), Some(AiMaskRunOn::Cpu));
    for action in [PerformanceAction::ClearPreviewCache, PerformanceAction::ChooseSmartPreviewsFolder, PerformanceAction::ResetSmartPreviewsFolder] {
        assert!(!settings::apply_performance_action(state, &action).unwrap(), "{action:?} stays with the host");
    }
    let before = (*state).clone();
    assert!(settings::apply_performance_action(state, &PerformanceAction::SetMemoryMb(63)).is_err());
    assert_eq!(*state, before, "an invalid action leaves the snapshot unchanged");
}

fn performance_commands_adapt(state: &PerformanceSettings) {
    assert_eq!(
        settings::performance_command(state, &PerformanceAction::SetCacheMb(4096)).unwrap(),
        Some(("library.preferences", json!({"cacheMb": 4096})))
    );
    assert_eq!(settings::performance_command(state, &PerformanceAction::ClearPreviewCache).unwrap(), Some(("library.clearPreviews", json!({}))));
    assert_eq!(
        settings::performance_command(state, &PerformanceAction::SetForgetLocalDays(90)).unwrap(),
        Some(("library.preferences", json!({"forgetLocalDays": 90})))
    );
    let own_true = settings::performance_command(state, &PerformanceAction::SetPrepOwn(true)).unwrap().unwrap();
    assert_eq!(own_true.0, "prefs.setBackgroundPrep");
    assert_eq!(own_true.1["library"], json!(true));
    assert_eq!(own_true.1["settings"]["culling"]["previews"], json!(true));
    assert_eq!(
        settings::performance_command(state, &PerformanceAction::SetPrepOwn(false)).unwrap(),
        Some(("prefs.setBackgroundPrep", json!({"reset": true})))
    );
    let patch =
        settings::performance_command(state, &PerformanceAction::SetPrep(PrepChange::Ahead { mode: PrepMode::Culling, ahead: 10 })).unwrap().unwrap();
    assert_eq!(patch.0, "prefs.setBackgroundPrep");
    assert_eq!(patch.1, json!({"library": true, "settings": {"culling": {"ahead": 10}}}));
    assert_eq!(
        settings::performance_command(state, &PerformanceAction::SetAiMasksRunOn(AiMaskRunOn::Cpu)).unwrap(),
        Some(("segment.settings", json!({"runOn": "cpu"})))
    );
    assert_eq!(
        settings::performance_command(state, &PerformanceAction::ResetSmartPreviewsFolder).unwrap(),
        Some(("library.smartPreviewsLocation", json!({"reset": true, "existing": "discard"})))
    );
    assert!(settings::performance_command(state, &PerformanceAction::ChooseSmartPreviewsFolder).unwrap().is_none());
    assert!(settings::performance_command(state, &PerformanceAction::SetPreviewLimit(1234)).is_err());
    assert_eq!(
        settings::preview_cache_command(&PerformanceAction::SetCacheMb(1024)).unwrap(),
        Some(("library.preferences", json!({"cacheMb": 1024})))
    );
    assert_eq!(settings::preview_cache_command(&PerformanceAction::ClearPreviewCache).unwrap(), Some(("library.clearPreviews", json!({}))));
    assert!(settings::preview_cache_command(&PerformanceAction::SetCacheMb(1_048_577)).is_err());
    assert!(settings::preview_cache_command(&PerformanceAction::SetGpu(true)).unwrap().is_none());
}

fn performance_commands_execute(s: &mut Session, state: &mut PerformanceSettings) {
    let (id, params) = settings::performance_command(state, &PerformanceAction::SetCacheMb(4096)).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.cache_mb, 4096);
    let (id, params) = settings::performance_command(state, &PerformanceAction::SetForgetLocalDays(90)).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.forget_local_days, 90);
    state.prep_own = false;
    let (id, params) =
        settings::performance_command(state, &PerformanceAction::SetPrep(PrepChange::Ahead { mode: PrepMode::Culling, ahead: 10 })).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(settings::prep_snapshot(s).0.culling.ahead, 10);
    let (id, params) = settings::performance_command(state, &PerformanceAction::SetAiMasksRunOn(AiMaskRunOn::Cpu)).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.execute("segment.settings", &json!({})).unwrap()["runOn"], "cpu");
    assert!(s.execute("library.clearPreviews", &json!({})).is_ok());
}

#[test]
fn performance_snapshots_validate_and_adapt_preferences_and_commands() {
    performance_option_relations_are_sane();
    let (mut s, mut state) = performance_snapshot_fixture();
    performance_validation_checks(&state);
    performance_apply_preferences(&mut state);
    performance_apply_prep_and_invalid(&mut state);
    performance_commands_adapt(&state);
    performance_commands_execute(&mut s, &mut state);
}

fn add_raw_photo(s: &mut Session, camera: &str) {
    let id = s.catalog.alloc_photo_id();
    let mut photo = Photo::new(id, Source::File { path: format!("/raws/{camera}.ARW") }, "test.ARW", "ARW", 6000, 4000, "2026-12-20T00:00:00");
    photo.kind = MediaKind::Raw;
    photo.meta.camera = camera.to_owned();
    s.catalog.apply(Op::AddPhoto { photo: Box::new(photo) }).unwrap();
}

fn import_snapshot_fixture() -> (Session, ImportSettings, String, String) {
    let mut s = Session::with_demo();
    add_raw_photo(&mut s, "Beta Raw");
    let preset_ids: Vec<String> = s.presets.iter().take(2).map(|preset| preset.id.clone()).collect();
    assert!(preset_ids.len() >= 2, "the built-in preset list provides two valid ids");
    let (p1, p2) = (preset_ids[0].clone(), preset_ids[1].clone());
    s.import_defaults.cameras = vec![
        EngineCameraDefault { camera: "Zeta Cam".into(), preset: None },
        EngineCameraDefault { camera: "alpha cam".into(), preset: None },
        EngineCameraDefault { camera: "ALPHA CAM".into(), preset: None },
    ];
    let cams = settings::cameras(&s);
    assert_eq!(cams.len(), 3, "stored duplicates collapse case-insensitively and the raw camera joins them: {cams:?}");
    assert!(cams.iter().any(|camera| camera == "Beta Raw"));
    assert!(cams.windows(2).all(|pair| pair[0].to_lowercase() <= pair[1].to_lowercase()));
    assert!(cams.windows(2).all(|pair| !pair[0].eq_ignore_ascii_case(&pair[1])));

    s.import_defaults.raw_preset = Some(p1.clone());
    s.import_defaults.other_preset = Some(p2.clone());
    s.import_defaults.per_camera = true;
    s.import_defaults.copyright = "© Old".into();
    s.import_defaults.creator = "Old Creator".into();
    s.import_defaults.metadata_preset = Some("Travel".into());
    s.import_defaults.auto_folder = Some("/active".into());
    s.import_defaults.auto_copy = true;
    s.import_defaults.auto_album = Some("Inbox".into());
    s.import_defaults.show_on_card = true;
    s.metadata_presets.push(MetadataPreset { name: "Travel".into(), fields: json!({}) });
    s.xmp.auto_write = true;
    s.xmp.naming = lightcraft_engine::sidecar::SidecarNaming::Full;
    s.execute("library.xmpPreferences", &json!({"regionFrame": "stored"})).unwrap();

    let host = settings::ImportHost {
        import_dropped_directly: true,
        can_pick_folder: true,
        auto_import_error: Some(("/active", "/active: Permission denied")),
        draft_scope: 77,
        preset_cache_key: 42,
    };
    let state = settings::import_settings(&s, host);
    assert_eq!(state.presets.len(), s.presets.len());
    assert_eq!(state.preset_cache_key, 42);
    assert_eq!((state.raw_preset.as_deref(), state.other_preset.as_deref()), (Some(p1.as_str()), Some(p2.as_str())));
    assert!(state.per_camera && state.import_dropped_directly && state.show_on_card && state.auto_copy);
    assert_eq!(state.copyright, "© Old");
    assert_eq!(state.creator, "Old Creator");
    assert_eq!(state.metadata_preset.as_deref(), Some("Travel"));
    assert_eq!(state.metadata_presets, ["Travel"]);
    assert_eq!((state.xmp.auto_write, state.xmp.naming, state.xmp.region_frame), (true, XmpNaming::Full, RegionFrame::Stored));
    assert_eq!(state.auto_folder.as_deref(), Some("/active"));
    assert_eq!(state.auto_album.as_deref(), Some("Inbox"));
    assert_eq!(state.auto_import_error, Some(AutoImportError { folder: "/active".into(), reason: "Permission denied".into() }));
    assert_eq!((state.can_pick_folder, state.library_open, state.draft_scope), (true, false, 77));
    let mismatched = settings::import_settings(&s, settings::ImportHost { auto_import_error: Some(("/other", "/other: offline")), ..host });
    assert!(mismatched.auto_import_error.is_none(), "an error for another watched folder is not shown");
    (s, state, p1, p2)
}

fn import_validation_and_apply(state: &mut ImportSettings, p1: &str, p2: &str) {
    for (action, valid) in [
        (ImportAction::SetRawPreset(Some("missing".into())), false),
        (ImportAction::SetRawPreset(None), true),
        (ImportAction::SetRawPreset(Some(p1.to_owned())), true),
        (ImportAction::SetOtherPreset(Some("missing".into())), false),
        (ImportAction::SetCamera { camera: " ".into(), preset: None, remove: false }, false),
        (ImportAction::SetCamera { camera: "Canon R5".into(), preset: Some("missing".into()), remove: false }, false),
        (ImportAction::SetCamera { camera: "Canon R5".into(), preset: Some(p2.to_owned()), remove: false }, true),
        (ImportAction::SetCamera { camera: "Canon R5".into(), preset: None, remove: true }, true),
        (ImportAction::SetMetadataPreset(Some("missing".into())), false),
        (ImportAction::SetMetadataPreset(Some("travel".into())), true),
    ] {
        assert_eq!(settings::validate_import_action(state, &action).is_ok(), valid, "{action:?}");
    }

    assert!(settings::apply_import_action(state, &ImportAction::SetCopyright("  © New  ".into())).unwrap());
    assert_eq!(state.copyright, "© New");
    assert!(settings::apply_import_action(state, &ImportAction::SetCreator(" New Creator ".into())).unwrap());
    assert_eq!(state.creator, "New Creator");
    assert!(!settings::apply_import_action(state, &ImportAction::SetCreator("New Creator".into())).unwrap());
    assert!(
        settings::apply_import_action(state, &ImportAction::SetCamera { camera: "BETA RAW".into(), preset: Some(p2.to_owned()), remove: false })
            .unwrap()
    );
    assert!(state.camera_defaults.iter().any(|entry| entry.camera == "BETA RAW" && entry.preset.as_deref() == Some(p2)));
    assert!(settings::apply_import_action(state, &ImportAction::SetCamera { camera: "beta raw".into(), preset: None, remove: true }).unwrap());
    assert!(state.camera_defaults.iter().all(|entry| !entry.camera.eq_ignore_ascii_case("Beta Raw")));
    assert!(settings::apply_import_action(state, &ImportAction::SetAutoAlbum("  Trip  ".into())).unwrap());
    assert_eq!(state.auto_album.as_deref(), Some("Trip"));
    assert!(settings::apply_import_action(state, &ImportAction::SetAutoAlbum("   ".into())).unwrap());
    assert_eq!(state.auto_album, None);
    for action in [
        ImportAction::SetRawPreset(Some(p2.to_owned())),
        ImportAction::SetPerCamera(false),
        ImportAction::SetOtherPreset(None),
        ImportAction::SetMetadataPreset(None),
        ImportAction::SetAutoWriteXmp(false),
        ImportAction::SetXmpNaming(XmpNaming::Stem),
        ImportAction::SetRegionFrame(RegionFrame::Detect),
        ImportAction::SetImportDropped(false),
        ImportAction::SetShowOnCard(false),
        ImportAction::SetAutoCopy(false),
    ] {
        assert!(settings::apply_import_action(state, &action).unwrap(), "{action:?}");
    }
    for action in [ImportAction::ChooseAutoImportFolder, ImportAction::TurnOffAutoImport] {
        assert!(!settings::apply_import_action(state, &action).unwrap(), "{action:?} stays with the host");
    }
    let before = (*state).clone();
    assert!(settings::apply_import_action(state, &ImportAction::SetRawPreset(Some("missing".into()))).is_err());
    assert_eq!(*state, before, "an invalid import action leaves the snapshot unchanged");
}

fn import_command_mappings(state: &ImportSettings, p1: &str, p2: &str) {
    let check = |action: ImportAction, id: &str, params: serde_json::Value| {
        assert_eq!(settings::import_command(state, &action).unwrap(), Some((id, params)), "{action:?}");
    };
    check(ImportAction::SetRawPreset(Some(p1.to_owned())), "library.preferences", json!({"import": {"rawPreset": p1}}));
    check(ImportAction::SetRawPreset(None), "library.preferences", json!({"import": {"rawPreset": null}}));
    check(ImportAction::SetPerCamera(true), "library.preferences", json!({"import": {"perCamera": true}}));
    check(
        ImportAction::SetCamera { camera: "Cam".into(), preset: Some(p1.to_owned()), remove: false },
        "library.preferences",
        json!({"camera": {"camera": "Cam", "preset": p1}}),
    );
    check(
        ImportAction::SetCamera { camera: "Cam".into(), preset: None, remove: true },
        "library.preferences",
        json!({"camera": {"camera": "Cam", "remove": true}}),
    );
    check(ImportAction::SetOtherPreset(Some(p2.to_owned())), "library.preferences", json!({"import": {"otherPreset": p2}}));
    check(ImportAction::SetCopyright("  © Trim  ".into()), "library.preferences", json!({"import": {"copyright": "© Trim"}}));
    check(ImportAction::SetCreator("  Name  ".into()), "library.preferences", json!({"import": {"creator": "Name"}}));
    check(ImportAction::SetMetadataPreset(Some("Travel".into())), "library.preferences", json!({"import": {"metadataPreset": "Travel"}}));
    check(ImportAction::SetMetadataPreset(None), "library.preferences", json!({"import": {"metadataPreset": ""}}));
    check(ImportAction::SetAutoWriteXmp(true), "library.xmpPreferences", json!({"autoWrite": true}));
    check(ImportAction::SetXmpNaming(XmpNaming::Full), "library.xmpPreferences", json!({"naming": "full"}));
    check(ImportAction::SetXmpNaming(XmpNaming::Stem), "library.xmpPreferences", json!({"naming": "stem"}));
    check(ImportAction::SetRegionFrame(RegionFrame::Stored), "library.xmpPreferences", json!({"regionFrame": "stored"}));
    check(ImportAction::SetRegionFrame(RegionFrame::Detect), "library.xmpPreferences", json!({"regionFrame": "detect"}));
    check(ImportAction::SetShowOnCard(true), "library.preferences", json!({"import": {"showOnCard": true}}));
    check(ImportAction::TurnOffAutoImport, "library.autoImport", json!({"folder": null}));
    check(ImportAction::SetAutoCopy(true), "library.autoImport", json!({"copy": true}));
    check(ImportAction::SetAutoAlbum(" Trip ".into()), "library.autoImport", json!({"album": "Trip"}));
    assert!(settings::import_command(state, &ImportAction::SetImportDropped(true)).unwrap().is_none());
    assert!(settings::import_command(state, &ImportAction::ChooseAutoImportFolder).unwrap().is_none());
    assert!(settings::import_command(state, &ImportAction::SetRawPreset(Some("missing".into()))).is_err());
    assert_eq!(settings::auto_import_folder_command("/watch"), ("library.autoImport", json!({"folder": "/watch"})));
    assert_eq!(settings::preset_cache_key(7, "en"), settings::preset_cache_key(7, "en"));
    assert_ne!(settings::preset_cache_key(7, "en"), settings::preset_cache_key(7, "de"));
    assert_ne!(settings::preset_cache_key(7, "en"), settings::preset_cache_key(8, "en"));
}

fn import_commands_execute(s: &mut Session, state: &ImportSettings, p1: &str) {
    let (id, params) = settings::import_command(state, &ImportAction::SetRawPreset(Some(p1.to_owned()))).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.import_defaults.raw_preset.as_deref(), Some(p1));
    let (id, params) = settings::import_command(state, &ImportAction::SetCopyright("  © Run  ".into())).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.import_defaults.copyright, "© Run");
    let (id, params) = settings::import_command(state, &ImportAction::SetMetadataPreset(None)).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.import_defaults.metadata_preset, None);
    let (id, params) = settings::import_command(state, &ImportAction::SetXmpNaming(XmpNaming::Full)).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.xmp.naming, lightcraft_engine::sidecar::SidecarNaming::Full);
    let temp = TempDir::new("auto-import");
    let folder = temp.path().to_string_lossy().to_string();
    let (id, params) = settings::auto_import_folder_command(&folder);
    s.execute(id, &params).unwrap();
    assert_eq!(s.import_defaults.auto_folder.as_deref(), Some(folder.as_str()));
    let (id, params) = settings::import_command(state, &ImportAction::SetAutoCopy(false)).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert!(!s.import_defaults.auto_copy);
    let (id, params) = settings::import_command(state, &ImportAction::SetAutoAlbum("  Run Album  ".into())).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.import_defaults.auto_album.as_deref(), Some("Run Album"));
    let (id, params) = settings::import_command(state, &ImportAction::TurnOffAutoImport).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.import_defaults.auto_folder, None);
}

#[test]
fn import_snapshots_validate_cameras_preferences_and_commands() {
    let (mut s, mut state, p1, p2) = import_snapshot_fixture();
    import_validation_and_apply(&mut state, &p1, &p2);
    import_command_mappings(&state, &p1, &p2);
    import_commands_execute(&mut s, &state, &p1);
}

fn map_custom_action() -> MapAction {
    MapAction::ApplyCustom {
        url_template: "  https://tiles.example/{z}/{x}/{y}.png ".into(),
        attribution: "  © Example  ".into(),
        max_zoom: " 18 ".into(),
    }
}

fn map_snapshot_checks() -> (Session, MapSettings) {
    let s = Session::new();
    let cache = MapCacheInfo { bytes: 2 * 1_048_576, tiles: 12 };
    let state = settings::map_settings(&s, Some(cache));
    assert_eq!(state.current_id, "osm");
    assert!(!state.custom && state.custom_source.is_none() && !state.esri_key_set);
    assert_eq!(state.cache, Some(cache));
    let ids: Vec<&str> = state.sources.iter().map(|source| source.id.as_str()).collect();
    assert!(ids.contains(&"osm") && ids.contains(&"opentopomap") && ids.contains(&"offline"));
    assert!(state.sources.iter().all(|source| !source.label.is_empty()));
    assert_eq!(lightcraft_workspace_api::settings::parse_max_zoom("25"), Err(MAX_ZOOM_ERROR));
    assert_eq!(settings::cache_info(&json!({"bytes": 42, "tiles": 7})), MapCacheInfo { bytes: 42, tiles: 7 });
    assert_eq!(settings::cache_info(&json!({})), MapCacheInfo { bytes: 0, tiles: 0 });
    assert_eq!(settings::cache_info(&json!({"bytes": "bad", "tiles": -1})), MapCacheInfo { bytes: 0, tiles: 0 });
    (s, state)
}

fn map_command_mapping_checks(state: &MapSettings) {
    assert_eq!(
        settings::map_command(state, &MapAction::SelectSource("opentopomap".into())).unwrap(),
        Some(("map.tileSource", json!({"id": "opentopomap"})))
    );
    let custom = map_custom_action();
    assert_eq!(
        settings::map_command(state, &custom).unwrap(),
        Some(("map.tileSource", json!({"urlTemplate": "https://tiles.example/{z}/{x}/{y}.png", "attribution": "© Example", "maxZoom": 18})))
    );
    let no_zoom = MapAction::ApplyCustom {
        url_template: "https://tiles.example/{z}/{x}/{y}.png".into(),
        attribution: "© Example".into(),
        max_zoom: " ".into(),
    };
    assert_eq!(
        settings::map_command(state, &no_zoom).unwrap(),
        Some(("map.tileSource", json!({"urlTemplate": "https://tiles.example/{z}/{x}/{y}.png", "attribution": "© Example"})))
    );
    assert_eq!(settings::map_command(state, &MapAction::ClearCache).unwrap(), Some(("map.clearCache", json!({}))));
    assert_eq!(
        settings::map_command(state, &MapAction::SetEsriKey("  key-123  ".into())).unwrap(),
        Some(("map.setEsriKey", json!({"key": "key-123"})))
    );
    assert_eq!(settings::map_command(state, &MapAction::ClearEsriKey).unwrap(), Some(("map.setEsriKey", json!({"key": ""}))));
    for link in [MapAction::OpenMapDocs, MapAction::OpenArcgisSignUp] {
        assert!(settings::map_command(state, &link).unwrap().is_none());
    }
    assert!(ARCGIS_SIGN_UP.starts_with("https://") && MAP_DOCS.starts_with("https://"));
    for (action, valid) in [
        (MapAction::SelectSource("not-offered".into()), false),
        (MapAction::SelectSource("osm".into()), true),
        (MapAction::ApplyCustom { url_template: "  ".into(), attribution: String::new(), max_zoom: String::new() }, false),
        (
            MapAction::ApplyCustom { url_template: "https://tiles.example/{z}/{x}/{y}.png".into(), attribution: "©".into(), max_zoom: "25".into() },
            false,
        ),
        (
            MapAction::ApplyCustom { url_template: "https://tiles.example/{z}/{x}/{y}.png".into(), attribution: "©".into(), max_zoom: "24".into() },
            true,
        ),
        (MapAction::SetEsriKey("   ".into()), false),
        (MapAction::SetEsriKey("key".into()), true),
        (MapAction::ClearEsriKey, true),
    ] {
        assert_eq!(settings::validate_map_action(state, &action).is_ok(), valid, "{action:?}");
    }
}

fn map_session_execution_checks() {
    let mut s = Session::with_demo();
    s.execute("map.tileSource", &json!({"id": "opentopomap"})).unwrap();
    let state = settings::map_settings(&s, None);
    assert_eq!(state.current_id, "opentopomap");
    assert!(!state.custom && state.custom_source.is_none());
    let (id, params) = settings::map_command(&state, &map_custom_action()).unwrap().unwrap();
    let reply = s.execute(id, &params).unwrap();
    assert_eq!(reply["custom"], true);
    assert_eq!(reply["maxZoom"], 18);
    let state = settings::map_settings(&s, None);
    assert!(state.custom);
    assert!(state.current_id.starts_with("custom-"));
    let saved = state.custom_source.as_ref().unwrap();
    assert_eq!(saved.url_template, "https://tiles.example/{z}/{x}/{y}.png");
    assert_eq!(saved.attribution, "© Example");
    assert_eq!(saved.max_zoom, 18);

    let key = "AAPK0123456789abcdef_TEST-key.x";
    let state = settings::map_settings(&s, None);
    assert!(!state.esri_key_set);
    let (id, params) = settings::map_command(&state, &MapAction::SetEsriKey(key.into())).unwrap().unwrap();
    let reply = s.execute(id, &params).unwrap();
    assert_eq!(reply["esriKeySet"], true);
    let state = settings::map_settings(&s, None);
    assert!(state.esri_key_set);
    assert!(state.sources.iter().any(|source| source.id == "esri-streets"));
    assert!(state.sources.iter().any(|source| source.id == "esri-topo"));
    let (id, params) = settings::map_command(&state, &MapAction::ClearEsriKey).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    let state = settings::map_settings(&s, None);
    assert!(!state.esri_key_set);
    assert!(state.sources.iter().all(|source| !source.id.starts_with("esri-")));
    let (id, params) = settings::map_command(&state, &MapAction::ClearCache).unwrap().unwrap();
    assert_eq!(s.execute(id, &params).unwrap()["tiles"], 0);
}

#[test]
fn map_settings_validate_and_adapt_sources_cache_and_esri_keys() {
    let (_s, state) = map_snapshot_checks();
    map_command_mapping_checks(&state);
    map_session_execution_checks();
}

fn playback_command_mapping_checks(state: &PlaybackSettings) {
    assert_eq!(settings::playback_command(state, &PlaybackAction::SetManual(true)).unwrap(), Some(("slideshow.playback", json!({"manual": true}))));
    assert_eq!(
        settings::playback_command(state, &PlaybackAction::SetFadeColor(None)).unwrap(),
        Some(("slideshow.playback", json!({"fadeColor": null})))
    );
    assert_eq!(
        settings::playback_command(state, &PlaybackAction::SetFadeColor(Some([0, 0, 0]))).unwrap(),
        Some(("slideshow.playback", json!({"fadeColor": "#000000"})))
    );
    assert_eq!(
        settings::playback_command(state, &PlaybackAction::SetFadeColor(Some([1, 2, 3]))).unwrap(),
        Some(("slideshow.playback", json!({"fadeColor": [1, 2, 3]})))
    );
    for (action, key) in [
        (PlaybackAction::SetPanAndZoom(true), "panAndZoom"),
        (PlaybackAction::SetRandomOrder(true), "randomOrder"),
        (PlaybackAction::SetRepeat(false), "repeat"),
        (PlaybackAction::SetPreparePreviews(false), "preparePreviews"),
    ] {
        let (_, params) = settings::playback_command(state, &action).unwrap().unwrap();
        assert_eq!(params.as_object().unwrap().len(), 1);
        assert_eq!(params.get(key), Some(&action_value(&action)));
    }
    let save = PlaybackAction::Slider { key: PlaybackKey::SlideDuration, step: ValueStep::Save(6.0) };
    assert_eq!(settings::playback_command(state, &save).unwrap(), Some(("slideshow.playback", json!({"slideDuration": 6.0}))));
    let preview = PlaybackAction::Slider { key: PlaybackKey::SlideDuration, step: ValueStep::Preview(6.0) };
    assert!(settings::playback_command(state, &preview).unwrap().is_none());
    assert!(settings::playback_command(state, &PlaybackAction::Slider { key: PlaybackKey::PanAndZoomAmount, step: ValueStep::Save(1.5) }).is_err());
    assert!(settings::playback_command(state, &PlaybackAction::Slider { key: PlaybackKey::SlideDuration, step: ValueStep::Save(f64::NAN) }).is_err());
}

fn playback_step_checks(s: &mut Session) {
    s.execute("slideshow.playback", &json!({"slideDuration": 4.0, "fadeDuration": 3.0})).unwrap();
    let mut start = None;
    assert!(settings::apply_playback_step(s, PlaybackKey::SlideDuration, ValueStep::Begin(Some(4.0)), &mut start).unwrap().is_none());
    assert_eq!(start.as_ref().map(|playback| playback.fade_duration), Some(3.0));
    settings::apply_playback_step(s, PlaybackKey::SlideDuration, ValueStep::Preview(1.0), &mut start).unwrap();
    assert!((s.slideshow.slide_duration - 1.0).abs() < 1e-9);
    assert!((s.slideshow.fade_duration - 1.0).abs() < 1e-9, "a shorter slide clamps the fade");
    let command = settings::apply_playback_step(s, PlaybackKey::SlideDuration, ValueStep::Save(1.0), &mut start).unwrap();
    assert_eq!(command, Some(("slideshow.playback", json!({"slideDuration": 1.0}))));
    assert!((s.slideshow.slide_duration - 4.0).abs() < 1e-9 && (s.slideshow.fade_duration - 3.0).abs() < 1e-9);
    let (id, params) = command.unwrap();
    s.execute(id, &params).unwrap();
    assert!((s.slideshow.slide_duration - 1.0).abs() < 1e-9 && (s.slideshow.fade_duration - 1.0).abs() < 1e-9);
    settings::apply_playback_step(s, PlaybackKey::SlideDuration, ValueStep::End, &mut start).unwrap();
    assert!(start.is_none());

    s.execute("slideshow.playback", &json!({"slideDuration": 4.0, "fadeDuration": 3.0})).unwrap();
    settings::apply_playback_step(s, PlaybackKey::SlideDuration, ValueStep::Begin(Some(4.0)), &mut start).unwrap();
    settings::apply_playback_step(s, PlaybackKey::SlideDuration, ValueStep::Preview(1.0), &mut start).unwrap();
    settings::apply_playback_step(s, PlaybackKey::SlideDuration, ValueStep::Preview(4.0), &mut start).unwrap();
    settings::apply_playback_step(s, PlaybackKey::SlideDuration, ValueStep::End, &mut start).unwrap();
    assert!((s.slideshow.slide_duration - 4.0).abs() < 1e-9 && (s.slideshow.fade_duration - 3.0).abs() < 1e-9, "cancel restores the remembered fade");

    settings::apply_playback_step(s, PlaybackKey::PanAndZoomAmount, ValueStep::Begin(None), &mut start).unwrap();
    settings::apply_playback_step(s, PlaybackKey::PanAndZoomAmount, ValueStep::Preview(0.8), &mut start).unwrap();
    assert!((s.slideshow.pan_and_zoom_amount - 0.8).abs() < 1e-9);
    assert_eq!(
        settings::apply_playback_step(s, PlaybackKey::PanAndZoomAmount, ValueStep::Save(0.8), &mut start).unwrap(),
        Some(("slideshow.playback", json!({"panAndZoomAmount": 0.8})))
    );
    assert!(settings::playback_step_needs_save(PlaybackKey::PanAndZoomAmount, ValueStep::Save(0.8)));
    assert!(!settings::playback_step_needs_save(PlaybackKey::SlideDuration, ValueStep::Save(0.8)));
    assert!(settings::apply_playback_step(s, PlaybackKey::PanAndZoomAmount, ValueStep::Preview(1.5), &mut start).is_err());
    settings::apply_playback_step(s, PlaybackKey::PanAndZoomAmount, ValueStep::End, &mut start).unwrap();
}

fn layout_command_and_preview_checks(s: &mut Session) {
    let default_layout = settings::layout_from_engine(&lightcraft_engine::slide::SlideSettings::default());
    assert_eq!(default_layout, SlideSettings::default());
    for (action, value) in [
        (LayoutAction::SetLinkMargins(false), json!({"linkMargins": false})),
        (LayoutAction::SetShowGuides(false), json!({"showGuides": false})),
        (LayoutAction::SetAspect(SlideAspect::Wide), json!({"aspect": "16:9"})),
        (LayoutAction::SetZoomToFill(true), json!({"zoomToFill": true})),
        (LayoutAction::SetStrokeColor([1, 2, 3]), json!({"strokeColor": [1, 2, 3]})),
        (LayoutAction::Set(LayoutSliderKey::ShadowAngle, -30.0), json!({"shadowAngle": -30.0})),
    ] {
        assert_eq!(settings::layout_command(&default_layout, &action).unwrap(), Some(("slideshow.layout", value)), "{action:?}");
    }
    assert!(settings::layout_command(&default_layout, &LayoutAction::Preview(LayoutSliderKey::MarginLeft, 0.2)).unwrap().is_none());
    assert!(settings::layout_command(&default_layout, &LayoutAction::Set(LayoutSliderKey::MarginLeft, f64::NAN)).is_err());
    s.execute("slideshow.layout", &json!({"margins": 0.2, "strokeBorder": true, "aspect": "4:3"})).unwrap();
    let modified = settings::layout_from_engine(&s.slide_layout);
    let (id, params) = settings::layout_command(&modified, &LayoutAction::Reset).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(settings::layout_from_engine(&s.slide_layout), SlideSettings::default());

    let journal = s.journal.len();
    assert!(settings::apply_layout_preview(s, LayoutSliderKey::MarginTop, 0.2).unwrap());
    assert!((s.slide_layout.margin_top - 0.2).abs() < 1e-9);
    assert_eq!(s.journal.len(), journal);
    assert!(!settings::apply_layout_preview(s, LayoutSliderKey::MarginTop, 0.2).unwrap());
    assert!(settings::apply_layout_preview(s, LayoutSliderKey::MarginTop, f64::NAN).is_err());
}

fn overlay_command_and_preview_checks(s: &mut Session) {
    s.execute("slideshow.overlays", &json!({"addText": {"text": "{file}"}, "ratingStars": {"enabled": true}})).unwrap();
    let overlays = settings::overlay_from_engine(&s.slide_overlays);
    let patch = |action: OverlayAction| settings::overlay_command(&overlays, &action);
    assert_eq!(
        patch(OverlayAction::Commit(OverlayEdit::Plate(PlateField::Anchor(Anchor::Top)))).unwrap(),
        Some(("slideshow.overlays", json!({"identityPlate": {"anchor": "top"}})))
    );
    assert_eq!(
        patch(OverlayAction::Commit(OverlayEdit::Plate(PlateField::RelativeTo(lightcraft_workspace_api::settings::RelativeTo::Photo)))).unwrap(),
        Some(("slideshow.overlays", json!({"identityPlate": {"relativeTo": "photo"}})))
    );
    assert_eq!(
        patch(OverlayAction::Commit(OverlayEdit::Stars(StarsField::Anchor(Anchor::Left)))).unwrap(),
        Some(("slideshow.overlays", json!({"ratingStars": {"anchor": "left"}})))
    );
    let sparse = patch(OverlayAction::Commit(OverlayEdit::Text { index: 1, total: 3, change: TextChange::Text("Caption".into()) })).unwrap().unwrap();
    assert_eq!(sparse.1, json!({"texts": [{}, {"text": "Caption"}, {}]}));
    assert_eq!(
        patch(OverlayAction::Commit(OverlayEdit::Watermark(WatermarkField::Text("© Example".into())))).unwrap(),
        Some(("slideshow.overlays", json!({"watermark": {"text": "© Example"}})))
    );
    assert_eq!(patch(OverlayAction::Commit(OverlayEdit::RemoveText(0))).unwrap(), Some(("slideshow.overlays", json!({"removeText": 0}))));
    assert!(patch(OverlayAction::Commit(OverlayEdit::RemoveText(1))).is_err());
    assert!(patch(OverlayAction::Commit(OverlayEdit::Plate(PlateField::OffsetX(f64::NAN)))).is_err());
    let full = OverlaySettings { texts: vec![TextOverlay::default(); MAX_TEXTS], ..overlays.clone() };
    assert!(settings::overlay_command(&full, &OverlayAction::Commit(OverlayEdit::AddText)).is_err());
    assert!(settings::overlay_command(&overlays, &OverlayAction::Commit(OverlayEdit::AddText)).unwrap().is_some());
    for action in [OverlayAction::Preview(OverlayEdit::AddText), OverlayAction::ChoosePlateImage, OverlayAction::UseExportWatermark] {
        assert!(settings::overlay_command(&overlays, &action).unwrap().is_none(), "{action:?}");
    }
    assert_eq!(settings::export_watermark_command(&json!({"text": "©"})), ("slideshow.overlays", json!({"watermark": {"text": "©"}})));
    let journal = s.journal.len();
    assert!(settings::apply_overlay_preview(s, &OverlayEdit::Plate(PlateField::Behind(true))).unwrap());
    assert!(s.slide_overlays.identity_plate.behind);
    assert!(!settings::apply_overlay_preview(s, &OverlayEdit::Plate(PlateField::Behind(true))).unwrap());
    assert_eq!(s.journal.len(), journal);
    assert!(settings::apply_overlay_preview(s, &OverlayEdit::Plate(PlateField::Size(f64::NAN))).is_err());
    let (id, params) = settings::overlay_command(
        &overlays,
        &OverlayAction::Commit(OverlayEdit::Text { index: 0, total: 1, change: TextChange::Text("Changed".into()) }),
    )
    .unwrap()
    .unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.slide_overlays.texts[0].text, "Changed");
}

fn look_from_session_checks(s: &Session) {
    let look = settings::look_from_session(s);
    assert_eq!(
        look,
        SlideshowLook {
            playback: settings::playback_from_engine(&s.slideshow),
            layout: settings::layout_from_engine(&s.slide_layout),
            overlays: settings::overlay_from_engine(&s.slide_overlays),
            titles: settings::titles_from_engine(&s.slide_titles),
        }
    );
}

#[test]
fn slideshow_playback_layout_and_overlays_preview_and_adapt_commands() {
    let mut s = Session::with_demo();
    let state = settings::playback_from_engine(&s.slideshow);
    assert_eq!(state.slide_duration, s.slideshow.slide_duration);
    playback_command_mapping_checks(&state);
    playback_step_checks(&mut s);
    layout_command_and_preview_checks(&mut s);
    overlay_command_and_preview_checks(&mut s);
    look_from_session_checks(&s);
}

fn action_value(action: &PlaybackAction) -> serde_json::Value {
    match action {
        PlaybackAction::SetManual(on) => json!(on),
        PlaybackAction::SetFadeColor(color) => json!(color),
        PlaybackAction::SetPanAndZoom(on)
        | PlaybackAction::SetRandomOrder(on)
        | PlaybackAction::SetRepeat(on)
        | PlaybackAction::SetPreparePreviews(on) => json!(on),
        PlaybackAction::Slider { .. } => serde_json::Value::Null,
    }
}

fn titles_command_mapping_checks(s: &Session) {
    assert_eq!(settings::overlay_warnings(s), s.slide_overlays.warnings());
    assert_eq!(settings::title_warnings(s), s.slide_titles.warnings(&s.slide_overlays));
    for title in SlideTitle::ALL {
        assert_eq!(settings::title_to_api(settings::title_from_api(title)), title);
    }
    let titles = settings::titles_from_engine(&s.slide_titles);
    assert_eq!(titles, TitleSettings::default());
    for (action, payload) in [
        (TitleAction::SetEnabled(SlideTitle::Intro, true), json!({"intro": {"enabled": true}})),
        (TitleAction::SetColor(SlideTitle::Ending, [1, 2, 3]), json!({"ending": {"color": [1, 2, 3]}})),
        (TitleAction::SetContent(SlideTitle::Intro, TitleContent::Text), json!({"intro": {"content": "text"}})),
        (TitleAction::SetText(SlideTitle::Intro, "Welcome".into()), json!({"intro": {"text": "Welcome"}})),
        (TitleAction::SetScale { title: SlideTitle::Intro, value: 0.2, preview: false }, json!({"intro": {"scale": 0.2}})),
        (TitleAction::SetOverrideColor(SlideTitle::Intro, true), json!({"intro": {"overrideColor": true}})),
        (TitleAction::SetTextColor(SlideTitle::Intro, [4, 5, 6]), json!({"intro": {"textColor": [4, 5, 6]}})),
        (TitleAction::SetOwnDuration { title: SlideTitle::Intro, own: true, slide_duration: 4.0 }, json!({"intro": {"duration": 4.0}})),
        (TitleAction::SetOwnDuration { title: SlideTitle::Intro, own: false, slide_duration: 4.0 }, json!({"intro": {"duration": null}})),
        (TitleAction::SetDuration { title: SlideTitle::Ending, value: 3.0, preview: false }, json!({"ending": {"duration": 3.0}})),
    ] {
        assert_eq!(settings::titles_command(&action).unwrap(), Some(("slideshow.titles", payload)), "{action:?}");
    }
    for action in [
        TitleAction::SetScale { title: SlideTitle::Intro, value: 0.2, preview: true },
        TitleAction::SetDuration { title: SlideTitle::Intro, value: 3.0, preview: true },
    ] {
        assert!(settings::titles_command(&action).unwrap().is_none());
    }
    assert!(settings::titles_command(&TitleAction::SetScale { title: SlideTitle::Intro, value: f64::NAN, preview: false }).is_err());
    assert!(settings::titles_command(&TitleAction::SetDuration { title: SlideTitle::Ending, value: f64::NAN, preview: false }).is_err());
}

fn titles_preview_and_execution_checks(s: &mut Session) {
    s.execute("slideshow.titles", &json!({"intro": {"enabled": true, "content": "text", "text": "Hello"}})).unwrap();
    let journal = s.journal.len();
    let preview = TitleAction::SetScale { title: SlideTitle::Intro, value: 0.2, preview: true };
    assert!(settings::apply_titles_preview(s, &preview).unwrap());
    assert!((s.slide_titles.intro.scale - 0.2).abs() < 1e-9);
    assert!(!settings::apply_titles_preview(s, &preview).unwrap());
    assert_eq!(s.journal.len(), journal, "preview merges do not enter history");
    assert!(!settings::apply_titles_preview(s, &TitleAction::SetScale { title: SlideTitle::Intro, value: 0.3, preview: false }).unwrap());
    let (id, params) = settings::titles_command(&TitleAction::SetScale { title: SlideTitle::Intro, value: 0.25, preview: false }).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert!((s.slide_titles.intro.scale - 0.25).abs() < 1e-9);
    assert!(settings::apply_titles_preview(s, &TitleAction::SetDuration { title: SlideTitle::Ending, value: f64::NAN, preview: true }).is_err());
    let (id, params) =
        settings::titles_command(&TitleAction::SetOwnDuration { title: SlideTitle::Ending, own: true, slide_duration: 4.0 }).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    assert_eq!(s.slide_titles.ending.duration, Some(4.0));
    let mapped = settings::titles_from_engine(&s.slide_titles);
    assert!(mapped.intro.enabled && mapped.intro.content == TitleContent::Text && mapped.intro.text == "Hello");
    assert_eq!(mapped.ending.duration, Some(4.0));
}

fn templates_save_and_listing_checks(s: &mut Session, temp: &TempDir) -> String {
    s.slideshow = lightcraft_engine::slideshow::PlaybackSettings::default();
    s.slide_layout = lightcraft_engine::slide::SlideSettings::default();
    s.slide_overlays = lightcraft_engine::slide_overlay::OverlaySettings::default();
    s.slide_titles = lightcraft_engine::slide_title::TitleSettings::default();
    s.slide_templates_dir = Some(temp.path().join("slideshow-templates"));
    let initial = settings::template_listing(s);
    assert!(!initial.templates.is_empty() && initial.templates.iter().all(|template| template.builtin));
    assert!(initial.templates.iter().any(|template| template.current));
    assert!(initial.previous.is_none() && initial.has_dir && initial.problems.is_empty());
    assert!(!initial.can_import && !initial.can_export, "host capabilities start false");
    s.execute("slideshow.layout", &json!({"margins": 0.1})).unwrap();
    let (id, params) = settings::template_command(&TemplateAction::Save("My Look".into())).unwrap().unwrap();
    let saved = s.execute(id, &params).unwrap();
    let user_id = saved["id"].as_str().unwrap().to_owned();
    assert!(user_id.starts_with("user:"));
    let listing = settings::template_listing(s);
    let user = listing.templates.iter().find(|template| template.id == user_id).unwrap();
    assert!(!user.builtin && user.current, "the template just saved matches the current look");
    let template = s.slide_template(&user_id).unwrap();
    let preview = settings::template_preview(&template, "Shown".into());
    assert_eq!(preview.name, "Shown");
    assert_eq!(preview.description, template.description);
    assert_eq!(preview.look.layout, settings::layout_from_engine(&template.look.layout));
    let builtin_id = listing.templates.iter().find(|template| template.builtin).unwrap().id.clone();
    let (id, params) = settings::template_command(&TemplateAction::Apply(builtin_id.clone())).unwrap().unwrap();
    s.execute(id, &params).unwrap();
    let after_apply = settings::template_listing(s);
    assert!(after_apply.previous.is_some());
    assert!(after_apply.templates.iter().any(|template| template.id == builtin_id && template.current));
    user_id
}

fn templates_command_and_import_checks(s: &mut Session, user_id: &str, temp: &TempDir) {
    assert_eq!(
        settings::template_command(&TemplateAction::Apply(user_id.to_owned())).unwrap(),
        Some(("slideshow.templates.apply", json!({"id": user_id})))
    );
    assert_eq!(
        settings::template_command(&TemplateAction::Update(user_id.to_owned())).unwrap(),
        Some(("slideshow.templates.update", json!({"id": user_id})))
    );
    assert_eq!(
        settings::template_command(&TemplateAction::Delete(user_id.to_owned())).unwrap(),
        Some(("slideshow.templates.delete", json!({"id": user_id})))
    );
    assert_eq!(
        settings::template_command(&TemplateAction::Rename { id: user_id.to_owned(), name: "Renamed".into() }).unwrap(),
        Some(("slideshow.templates.rename", json!({"id": user_id, "name": "Renamed"})))
    );
    assert_eq!(
        settings::template_command(&TemplateAction::Save("  Saved  ".into())).unwrap(),
        Some(("slideshow.templates.save", json!({"name": "Saved"})))
    );
    assert!(settings::template_command(&TemplateAction::Export(user_id.to_owned())).unwrap().is_none());
    assert!(settings::template_command(&TemplateAction::Import).unwrap().is_none());
    assert!(settings::template_command(&TemplateAction::Apply(String::new())).is_err());
    assert!(settings::template_command(&TemplateAction::Rename { id: user_id.to_owned(), name: "bad\nname".into() }).is_err());
    assert!(settings::template_command(&TemplateAction::Save(String::new())).is_err());

    let exported_path = temp.path().join("exported.json");
    let (id, params) = settings::template_export_command(user_id, exported_path.to_str().unwrap());
    assert_eq!(id, "slideshow.templates.export");
    let exported = s.execute(id, &params).unwrap();
    assert_eq!(exported["path"], exported_path.to_str().unwrap());
    assert!(exported_path.is_file());
    let (id, params) = settings::template_import_command(exported_path.to_str().unwrap());
    assert_eq!(id, "slideshow.templates.import");
    let mut fresh = Session::with_demo();
    fresh.slide_templates_dir = Some(temp.path().join("fresh-templates"));
    let imported = fresh.execute(id, &params).unwrap();
    assert_eq!(imported["name"], "My Look");
    for (format, id, command_id) in [
        (SlideshowExportFormat::Pdf, "pdf", "slideshowExportPdf"),
        (SlideshowExportFormat::Jpeg, "jpeg", "slideshowExportJpeg"),
        (SlideshowExportFormat::Video, "video", "slideshowExportVideo"),
    ] {
        assert_eq!(format.id(), id);
        assert_eq!(format.command_id(), command_id);
        assert_eq!(settings::export_command(format), ("dialog.slideshowExport", json!({"format": id})));
    }
}

#[test]
fn slideshow_titles_templates_and_export_validate_and_adapt_commands() {
    let mut s = Session::with_demo();
    titles_command_mapping_checks(&s);
    titles_preview_and_execution_checks(&mut s);
    let temp = TempDir::new("slideshow-templates");
    let user_id = templates_save_and_listing_checks(&mut s, &temp);
    templates_command_and_import_checks(&mut s, &user_id, &temp);
}
