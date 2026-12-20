//! Settings read models, search indexing, preference adaptation and validation.

use lightcraft_engine::agent_settings::{AgentSettings as EngineAgentSettings, WhenAppClosed as EngineWhenAppClosed};
use lightcraft_workspace_api::settings::{
    AgentAction, AgentSettings, AgentsSettings, AppearanceAction, AppearanceMode, AppearanceSettings, DisplayAction, DisplayKind, DrawnPage,
    EditFile, GeneralAction, GeneralSettings, GridBadges, InfoOverlay, InterfaceAction, InterfaceSettings, LanguageOption, LaunchLibrary,
    LensDatabase, LibraryAction, LibraryLaunch, LightroomImport, LoupeAction, LoupeInfo, LoupeInfoField, LoupeSettings, RecentLibrary, Section,
    StartupView, SwitchBlockers, SystemTheme, ThemeId, WhenAppClosed,
};
use lightcraft_workspace_runtime::settings::{self, DisplayProfileRequest, RECENT_LIMIT, SectionIndex};
use serde_json::json;
use std::path::Path;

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
