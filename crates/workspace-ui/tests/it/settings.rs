//! Headless Settings shell, shared controls and core tab views.

use std::sync::Arc;

use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, Rect, TextureId, Ui, Vec2, accesskit::Role, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::settings::{
    AgentAction, AgentSettings, AgentStatus, AgentsAction, AgentsSettings, AiMaskRunOn, AiMasksSettings, Anchor, AppearanceAction,
    AppearanceSettings, AutoImportError, CameraDefault, DisplayAction, DisplayKind, DisplayProfileInfo, DisplaySettings, EditFile, EditFormat,
    GeneralAction, GeneralSettings, GridBadges, HOT_PIXEL_LIMIT_DEFAULT, ImportAction, ImportSettings, InfoOverlay, InterfaceAction,
    InterfaceSettings, KeywordChips, LanguageOption, LaunchLibrary, LayoutAction, LayoutSliderKey, LensDatabase, LibraryAction, LibraryLaunch,
    LightroomImport, LoupeAction, LoupeInfo, LoupeSettings, MAX_TEXTS, MAX_ZOOM_ERROR, MapAction, MapCacheInfo, MapCustomSource, MapDraft,
    MapSettings, MapSourceOption, OverlayAction, OverlayEdit, OverlayHost, OverlaySettings, PREVIOUS_TEMPLATE, PerformanceAction,
    PerformanceSettings, PlateField, PlaybackAction, PlaybackKey, PlaybackSettings, PrepChange, PrepMode, PrepScope, PrepSettings, PresetEntry,
    PreviewCacheSettings, RecentLibrary, RegionFrame, RelativeTo, Section, SlideAspect, SlideSettings, SlideTitle, SlideshowExportFormat,
    SlideshowLook, SmartPreviewExisting, SmartPreviewLocation, StarsField, StartupView, TempScale, TemplateAction, TemplateEntry, TemplateListing,
    TextChange, TextOverlay, TitleAction, TitleContent, TitleSettings, ValueStep, WatermarkField, WhenAppClosed, XmpNaming, XmpSettings,
};
use lightcraft_workspace_ui::labels::Labels;
use lightcraft_workspace_ui::registry;
use lightcraft_workspace_ui::settings::{self, Filter, PageChrome, Pages, Shell, controls};
use lightcraft_workspace_ui::text_field;
use lightcraft_workspace_ui::theme::Tokens;

use super::import_forms::setup;

fn rect_at(rects: &[(String, Rect)], id: &str) -> Rect {
    rects
        .iter()
        .find_map(|(name, rect)| (name == id).then_some(*rect))
        .unwrap_or_else(|| panic!("missing widget {id}; have {:?}", rects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
}

fn has_rect(rects: &[(String, Rect)], id: &str) -> bool {
    rects.iter().any(|(name, _)| name == id)
}

fn pointer<S>(h: &mut Harness<'_, S>, at: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

fn click_at<S>(h: &mut Harness<'_, S>, at: Pos2) {
    pointer(h, at, true);
    pointer(h, at, false);
    h.run_steps(1);
}

fn secondary_click_at<S>(h: &mut Harness<'_, S>, at: Pos2) {
    h.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    h.run_steps(1);
}

#[derive(Default)]
struct ShellState {
    tab: String,
    rail: bool,
    max_height: f32,
    preview_min_height: f32,
    sections: Vec<Section>,
    pages: Vec<(String, bool)>,
    previews: Vec<f32>,
    section_reads: usize,
    cleared: usize,
    rects: Vec<(String, Rect)>,
}

impl Pages for ShellState {
    fn popup_open(&mut self, _: &Context) -> bool {
        false
    }

    fn page(&mut self, ui: &mut Ui, tab: &str, preview_pinned: bool) {
        self.pages.push((tab.to_owned(), preview_pinned));
        let heading = match tab {
            "import" => "XMP sidecars",
            "display" => "Monitor profile",
            "slideshow" => "Slideshow",
            _ => "Library",
        };
        controls::heading(ui, &Tokens::get(ui.ctx()), heading, heading);
    }

    fn preview(&mut self, ui: &mut Ui, height: f32) {
        self.previews.push(height);
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
        registry::register(ui, "test:preview", rect);
    }

    fn sections(&mut self, _: &Context, _: f64) -> Arc<Vec<Section>> {
        self.section_reads += 1;
        Arc::new(self.sections.clone())
    }

    fn clear_sections(&mut self, _: &Context) {
        self.cleared += 1;
    }
}

fn shell_sections() -> Vec<Section> {
    vec![
        Section {
            tab: "import",
            tab_name: "Import".into(),
            name: "XMP sidecars".into(),
            texts: vec!["XMP sidecars".into(), "Write sidecar files beside each original".into()],
        },
        Section {
            tab: "display",
            tab_name: "Display".into(),
            name: "Monitor profile".into(),
            texts: vec!["Monitor profile".into(), "None (the display is treated as sRGB)".into()],
        },
    ]
}

fn shell_harness(state: ShellState, size: Vec2) -> Harness<'static, ShellState> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(size).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut ShellState| {
            let _ = registry::take_registries(ui.ctx());
            let labels = Labels::default();
            let mut tab = state.tab.clone();
            let rail = state.rail;
            settings::window(
                ui,
                Shell {
                    tab: &mut tab,
                    rail,
                    chrome: PageChrome { workspace: rail },
                    max_height: state.max_height,
                    preview_min_height: state.preview_min_height,
                    labels: &labels,
                },
                state,
            );
            state.tab = tab;
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        state,
    )
}

fn classic_shell(tab: &str) -> ShellState {
    ShellState { tab: tab.into(), rail: false, max_height: 800.0, preview_min_height: 100.0, sections: shell_sections(), ..Default::default() }
}

fn filter_text(ctx: &Context) -> String {
    let kept: Option<Filter> = ctx.data(|data| data.get_temp(egui::Id::unique("settings-filter")));
    kept.map(|filter| filter.text).unwrap_or_default()
}

fn type_filter(h: &mut Harness<'_, ShellState>, text: &str) {
    let at = rect_at(&h.state().rects, "field:settingsFilter").center();
    click_at(h, at);
    h.event(Event::Text(text.into()));
    h.run_steps(2);
}

#[test]
fn classic_tabs_and_filter_results_open_the_chosen_section() {
    let mut h = shell_harness(classic_shell("general"), vec2(1000.0, 900.0));
    h.run_steps(3);
    assert!(has_rect(&h.state().rects, "button:settingsTab-display"));
    assert!(has_rect(&h.state().rects, "heading:Library"));

    h.get_by_label("Display").click();
    h.run_steps(2);
    assert_eq!(h.state().tab, "display");
    assert!(has_rect(&h.state().rects, "heading:Monitor profile"));

    type_filter(&mut h, "sidecar");
    assert!(has_rect(&h.state().rects, "settingsFound:import:XMP sidecars"));
    assert!(!has_rect(&h.state().rects, "heading:Monitor profile"), "the page gives way to found sections");
    assert!(h.state().section_reads > 0);
    let result = rect_at(&h.state().rects, "settingsFound:import:XMP sidecars").center();
    click_at(&mut h, result);
    h.run_steps(3);
    assert_eq!(h.state().tab, "import");
    assert_eq!(filter_text(&h.ctx), "", "choosing a section clears the filter");
    assert!(has_rect(&h.state().rects, "heading:XMP sidecars"));
}

#[test]
fn filter_arrow_down_return_and_escape_keep_keyboard_focus_and_settings_open() {
    let mut h = shell_harness(classic_shell("general"), vec2(1000.0, 900.0));
    h.run_steps(3);
    type_filter(&mut h, "sidecar");
    assert!(text_field::focused(&h.ctx, "field:settingsFilter"));

    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert!(h.ctx.memory(|memory| memory.focused()).is_some(), "ArrowDown focuses a result");
    assert!(!text_field::focused(&h.ctx, "field:settingsFilter"));
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().tab, "import");
    assert_eq!(filter_text(&h.ctx), "");
    assert!(has_rect(&h.state().rects, "heading:XMP sidecars"));

    type_filter(&mut h, "monitor");
    assert!(has_rect(&h.state().rects, "settingsFound:display:Monitor profile"));
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(filter_text(&h.ctx), "", "Escape empties the filter");
    assert!(has_rect(&h.state().rects, "heading:XMP sidecars"), "the open page returns");
    assert!(!has_rect(&h.state().rects, "settingsFound:display:Monitor profile"));
}

#[test]
fn workspace_rail_lists_categories_beside_the_page_and_switches_tabs() {
    let mut h = shell_harness(
        ShellState {
            tab: "general".into(),
            rail: true,
            max_height: 800.0,
            preview_min_height: 100.0,
            sections: shell_sections(),
            ..Default::default()
        },
        vec2(1100.0, 900.0),
    );
    h.run_steps(3);
    let rail_tab = rect_at(&h.state().rects, "button:settingsTab-general");
    let page = rect_at(&h.state().rects, "settings:page");
    assert!(rail_tab.left() < page.left(), "the category rail sits left of the page");
    for (id, _) in lightcraft_workspace_api::settings::TABS {
        assert!(has_rect(&h.state().rects, &format!("button:settingsTab-{id}")), "rail shows {id}");
    }
    h.get_by_label("AI Agents").click();
    h.run_steps(2);
    assert_eq!(h.state().tab, "agents");
}

#[test]
fn slideshow_preview_pins_above_the_page_and_yields_to_filter_results() {
    let mut h = shell_harness(
        ShellState {
            tab: "slideshow".into(),
            rail: false,
            max_height: 800.0,
            preview_min_height: 100.0,
            sections: shell_sections(),
            ..Default::default()
        },
        vec2(1000.0, 900.0),
    );
    h.run_steps(3);
    let preview = rect_at(&h.state().rects, "test:preview");
    let heading = rect_at(&h.state().rects, "heading:Slideshow");
    assert!(!h.state().previews.is_empty());
    assert!(h.state().previews[0] >= 100.0);
    assert!(preview.bottom() <= heading.top(), "the preview stays above the slideshow page");
    assert!(h.state().pages.iter().any(|(tab, pinned)| tab == "slideshow" && *pinned));

    type_filter(&mut h, "monitor");
    assert!(has_rect(&h.state().rects, "settingsFound:display:Monitor profile"));
    assert!(!has_rect(&h.state().rects, "test:preview"), "filter results replace the pinned preview");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "test:preview"));
}

#[test]
fn a_short_slideshow_window_scrolls_the_preview_with_the_page() {
    let mut h = shell_harness(
        ShellState {
            tab: "slideshow".into(),
            rail: false,
            max_height: 180.0,
            preview_min_height: 100.0,
            sections: shell_sections(),
            ..Default::default()
        },
        vec2(1000.0, 300.0),
    );
    h.run_steps(3);
    assert!(h.state().previews.is_empty(), "no room to pin the preview without squeezing out the page");
    assert!(h.state().pages.iter().any(|(tab, pinned)| tab == "slideshow" && !*pinned));
}

struct GeneralUi {
    state: GeneralSettings,
    actions: Vec<GeneralAction>,
    rects: Vec<(String, Rect)>,
}

fn general_state() -> GeneralSettings {
    GeneralSettings {
        languages: vec![LanguageOption { code: "en".into(), name: "English".into() }, LanguageOption { code: "de".into(), name: "Deutsch".into() }],
        language: "en".into(),
        library: LibraryLaunch { location: "/photos/Trip".into(), can_pick_folder: true, at_launch: LaunchLibrary::Last },
        lightroom_import: LightroomImport::Ask,
        startup_view: StartupView::Last,
        show_update_check: true,
        check_for_updates_at_start: true,
        auto_advance: true,
        confirm_delete: true,
        ask_before_move: true,
        close_dialogs_outside: false,
        photocraft_path: String::new(),
        photocraft_file: EditFile::default(),
        external_editor: String::new(),
        external_file: EditFile::default(),
        lens_database: Some(LensDatabase { status: "The lens database is installed.".into(), can_download: false, offer: true }),
    }
}

fn general_harness() -> Harness<'static, GeneralUi> {
    let state = GeneralUi { state: general_state(), actions: Vec::new(), rects: Vec::new() };
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1000.0, 1300.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut GeneralUi| {
            let _ = registry::take_registries(ui.ctx());
            let actions = settings::general::show(
                ui,
                &Tokens::get(ui.ctx()),
                &Labels::default(),
                PageChrome { workspace: true },
                &mut state.state,
                |_, _, _, _| {},
            );
            state.actions.extend(actions);
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        state,
    )
}

#[test]
fn general_view_shows_language_library_editing_and_emits_typed_actions() {
    let mut h = general_harness();
    h.run_steps(3);
    for id in [
        "combo:settingsLanguage",
        "button:settingsOpenLibrary",
        "button:settingsNewLibrary",
        "button:settingsStartup-2",
        "check:settings.autoAdvance",
        "field:photocraftPath",
        "button:photocraftFileFormat-0",
        "button:settingsLensDatabase",
    ] {
        assert!(has_rect(&h.state().rects, id), "General registers {id}");
    }

    let auto = rect_at(&h.state().rects, "check:settings.autoAdvance").center();
    click_at(&mut h, auto);
    assert!(h.state().actions.contains(&GeneralAction::SetAutoAdvance(false)));
    assert!(!h.state().state.auto_advance);

    let format = rect_at(&h.state().rects, "button:photocraftFileFormat-0").center();
    click_at(&mut h, format);
    assert!(h.state().actions.iter().any(|action| matches!(action, GeneralAction::SetPhotocraftFile(file) if file.format == EditFormat::Psd)));
    assert_eq!(h.state().state.photocraft_file.format, EditFormat::Psd);

    h.get_by_label("Open Library…").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Open Library…").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&GeneralAction::OpenLibrary));
}

struct AppearanceUi {
    appearance: AppearanceSettings,
    interface: InterfaceSettings,
    appearance_actions: Vec<AppearanceAction>,
    interface_actions: Vec<InterfaceAction>,
    rects: Vec<(String, Rect)>,
}

fn interface_state() -> InterfaceSettings {
    InterfaceSettings {
        reduce_motion: false,
        reduce_motion_override: false,
        reduce_motion_system_available: true,
        film_names: false,
        film_badges: true,
        grid_badges: GridBadges::Auto,
        show_filenames: false,
        keyword_chips: KeywordChips::Paths,
        navigator: true,
        info_overlay: InfoOverlay::Off,
        temp_scale: TempScale::Standard,
    }
}

fn appearance_harness() -> Harness<'static, AppearanceUi> {
    let state = AppearanceUi {
        appearance: AppearanceSettings::default(),
        interface: interface_state(),
        appearance_actions: Vec::new(),
        interface_actions: Vec::new(),
        rects: Vec::new(),
    };
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1000.0, 1500.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut AppearanceUi| {
            let _ = registry::take_registries(ui.ctx());
            let t = Tokens::get(ui.ctx());
            let labels = Labels::default();
            let chrome = PageChrome { workspace: true };
            state.appearance_actions.extend(settings::appearance::show(ui, &t, &labels, chrome, &mut state.appearance));
            state.interface_actions.extend(settings::appearance::interface(ui, &t, &labels, chrome, &mut state.interface));
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        state,
    )
}

#[test]
fn appearance_and_interface_views_emit_theme_card_motion_and_choice_actions() {
    let mut h = appearance_harness();
    h.run_steps(3);
    for id in [
        "radio:theme-paper",
        "button:settingsAppearance-2",
        "check:settings.reduceMotion",
        "button:settingsGridBadges-2",
        "button:settingsTempScale-2",
    ] {
        assert!(has_rect(&h.state().rects, id), "Appearance/Interface registers {id}");
    }

    let paper = rect_at(&h.state().rects, "radio:theme-paper").center();
    click_at(&mut h, paper);
    assert!(h.state().appearance_actions.contains(&AppearanceAction::SetLightTheme(lightcraft_workspace_api::settings::ThemeId::Paper)));

    let light = rect_at(&h.state().rects, "button:settingsAppearance-2").center();
    click_at(&mut h, light);
    assert!(h.state().appearance_actions.contains(&AppearanceAction::SetMode(lightcraft_workspace_api::settings::AppearanceMode::Light)));
    assert_eq!(h.state().appearance.mode, lightcraft_workspace_api::settings::AppearanceMode::Light);

    let reduce = rect_at(&h.state().rects, "check:settings.reduceMotion").center();
    click_at(&mut h, reduce);
    assert!(h.state().interface_actions.contains(&InterfaceAction::SetReduceMotion(true)));
    assert!(h.state().interface.reduce_motion && h.state().interface.reduce_motion_override);

    let follow = rect_at(&h.state().rects, "button:settings.reduceMotionFollow").center();
    click_at(&mut h, follow);
    assert!(h.state().interface_actions.contains(&InterfaceAction::FollowSystemReduceMotion));
    assert!(!h.state().interface.reduce_motion_override);

    let never = rect_at(&h.state().rects, "button:settingsGridBadges-2").center();
    click_at(&mut h, never);
    assert!(h.state().interface_actions.contains(&InterfaceAction::SetGridBadges(GridBadges::Never)));
    assert_eq!(h.state().interface.grid_badges, GridBadges::Never);
}

struct DisplayUi {
    display: DisplaySettings,
    loupe: LoupeSettings,
    display_actions: Vec<DisplayAction>,
    loupe_actions: Vec<LoupeAction>,
    rects: Vec<(String, Rect)>,
}

fn display_harness() -> Harness<'static, DisplayUi> {
    let state = DisplayUi {
        display: DisplaySettings {
            profile: Some(DisplayProfileInfo {
                path: "/profiles/p3.icc".into(),
                description: "Display P3".into(),
                kind: DisplayKind::MatrixTrc,
                primaries: [[0.68, 0.32], [0.265, 0.69], [0.15, 0.06]],
                is_screen: false,
            }),
            error: Some("diagnostic".into()),
            selected_profile: "/profiles/p3.icc".into(),
            can_pick: true,
            has_screen_profile: true,
            linux_profile_hint: true,
        },
        loupe: LoupeSettings { info_overlay: InfoOverlay::Basic, info: LoupeInfo::default(), messages: true },
        display_actions: Vec::new(),
        loupe_actions: Vec::new(),
        rects: Vec::new(),
    };
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1000.0, 1600.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut DisplayUi| {
            let _ = registry::take_registries(ui.ctx());
            let t = Tokens::get(ui.ctx());
            let labels = Labels::default();
            state.display_actions.extend(settings::display::show(ui, &t, &labels, &mut state.display));
            state.loupe_actions.extend(settings::display::view_options(ui, &t, &labels, PageChrome { workspace: true }, &mut state.loupe));
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        state,
    )
}

#[test]
fn display_and_loupe_views_emit_profile_and_view_option_actions() {
    let mut h = display_harness();
    h.run_steps(3);
    for id in [
        "button:settingsDisplayProfile",
        "button:settingsDisplayProfileNone",
        "text:settingsDisplayFile",
        "combo:viewOptionsInfo1Line1",
        "button:viewOptionsInfo-1",
        "check:viewOptions.loupeMessages",
    ] {
        assert!(has_rect(&h.state().rects, id), "Display/View Options registers {id}");
    }

    h.get_by_label("Choose Profile…").click();
    h.run_steps(2);
    assert_eq!(h.state().display_actions, [DisplayAction::ChooseProfile]);

    let reset = rect_at(&h.state().rects, "button:settingsDisplayProfileNone").center();
    click_at(&mut h, reset);
    assert!(h.state().display_actions.contains(&DisplayAction::ClearProfile));

    let exposure = rect_at(&h.state().rects, "button:viewOptionsInfo-1").center();
    click_at(&mut h, exposure);
    assert!(h.state().loupe_actions.contains(&LoupeAction::SetInfoOverlay(InfoOverlay::Exposure)));
    assert_eq!(h.state().loupe.info_overlay, InfoOverlay::Exposure);

    let messages = rect_at(&h.state().rects, "check:viewOptions.loupeMessages").center();
    click_at(&mut h, messages);
    assert!(h.state().loupe_actions.contains(&LoupeAction::SetMessages(false)));
    assert!(!h.state().loupe.messages);
}

struct LibrariesUi {
    launch: LibraryLaunch,
    recent: Vec<RecentLibrary>,
    launch_actions: Vec<LibraryAction>,
    recent_actions: Vec<LibraryAction>,
    backup_actions: Vec<LibraryAction>,
    rects: Vec<(String, Rect)>,
}

fn libraries_harness() -> Harness<'static, LibrariesUi> {
    let state = LibrariesUi {
        launch: LibraryLaunch { location: "/photos/Trip".into(), can_pick_folder: true, at_launch: LaunchLibrary::Last },
        recent: vec![
            RecentLibrary {
                path: "/photos/Trip".into(),
                name: "Trip".into(),
                exists: Some(true),
                checking: false,
                open: false,
                last_opened: Some("2026-12-20T08:00:00Z".into()),
            },
            RecentLibrary { path: "/photos/Gone".into(), name: "Gone".into(), exists: Some(false), checking: false, open: false, last_opened: None },
        ],
        launch_actions: Vec::new(),
        recent_actions: Vec::new(),
        backup_actions: Vec::new(),
        rects: Vec::new(),
    };
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1000.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut LibrariesUi| {
            let _ = registry::take_registries(ui.ctx());
            let t = Tokens::get(ui.ctx());
            let labels = Labels::default();
            state.launch_actions.extend(settings::libraries::launch_section(
                ui,
                &t,
                &labels,
                PageChrome { workspace: true },
                &mut state.launch,
                |_, _, _, _| {},
            ));
            state.recent_actions.extend(settings::libraries::recent_list(ui, &t, &labels, &state.recent));
            state.backup_actions.extend(settings::libraries::backup_actions(ui, &labels, true, true, true));
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        state,
    )
}

#[test]
fn libraries_view_emits_launch_recent_and_backup_actions() {
    let mut h = libraries_harness();
    h.run_steps(3);
    for id in [
        "button:settingsOpenLibrary",
        "button:settingsNewLibrary",
        "button:settingsAtLaunch-1",
        "button:recentLibrary-0",
        "button:forgetRecentLibrary-1",
        "button:clearRecentLibraries",
        "button:settingsBackupLibrary",
        "button:settingsRestoreLibrary",
        "button:settingsArchiveLibrary",
    ] {
        assert!(has_rect(&h.state().rects, id), "Libraries registers {id}");
    }

    let open = rect_at(&h.state().rects, "button:settingsOpenLibrary").center();
    click_at(&mut h, open);
    let new = rect_at(&h.state().rects, "button:settingsNewLibrary").center();
    click_at(&mut h, new);
    let ask = rect_at(&h.state().rects, "button:settingsAtLaunch-1").center();
    click_at(&mut h, ask);
    assert!(h.state().launch_actions.contains(&LibraryAction::Open));
    assert!(h.state().launch_actions.contains(&LibraryAction::New));
    assert!(h.state().launch_actions.contains(&LibraryAction::SetAtLaunch(LaunchLibrary::Ask)));
    assert_eq!(h.state().launch.at_launch, LaunchLibrary::Ask);

    let open_recent = rect_at(&h.state().rects, "button:recentLibrary-0").center();
    click_at(&mut h, open_recent);
    assert!(h.state().recent_actions.contains(&LibraryAction::OpenPath("/photos/Trip".into())));
    let unavailable = h.state().recent_actions.len();
    let gone = rect_at(&h.state().rects, "button:recentLibrary-1").center();
    click_at(&mut h, gone);
    assert_eq!(h.state().recent_actions.len(), unavailable, "a missing library row does not open");
    let forget = rect_at(&h.state().rects, "button:forgetRecentLibrary-1").center();
    click_at(&mut h, forget);
    assert!(h.state().recent_actions.contains(&LibraryAction::Forget("/photos/Gone".into())));
    let clear = rect_at(&h.state().rects, "button:clearRecentLibraries").center();
    click_at(&mut h, clear);
    assert!(h.state().recent_actions.contains(&LibraryAction::ClearRecent));

    let backup = rect_at(&h.state().rects, "button:settingsBackupLibrary").center();
    click_at(&mut h, backup);
    let restore = rect_at(&h.state().rects, "button:settingsRestoreLibrary").center();
    click_at(&mut h, restore);
    let archive = rect_at(&h.state().rects, "button:settingsArchiveLibrary").center();
    click_at(&mut h, archive);
    assert!(h.state().backup_actions.contains(&LibraryAction::Backup));
    assert!(h.state().backup_actions.contains(&LibraryAction::Restore));
    assert!(h.state().backup_actions.contains(&LibraryAction::Archive));
}

struct AgentsUi {
    state: AgentsSettings,
    actions: Vec<AgentAction>,
    rects: Vec<(String, Rect)>,
}

fn agents_harness(state: AgentsSettings) -> Harness<'static, AgentsUi> {
    let state = AgentsUi { state, actions: Vec::new(), rects: Vec::new() };
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1000.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut AgentsUi| {
            let _ = registry::take_registries(ui.ctx());
            let actions = settings::agents::show(ui, &Tokens::get(ui.ctx()), &Labels::default(), &mut state.state);
            state.actions.extend(actions);
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        state,
    )
}

fn agent_view_state() -> AgentsSettings {
    AgentsSettings {
        supported: true,
        status: AgentStatus { mcp_flag: true, allowed: true, launch_flags: false, port: Some(41_234), problem: None },
        settings: AgentSettings::default(),
        preview_sharing: true,
        mcp_snippet: "craftone-cli mcp --automation-read-root /photos/allowed --automation-write-root /photos/allowed".into(),
    }
}

#[test]
fn agents_view_shows_status_and_emits_root_and_closed_app_actions() {
    let mut h = agents_harness(agent_view_state());
    h.run_steps(3);
    assert!(h.query_by_label("Agents can connect on 127.0.0.1:41234.").is_some());
    for id in ["field:agentsReadRoot", "field:agentsWriteRoot", "dropdown:agentsWhenAppClosed"] {
        assert!(has_rect(&h.state().rects, id), "Agents registers {id}");
    }

    let read_root = rect_at(&h.state().rects, "field:agentsReadRoot").center();
    click_at(&mut h, read_root);
    h.event(Event::Text("/photos/allowed".into()));
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&AgentAction::SetReadRoot("/photos/allowed".into())));
    assert_eq!(h.state().state.settings.read_root, "/photos/allowed");

    let closed = rect_at(&h.state().rects, "dropdown:agentsWhenAppClosed").center();
    click_at(&mut h, closed);
    h.run_steps(2);
    h.get_by_label("Work without a window").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&AgentAction::SetWhenAppClosed(WhenAppClosed::Headless)));
    assert_eq!(h.state().state.settings.when_app_closed, WhenAppClosed::Headless);
}

#[test]
fn agents_view_explains_when_the_launcher_switch_or_desktop_is_unavailable() {
    let mut h = agents_harness(AgentsSettings { supported: true, status: Default::default(), settings: Default::default(), ..Default::default() });
    h.run_steps(2);
    assert!(h.query_by_label("AI apps reach the open Craftone window once ArtCraft Launcher › Settings › AI agents is available on this computer. Until then they work with Craftone without a window.").is_some());
    assert!(!has_rect(&h.state().rects, "field:agentsReadRoot"));

    h.state_mut().state.supported = false;
    h.run_steps(2);
    assert!(h.query_by_label("AI apps work with the desktop app; the web version has no connection for them.").is_some());
    assert!(!has_rect(&h.state().rects, "field:agentsReadRoot"));
}

struct PreviewAgentsUi {
    state: AgentsSettings,
    settings_actions: Vec<AgentAction>,
    ui_actions: Vec<AgentsAction>,
    pass: Pass,
    rects: Vec<(String, Rect)>,
}

fn preview_agents_harness(state: AgentsSettings) -> Harness<'static, PreviewAgentsUi> {
    let state = PreviewAgentsUi { state, settings_actions: Vec::new(), ui_actions: Vec::new(), pass: Pass::Real, rects: Vec::new() };
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1000.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut PreviewAgentsUi| {
            let _ = registry::take_registries(ui.ctx());
            let labels = Labels::default();
            let t = Tokens::get(ui.ctx());
            let (settings_actions, ui_actions) = match state.pass {
                Pass::Real => settings::agents::show_actions(ui, &t, &labels, &mut state.state),
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                    settings::agents::show_actions(&mut child, &t, &labels, &mut state.state)
                }
                Pass::Measure => {
                    let ctx = ui.ctx().clone();
                    let mut out: (Vec<AgentAction>, Vec<AgentsAction>) = (Vec::new(), Vec::new());
                    craft::ui::runtime::measure::run(&ctx, || {
                        out = settings::agents::show_actions(ui, &t, &labels, &mut state.state);
                    });
                    out
                }
            };
            state.settings_actions.extend(settings_actions);
            state.ui_actions.extend(ui_actions);
            if state.pass == Pass::Real {
                state.rects = registry::take_registries(ui.ctx()).0;
            }
        },
        state,
    )
}

#[test]
fn agents_preview_sharing_toggle_emits_an_action_and_stays_measurement_pure() {
    let mut h = preview_agents_harness(agent_view_state());
    h.run_steps(3);
    assert!(h.query_by_label("Allow agents to view photo previews").is_some());
    assert!(
        h.query_by_label("When off, agents can inspect metadata and organize photos, but cannot receive rendered images or screenshots.").is_some()
    );
    assert!(h.query_by_label("MCP connection").is_some());
    assert!(h.query_by_label("craftone-cli mcp --automation-read-root /photos/allowed --automation-write-root /photos/allowed").is_some());
    assert!(has_rect(&h.state().rects, "button:agentsCopyMcpSnippet"), "the non-empty snippet has a Copy button");

    let toggle = rect_at(&h.state().rects, "check:agentsPreviewSharing").center();
    click_at(&mut h, toggle);
    h.run_steps(2);
    assert_eq!(h.state().ui_actions, [AgentsAction::SetPreviewSharing(false)]);
    assert!(!h.state().state.preview_sharing);
    assert!(h.state().settings_actions.is_empty(), "preview sharing is not an agent-settings.json change");

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().ui_actions.clear();
        h.state_mut().settings_actions.clear();
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().ui_actions.is_empty(), "{pass:?} emitted a preview-sharing action");
        assert!(h.state().settings_actions.is_empty(), "{pass:?} emitted an agent-settings action");
        assert!(!h.state().state.preview_sharing, "{pass:?} changed preview sharing");
    }

    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    let toggle = rect_at(&h.state().rects, "check:agentsPreviewSharing").center();
    click_at(&mut h, toggle);
    h.run_steps(2);
    assert_eq!(h.state().ui_actions, [AgentsAction::SetPreviewSharing(true)]);
    assert!(h.state().state.preview_sharing);
}

#[test]
fn agents_mcp_section_is_hidden_without_a_snippet() {
    let mut state = agent_view_state();
    state.mcp_snippet.clear();
    let mut h = preview_agents_harness(state);
    h.run_steps(3);
    assert!(h.query_by_label("MCP connection").is_none());
    assert!(!has_rect(&h.state().rects, "button:agentsCopyMcpSnippet"));
    assert!(h.query_by_label("Allow agents to view photo previews").is_some());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Real,
    Sizing,
    Measure,
}

struct PurityUi {
    pass: Pass,
    general: GeneralSettings,
    appearance: AppearanceSettings,
    interface: InterfaceSettings,
    display: DisplaySettings,
    loupe: LoupeSettings,
    launch: LibraryLaunch,
    recent: Vec<RecentLibrary>,
    agents: AgentsSettings,
    actions: Vec<String>,
    rects: Vec<(String, Rect)>,
}

impl PurityUi {
    fn snapshot(&self) -> String {
        format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
            self.general, self.appearance, self.interface, self.display, self.loupe, self.launch, self.recent, self.agents
        )
    }
}

fn purity_state() -> PurityUi {
    PurityUi {
        pass: Pass::Real,
        general: general_state(),
        appearance: AppearanceSettings::default(),
        interface: interface_state(),
        display: DisplaySettings {
            profile: Some(DisplayProfileInfo {
                path: "/profiles/p3.icc".into(),
                description: "Display P3".into(),
                kind: DisplayKind::MatrixTrc,
                primaries: [[0.68, 0.32], [0.265, 0.69], [0.15, 0.06]],
                is_screen: false,
            }),
            error: None,
            selected_profile: "/profiles/p3.icc".into(),
            can_pick: true,
            has_screen_profile: true,
            linux_profile_hint: true,
        },
        loupe: LoupeSettings { info_overlay: InfoOverlay::Basic, info: LoupeInfo::default(), messages: true },
        launch: LibraryLaunch { location: "/photos/Trip".into(), can_pick_folder: true, at_launch: LaunchLibrary::Last },
        recent: vec![RecentLibrary {
            path: "/photos/Trip".into(),
            name: "Trip".into(),
            exists: Some(true),
            checking: false,
            open: true,
            last_opened: None,
        }],
        agents: agent_view_state(),
        actions: Vec::new(),
        rects: Vec::new(),
    }
}

fn draw_all_settings(ui: &mut Ui, state: &mut PurityUi) {
    let t = Tokens::get(ui.ctx());
    let labels = Labels::default();
    let chrome = PageChrome { workspace: true };
    let actions = settings::general::show(ui, &t, &labels, chrome, &mut state.general, |_, _, _, _| {});
    state.actions.extend(actions.iter().map(|action| format!("{action:?}")));
    state.actions.extend(settings::appearance::show(ui, &t, &labels, chrome, &mut state.appearance).iter().map(|action| format!("{action:?}")));
    state.actions.extend(settings::appearance::interface(ui, &t, &labels, chrome, &mut state.interface).iter().map(|action| format!("{action:?}")));
    state.actions.extend(settings::display::show(ui, &t, &labels, &mut state.display).iter().map(|action| format!("{action:?}")));
    state.actions.extend(settings::display::view_options(ui, &t, &labels, chrome, &mut state.loupe).iter().map(|action| format!("{action:?}")));
    // General embeds the shared launch section; draw the remaining library surfaces beside it.
    state.actions.extend(settings::libraries::recent_list(ui, &t, &labels, &state.recent).iter().map(|action| format!("{action:?}")));
    state.actions.extend(settings::libraries::backup_actions(ui, &labels, true, true, true).iter().map(|action| format!("{action:?}")));
    state.actions.extend(settings::agents::show(ui, &t, &labels, &mut state.agents).iter().map(|action| format!("{action:?}")));
}

fn purity_harness() -> Harness<'static, PurityUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1100.0, 4000.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut PurityUi| {
            let _ = registry::take_registries(ui.ctx());
            match state.pass {
                Pass::Real => draw_all_settings(ui, state),
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                    draw_all_settings(&mut child, state);
                }
                Pass::Measure => {
                    let ctx = ui.ctx().clone();
                    craft::ui::runtime::measure::run(&ctx, || draw_all_settings(ui, state));
                }
            }
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        purity_state(),
    )
}

#[test]
fn all_core_views_keep_sizing_and_measurement_passes_pure() {
    let mut h = purity_harness();
    h.run_steps(3);
    assert!(has_rect(&h.state().rects, "button:settingsDisplayProfile"));
    h.get_by_label("Choose Profile…").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Choose Profile…").is_focused());
    let snapshot = h.state().snapshot();

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().actions.is_empty(), "{pass:?} emitted an action");
        assert!(h.state().rects.is_empty(), "{pass:?} published live automation aliases: {:?}", h.state().rects);
        assert_eq!(h.state().snapshot(), snapshot, "{pass:?} changed a settings snapshot");
        assert!(h.ctx.memory(|memory| memory.focused()).is_none(), "{pass:?} took keyboard focus");
    }

    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state().actions.is_empty());
    assert!(has_rect(&h.state().rects, "button:settingsDisplayProfile"), "controls return after speculative passes");
    h.get_by_label("Choose Profile…").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Choose Profile…").is_focused());
}

fn select_all<S>(h: &mut Harness<'_, S>) {
    h.key_press_modifiers(Modifiers { ctrl: true, command: true, ..Modifiers::NONE }, Key::A);
    h.run_steps(2);
}

fn replace_text_at<S>(h: &mut Harness<'_, S>, at: Pos2, text: &str) {
    click_at(h, at);
    h.run_steps(2);
    select_all(h);
    h.event(Event::Text(text.to_owned()));
    h.run_steps(2);
}

fn performance_state() -> PerformanceSettings {
    PerformanceSettings {
        compose_window: Some(false),
        gpu_enabled: false,
        gpu_starting: false,
        gpu_status: "GPU: test adapter".into(),
        preview_limit: 0,
        memory_mb: 0,
        automatic_memory_mb: 8192,
        hot_pixel_limit: HOT_PIXEL_LIMIT_DEFAULT,
        forget_local_days: 0,
        cache: PreviewCacheSettings { cache_mb: 3000, automatic_gb: 12, used_bytes: Some(1_572_864) },
        smart_previews: Some(SmartPreviewLocation {
            path: "/photos/smart".into(),
            available: true,
            custom: true,
            count: 2,
            bytes: 4 * 1_048_576,
            summary: "2 smart previews · 4.0 MB".into(),
            existing: SmartPreviewExisting::Move,
            can_pick: true,
        }),
        prep: PrepSettings::default(),
        prep_own: false,
        prep_library_open: true,
        ai_masks: Some(AiMasksSettings { run_on: AiMaskRunOn::Auto, device: "GPU (test)".into(), last_photo: "0.4 s".into() }),
    }
}

struct PerformanceUi {
    state: PerformanceSettings,
    actions: Vec<PerformanceAction>,
    rects: Vec<(String, Rect)>,
}

fn performance_harness() -> Harness<'static, PerformanceUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1100.0, 2800.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut PerformanceUi| {
            let _ = registry::take_registries(ui.ctx());
            let actions =
                settings::performance::show(ui, &Tokens::get(ui.ctx()), &Labels::default(), PageChrome { workspace: true }, &mut state.state);
            state.actions.extend(actions);
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        PerformanceUi { state: performance_state(), actions: Vec::new(), rects: Vec::new() },
    )
}

fn performance_rendering_and_cache_controls(h: &mut Harness<'static, PerformanceUi>) {
    let compose = rect_at(&h.state().rects, "check:settings.composeWindow").center();
    click_at(h, compose);
    assert_eq!(h.state().state.compose_window, Some(true));
    assert!(h.state().actions.contains(&PerformanceAction::SetComposeWindow(true)));

    let gpu = rect_at(&h.state().rects, "check:settings.gpu").center();
    click_at(h, gpu);
    assert!(h.state().state.gpu_enabled);
    assert!(h.state().actions.contains(&PerformanceAction::SetGpu(true)));
    h.get_by_label("Use the GPU for rendering").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Use the GPU for rendering").is_focused());
    h.key_press(Key::Space);
    h.run_steps(2);
    assert!(!h.state().state.gpu_enabled);
    assert!(h.state().actions.contains(&PerformanceAction::SetGpu(false)));
    assert!(h.get_by_label("Use the GPU for rendering").is_focused(), "keyboard activation keeps focus on the checkbox");

    let preview = rect_at(&h.state().rects, "button:settingsPreview-2").center();
    click_at(h, preview);
    assert_eq!(h.state().state.preview_limit, 2560);
    let memory = rect_at(&h.state().rects, "button:settingsMemory-2").center();
    click_at(h, memory);
    assert_eq!(h.state().state.memory_mb, 1024);
    let hot = rect_at(&h.state().rects, "button:settingsHotPixels-4").center();
    click_at(h, hot);
    assert_eq!(h.state().state.hot_pixel_limit, 1.0);

    let custom_cache = rect_at(&h.state().rects, "button:settingsCache-7").center();
    click_at(h, custom_cache);
    assert_eq!(h.state().state.cache.cache_mb, 3000);
    let cache = rect_at(&h.state().rects, "button:settingsCache-0").center();
    click_at(h, cache);
    h.run_steps(2);
    assert_eq!(h.state().state.cache.cache_mb, 512);
    let automatic = rect_at(&h.state().rects, "button:settingsCache-7").center();
    click_at(h, automatic);
    assert_eq!(h.state().state.cache.cache_mb, 0);
    assert!(h.state().actions.contains(&PerformanceAction::SetCacheMb(0)));
    let clear = rect_at(&h.state().rects, "button:settingsClearCache").center();
    click_at(h, clear);
    assert!(h.state().actions.contains(&PerformanceAction::ClearPreviewCache));
}

fn performance_prep_and_ai_controls(h: &mut Harness<'static, PerformanceUi>) {
    let own = rect_at(&h.state().rects, "check:settings.prepOwn").center();
    click_at(h, own);
    assert!(h.state().state.prep_own);
    let culling_previews = rect_at(&h.state().rects, "check:settings.prep.culling.previews").center();
    click_at(h, culling_previews);
    assert!(!h.state().state.prep.culling.previews);
    let culling_ahead = rect_at(&h.state().rects, "button:settingsPrepAhead-culling-3").center();
    click_at(h, culling_ahead);
    assert_eq!(h.state().state.prep.culling.ahead, 10);
    let culling_scope = rect_at(&h.state().rects, "button:settingsPrepScope-culling-1").center();
    click_at(h, culling_scope);
    assert_eq!(h.state().state.prep.culling.scope, PrepScope::Marked);
    let develop_ahead = rect_at(&h.state().rects, "button:settingsPrepAhead-develop-4").center();
    click_at(h, develop_ahead);
    assert_eq!(h.state().state.prep.develop_ahead, 5);
    let develop_scope = rect_at(&h.state().rects, "button:settingsPrepScope-develop-2").center();
    click_at(h, develop_scope);
    assert_eq!(h.state().state.prep.develop_scope, PrepScope::OnScreen);
    assert!(h.state().actions.contains(&PerformanceAction::SetPrep(PrepChange::Ahead { mode: PrepMode::Culling, ahead: 10 })));

    let forget = rect_at(&h.state().rects, "button:settingsForgetLocal-2").center();
    click_at(h, forget);
    assert_eq!(h.state().state.forget_local_days, 30);
    assert!(h.state().actions.contains(&PerformanceAction::SetForgetLocalDays(30)));
    let existing = rect_at(&h.state().rects, "button:settingsSmartExisting-1").center();
    click_at(h, existing);
    assert_eq!(h.state().state.smart_previews.as_ref().map(|location| location.existing), Some(SmartPreviewExisting::Leave));
    let choose = rect_at(&h.state().rects, "button:settingsSmartChoose").center();
    click_at(h, choose);
    let reset = rect_at(&h.state().rects, "button:settingsSmartReset").center();
    click_at(h, reset);
    assert!(h.state().actions.contains(&PerformanceAction::ChooseSmartPreviewsFolder));
    assert!(h.state().actions.contains(&PerformanceAction::ResetSmartPreviewsFolder));
    let ai = rect_at(&h.state().rects, "button:settingsAiMasksRunOn-1").center();
    click_at(h, ai);
    assert_eq!(h.state().state.ai_masks.as_ref().map(|masks| masks.run_on), Some(AiMaskRunOn::Cpu));
    assert!(h.state().actions.contains(&PerformanceAction::SetAiMasksRunOn(AiMaskRunOn::Cpu)));
}

#[test]
fn performance_view_emits_typed_actions_and_preserves_keyboard_focus() {
    let mut h = performance_harness();
    h.run_steps(3);
    for id in [
        "heading:Rendering",
        "check:settings.composeWindow",
        "check:settings.gpu",
        "button:settingsPreview-2",
        "button:settingsMemory-2",
        "button:settingsHotPixels-4",
        "heading:Preview cache",
        "button:settingsCache-0",
        "button:settingsClearCache",
        "heading:Prepare photos in the background",
        "check:settings.prepOwn",
        "check:settings.prep.culling.previews",
        "button:settingsPrepAhead-culling-3",
        "button:settingsPrepScope-culling-1",
        "heading:Local folders",
        "button:settingsForgetLocal-2",
        "heading:Smart previews",
        "text:settingsSmartFolder",
        "button:settingsSmartExisting-1",
        "button:settingsSmartChoose",
        "button:settingsSmartReset",
        "heading:AI masks",
        "button:settingsAiMasksRunOn-1",
        "settings:aiMasksDevice",
        "settings:aiMasksTime",
    ] {
        assert!(has_rect(&h.state().rects, id), "Performance registers {id}");
    }
    assert!(h.query_by_label("2 smart previews · 4.0 MB").is_some(), "the supplied summary line is rendered verbatim");
    assert!(h.query_by_label("1.5 MB").is_some());
    performance_rendering_and_cache_controls(&mut h);
    performance_prep_and_ai_controls(&mut h);
}

fn import_state() -> ImportSettings {
    ImportSettings {
        presets: vec![
            PresetEntry { id: "p1".into(), name: "Warm".into(), group: "Color".into(), builtin: true, favorite: false },
            PresetEntry { id: "p2".into(), name: "Cool".into(), group: "Color".into(), builtin: false, favorite: true },
        ],
        preset_cache_key: 1,
        raw_preset: Some("p1".into()),
        per_camera: true,
        cameras: vec!["Canon R5".into(), "Nikon Z8".into()],
        camera_defaults: vec![CameraDefault { camera: "Canon R5".into(), preset: Some("p1".into()) }],
        other_preset: None,
        copyright: "Old Copyright".into(),
        creator: "Old Creator".into(),
        metadata_presets: vec!["Travel".into()],
        metadata_preset: Some("Travel".into()),
        xmp: XmpSettings { auto_write: false, naming: XmpNaming::Stem, region_frame: RegionFrame::Detect },
        import_dropped_directly: false,
        show_on_card: true,
        auto_folder: Some("/photos/incoming".into()),
        auto_copy: false,
        auto_album: Some("Inbox".into()),
        auto_import_error: Some(AutoImportError { folder: "/photos/incoming".into(), reason: "Permission denied".into() }),
        can_pick_folder: true,
        library_open: false,
        draft_scope: 7,
    }
}

struct ImportUi {
    state: ImportSettings,
    enabled: bool,
    actions: Vec<ImportAction>,
    rects: Vec<(String, Rect)>,
}

fn import_harness() -> Harness<'static, ImportUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1100.0, 2500.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut ImportUi| {
            let _ = registry::take_registries(ui.ctx());
            let actions = ui
                .add_enabled_ui(state.enabled, |ui| {
                    settings::import::show(ui, &Tokens::get(ui.ctx()), &Labels::default(), PageChrome { workspace: true }, &mut state.state)
                })
                .inner;
            state.actions.extend(actions);
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        ImportUi { state: import_state(), enabled: true, actions: Vec::new(), rects: Vec::new() },
    )
}

fn import_selector_actions(h: &mut Harness<'static, ImportUi>) {
    let raw = rect_at(&h.state().rects, "combo:settingsRawPreset").center();
    click_at(h, raw);
    h.run_steps(2);
    h.get_by_role_and_label(Role::ListBoxOption, "Cool").click();
    h.run_steps(3);
    assert_eq!(h.state().state.raw_preset.as_deref(), Some("p2"));
    assert!(h.state().actions.contains(&ImportAction::SetRawPreset(Some("p2".into()))));

    let camera = rect_at(&h.state().rects, "combo:settingsCamera-0").center();
    click_at(h, camera);
    h.run_steps(2);
    h.get_by_role_and_label(Role::ListBoxOption, "Cool").click();
    h.run_steps(3);
    assert!(h.state().actions.contains(&ImportAction::SetCamera { camera: "Canon R5".into(), preset: Some("p2".into()), remove: false }));
    let camera = rect_at(&h.state().rects, "combo:settingsCamera-0").center();
    click_at(h, camera);
    h.run_steps(2);
    h.get_by_role_and_label(Role::ListBoxOption, "Same as raw default").click();
    h.run_steps(3);
    assert!(h.state().actions.contains(&ImportAction::SetCamera { camera: "Canon R5".into(), preset: None, remove: true }));

    let meta = rect_at(&h.state().rects, "combo:settingsMetaPreset").center();
    click_at(h, meta);
    h.run_steps(2);
    h.get_by_role_and_label(Role::ListBoxOption, "None").click();
    h.run_steps(3);
    assert_eq!(h.state().state.metadata_preset, None);
    assert!(h.state().actions.contains(&ImportAction::SetMetadataPreset(None)));
    let frame = rect_at(&h.state().rects, "combo:settingsRegionFrame").center();
    click_at(h, frame);
    h.run_steps(2);
    h.get_by_role_and_label(Role::ListBoxOption, "The photo as stored, before it is turned").click();
    h.run_steps(3);
    assert_eq!(h.state().state.xmp.region_frame, RegionFrame::Stored);
    assert!(h.state().actions.contains(&ImportAction::SetRegionFrame(RegionFrame::Stored)));
}

fn import_text_drafts(h: &mut Harness<'static, ImportUi>) {
    let copyright = rect_at(&h.state().rects, "field:settings.copyright").center();
    replace_text_at(h, copyright, "Discard");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().state.copyright, "Old Copyright");
    assert!(!h.state().actions.iter().any(|action| matches!(action, ImportAction::SetCopyright(_))));
    let copyright = rect_at(&h.state().rects, "field:settings.copyright").center();
    replace_text_at(h, copyright, "  New Copyright  ");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().state.copyright, "New Copyright");
    assert!(h.state().actions.contains(&ImportAction::SetCopyright("New Copyright".into())));
    let creator = rect_at(&h.state().rects, "field:settings.creator").center();
    replace_text_at(h, creator, "New Creator");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().state.creator, "New Creator");
    assert!(h.state().actions.contains(&ImportAction::SetCreator("New Creator".into())));

    let album = rect_at(&h.state().rects, "field:settingsAutoAlbum").center();
    replace_text_at(h, album, "  Trip Album  ");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().state.auto_album.as_deref(), Some("Trip Album"));
    assert!(h.state().actions.contains(&ImportAction::SetAutoAlbum("Trip Album".into())));
    let album = rect_at(&h.state().rects, "field:settingsAutoAlbum").center();
    replace_text_at(h, album, "Discard");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().state.auto_album.as_deref(), Some("Trip Album"));
}

fn import_auto_import_and_disabled(h: &mut Harness<'static, ImportUi>) {
    for (id, action) in [
        ("check:settings.autoWriteXmp", ImportAction::SetAutoWriteXmp(true)),
        ("button:settingsXmpNaming-1", ImportAction::SetXmpNaming(XmpNaming::Full)),
        ("check:settings.importDropped", ImportAction::SetImportDropped(true)),
        ("check:settings.importOnCard", ImportAction::SetShowOnCard(false)),
        ("check:settingsAutoCopy", ImportAction::SetAutoCopy(true)),
    ] {
        let at = rect_at(&h.state().rects, id).center();
        click_at(h, at);
        h.run_steps(2);
        assert!(h.state().actions.contains(&action), "clicking {id} emits {action:?}");
    }
    assert!(h.state().state.xmp.auto_write && h.state().state.xmp.naming == XmpNaming::Full);
    assert!(h.state().state.import_dropped_directly && !h.state().state.show_on_card && h.state().state.auto_copy);
    let choose = rect_at(&h.state().rects, "button:settingsAutoFolder").center();
    click_at(h, choose);
    assert!(h.state().actions.contains(&ImportAction::ChooseAutoImportFolder));
    let off = rect_at(&h.state().rects, "button:settingsAutoOff").center();
    click_at(h, off);
    h.run_steps(2);
    assert_eq!(h.state().state.auto_folder, None);
    assert!(h.state().state.auto_import_error.is_none());
    assert!(h.state().actions.contains(&ImportAction::TurnOffAutoImport));
    assert!(!has_rect(&h.state().rects, "check:settingsAutoCopy"), "turning auto import off hides its dependent controls");
    assert!(!has_rect(&h.state().rects, "field:settingsAutoAlbum"));

    let per_camera = rect_at(&h.state().rects, "check:settings.perCamera").center();
    click_at(h, per_camera);
    h.run_steps(2);
    assert!(!h.state().state.per_camera);
    assert!(!has_rect(&h.state().rects, "combo:settingsCamera-0"));

    let before = h.state().state.clone();
    let action_count = h.state().actions.len();
    h.state_mut().enabled = false;
    h.run_steps(2);
    let disabled_at = rect_at(&h.state().rects, "check:settings.autoWriteXmp").center();
    click_at(h, disabled_at);
    let raw = rect_at(&h.state().rects, "combo:settingsRawPreset").center();
    click_at(h, raw);
    h.run_steps(2);
    assert_eq!(h.state().actions.len(), action_count, "disabled Import controls emit nothing");
    assert_eq!(h.state().state, before);
}

#[test]
fn import_view_adapts_presets_drafts_and_auto_import_controls() {
    let mut h = import_harness();
    h.run_steps(3);
    for id in [
        "heading:Raw defaults",
        "combo:settingsRawPreset",
        "check:settings.perCamera",
        "combo:settingsCamera-0",
        "combo:settingsOtherPreset",
        "heading:Metadata",
        "field:settings.copyright",
        "field:settings.creator",
        "combo:settingsMetaPreset",
        "heading:XMP sidecars",
        "check:settings.autoWriteXmp",
        "button:settingsXmpNaming-1",
        "combo:settingsRegionFrame",
        "check:settings.importDropped",
        "check:settings.importOnCard",
        "heading:Auto Import",
        "text:settingsAutoFolder",
        "button:settingsAutoFolder",
        "button:settingsAutoOff",
        "check:settingsAutoCopy",
        "field:settingsAutoAlbum",
    ] {
        assert!(has_rect(&h.state().rects, id), "Import registers {id}");
    }
    assert!(h.query_by_label("Can't read this folder: Permission denied").is_some());
    assert!(h.query_by_label("In-memory session: these settings last until Craftone quits.").is_some());
    import_selector_actions(&mut h);
    import_text_drafts(&mut h);
    import_auto_import_and_disabled(&mut h);
}

fn map_state() -> MapSettings {
    MapSettings {
        sources: vec![
            MapSourceOption { id: "osm".into(), label: "OpenStreetMap".into() },
            MapSourceOption { id: "opentopomap".into(), label: "OpenTopoMap".into() },
            MapSourceOption { id: "offline".into(), label: "Offline (no tiles)".into() },
        ],
        current_id: "osm".into(),
        custom: false,
        custom_source: Some(MapCustomSource {
            url_template: "https://tiles.example/{z}/{x}/{y}.png".into(),
            attribution: "Example Maps".into(),
            max_zoom: 18,
        }),
        cache: Some(MapCacheInfo { bytes: 10 * 1_048_576, tiles: 42 }),
        esri_key_set: false,
    }
}

struct MapUi {
    state: MapSettings,
    draft: MapDraft,
    actions: Vec<MapAction>,
    rects: Vec<(String, Rect)>,
}

fn map_harness() -> Harness<'static, MapUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1100.0, 1800.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut MapUi| {
            let _ = registry::take_registries(ui.ctx());
            let actions = settings::map::show(
                ui,
                &Tokens::get(ui.ctx()),
                &Labels::default(),
                PageChrome { workspace: true },
                &mut state.state,
                &mut state.draft,
            );
            state.actions.extend(actions);
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        MapUi { state: map_state(), draft: MapDraft::default(), actions: Vec::new(), rects: Vec::new() },
    )
}

fn map_custom_source_flow(h: &mut Harness<'static, MapUi>) {
    let opentopo = rect_at(&h.state().rects, "settings:mapSource:opentopomap").center();
    click_at(h, opentopo);
    h.run_steps(2);
    assert_eq!(h.state().state.current_id, "opentopomap");
    assert!(h.state().actions.contains(&MapAction::SelectSource("opentopomap".into())));

    let template = rect_at(&h.state().rects, "field:mapTemplate").center();
    replace_text_at(h, template, "https://changed.example/{z}/{x}/{y}.png");
    assert_eq!(h.state().draft.template, "https://changed.example/{z}/{x}/{y}.png", "typing keeps the draft across frames");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().draft.template, "https://tiles.example/{z}/{x}/{y}.png", "Escape restores the draft from before the edit");
    assert!(!h.state().actions.iter().any(|action| matches!(action, MapAction::ApplyCustom { .. })), "typing applies nothing");

    let attribution = rect_at(&h.state().rects, "field:mapAttribution").center();
    replace_text_at(h, attribution, "  Example Maps Updated  ");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&MapAction::ApplyCustom {
        url_template: "https://tiles.example/{z}/{x}/{y}.png".into(),
        attribution: "Example Maps Updated".into(),
        max_zoom: "18".into(),
    }));

    h.state_mut().actions.clear();
    let zoom = rect_at(&h.state().rects, "field:mapMaxZoom").center();
    replace_text_at(h, zoom, "30");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().draft.error.as_deref(), Some(MAX_ZOOM_ERROR));
    assert!(has_rect(&h.state().rects, "settings:mapError"));
    assert!(h.query_by_label(MAX_ZOOM_ERROR).is_some());
    assert!(!h.state().actions.iter().any(|action| matches!(action, MapAction::ApplyCustom { .. })), "an invalid zoom is refused");

    let zoom = rect_at(&h.state().rects, "field:mapMaxZoom").center();
    replace_text_at(h, zoom, " 21 ");
    let template = rect_at(&h.state().rects, "field:mapTemplate").center();
    replace_text_at(h, template, "https://custom.example/{z}/{x}/{y}.png");
    let apply = rect_at(&h.state().rects, "button:mapCustomApply").center();
    click_at(h, apply);
    h.run_steps(2);
    assert!(h.state().actions.contains(&MapAction::ApplyCustom {
        url_template: "https://custom.example/{z}/{x}/{y}.png".into(),
        attribution: "Example Maps Updated".into(),
        max_zoom: "21".into(),
    }));
}

fn map_cache_links_and_esri_flow(h: &mut Harness<'static, MapUi>) {
    h.state_mut().actions.clear();
    let clear = rect_at(&h.state().rects, "button:mapClearCache").center();
    click_at(h, clear);
    h.run_steps(2);
    assert_eq!(h.state().state.cache, None);
    assert_eq!(h.state().actions, [MapAction::ClearCache]);
    assert!(h.query_by_label("Measuring…").is_some());
    let clear = rect_at(&h.state().rects, "button:mapClearCache").center();
    click_at(h, clear);
    assert_eq!(h.state().actions, [MapAction::ClearCache], "an empty cache cannot be cleared again");

    let docs = rect_at(&h.state().rects, "link:mapDocs").center();
    click_at(h, docs);
    let sign_up = rect_at(&h.state().rects, "link:arcgisSignUp").center();
    click_at(h, sign_up);
    assert!(h.state().actions.contains(&MapAction::OpenMapDocs));
    assert!(h.state().actions.contains(&MapAction::OpenArcgisSignUp));

    h.state_mut().actions.clear();
    let clear_key = rect_at(&h.state().rects, "button:esriKeyClear").center();
    click_at(h, clear_key);
    assert!(h.state().actions.is_empty(), "Remove Key is disabled when no key is set");
    let key = rect_at(&h.state().rects, "field:esriKey").center();
    replace_text_at(h, key, "discard-me");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().actions.is_empty(), "Escape discards the key draft");
    let key = rect_at(&h.state().rects, "field:esriKey").center();
    replace_text_at(h, key, "  esri-secret  ");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().actions, [MapAction::SetEsriKey("esri-secret".into())]);

    h.state_mut().state.esri_key_set = true;
    h.run_steps(2);
    assert!(h.query_by_label("A key is set").is_some());
    let clear_key = rect_at(&h.state().rects, "button:esriKeyClear").center();
    click_at(h, clear_key);
    h.run_steps(2);
    assert!(h.state().actions.contains(&MapAction::ClearEsriKey));
}

#[test]
fn map_view_keeps_custom_drafts_restores_escape_and_emits_map_actions() {
    let mut h = map_harness();
    h.run_steps(3);
    for id in [
        "heading:Map tiles",
        "settings:mapSource:osm",
        "settings:mapSource:opentopomap",
        "settings:mapSource:offline",
        "settings:mapSource:custom",
        "field:mapTemplate",
        "field:mapAttribution",
        "field:mapMaxZoom",
        "button:mapCustomApply",
        "settings:mapCacheSize",
        "button:mapClearCache",
        "link:mapDocs",
        "heading:Esri map layers",
        "settings:esriKeyStatus",
        "field:esriKey",
        "button:esriKeyApply",
        "button:esriKeyClear",
        "link:arcgisSignUp",
    ] {
        assert!(has_rect(&h.state().rects, id), "Map registers {id}");
    }
    assert!(h.state().draft.seeded, "the custom-source draft seeds once");
    assert_eq!(h.state().draft.template, "https://tiles.example/{z}/{x}/{y}.png");
    assert_eq!(h.state().draft.attribution, "Example Maps");
    assert_eq!(h.state().draft.max_zoom, "18");
    assert!(h.query_by_label("10.0 MB, 42 tiles").is_some());
    assert!(h.query_by_label("No key: the Esri styles are not offered").is_some());
    map_custom_source_flow(&mut h);
    map_cache_links_and_esri_flow(&mut h);
}

struct PlaybackUi {
    playback: PlaybackSettings,
    running: bool,
    actions: Vec<PlaybackAction>,
    formats: Vec<SlideshowExportFormat>,
    observed: Vec<settings::slideshow::ExportLaunch>,
    rects: Vec<(String, Rect)>,
}

fn playback_harness() -> Harness<'static, PlaybackUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1100.0, 1500.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut PlaybackUi| {
            let _ = registry::take_registries(ui.ctx());
            let t = Tokens::get(ui.ctx());
            let labels = Labels::default();
            let chrome = PageChrome { workspace: true };
            state.actions.extend(settings::slideshow::playback(ui, &t, &labels, chrome, &mut state.playback));
            let mut observed = Vec::new();
            let formats = settings::slideshow::export_section(ui, &t, &labels, chrome, state.running, |_, launch| observed.push(launch));
            state.formats.extend(formats);
            state.observed.extend(observed);
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        PlaybackUi {
            playback: PlaybackSettings::default(),
            running: false,
            actions: Vec::new(),
            formats: Vec::new(),
            observed: Vec::new(),
            rects: Vec::new(),
        },
    )
}

#[test]
fn slideshow_playback_and_export_launcher_emit_typed_playback_and_format_actions() {
    let mut h = playback_harness();
    h.run_steps(3);
    for id in [
        "heading:Playback",
        "check:settings.slideshowManual",
        "slider:slideshowSlide",
        "sliderValue:slideshowSlide",
        "slider:slideshowFade",
        "button:settingsSlideshowFade-0",
        "button:settingsSlideshowFade-1",
        "button:settingsSlideshowFade-2",
        "button:settingsSlideshowFade-3",
        "check:settings.slideshowPanAndZoom",
        "slider:slideshowPanAndZoom",
        "check:settings.slideshowRandom",
        "check:settings.slideshowRepeat",
        "check:settings.slideshowPrepare",
        "heading:Export",
        "button:slideshowExportPdf",
        "button:slideshowExportJpeg",
        "button:slideshowExportVideo",
    ] {
        assert!(has_rect(&h.state().rects, id), "Slideshow registers {id}");
    }
    assert_eq!(h.state().observed.len() % 3, 0);
    assert!(h.state().observed.iter().all(|launch| launch.enabled && !launch.clicked));

    let manual = rect_at(&h.state().rects, "check:settings.slideshowManual").center();
    click_at(&mut h, manual);
    assert!(h.state().playback.manual);
    assert!(h.state().actions.contains(&PlaybackAction::SetManual(true)));
    h.state_mut().actions.clear();
    let pan = rect_at(&h.state().rects, "check:settings.slideshowPanAndZoom").center();
    click_at(&mut h, pan);
    h.run_steps(2);
    assert!(h.state().playback.pan_and_zoom);
    assert!(h.state().actions.contains(&PlaybackAction::SetPanAndZoom(true)));

    h.state_mut().actions.clear();
    let slide = rect_at(&h.state().rects, "sliderValue:slideshowSlide").center();
    replace_text_at(&mut h, slide, "6");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(
        h.state().actions.iter().any(|action| matches!(
            action,
            PlaybackAction::Slider { key: PlaybackKey::SlideDuration, step: ValueStep::Save(value) } if (*value - 6.0).abs() < 0.15
        )),
        "slide duration commits through a typed slider step: {:?}",
        h.state().actions
    );
    let pan_slider = rect_at(&h.state().rects, "sliderValue:slideshowPanAndZoom").center();
    replace_text_at(&mut h, pan_slider, "0.8");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|action| matches!(
        action,
        PlaybackAction::Slider { key: PlaybackKey::PanAndZoomAmount, step: ValueStep::Save(value) } if (*value - 0.8).abs() < 0.02
    )));

    let white = rect_at(&h.state().rects, "button:settingsSlideshowFade-2").center();
    click_at(&mut h, white);
    h.run_steps(2);
    assert_eq!(h.state().playback.fade_color, Some([255, 255, 255]));
    assert!(h.state().actions.contains(&PlaybackAction::SetFadeColor(Some([255, 255, 255]))));
    let colour = rect_at(&h.state().rects, "button:settingsSlideshowFade-3").center();
    click_at(&mut h, colour);
    h.run_steps(2);
    assert_eq!(h.state().playback.fade_color, Some([64, 64, 64]));
    let chip = rect_at(&h.state().rects, "button:slideshowFadeColor").center();
    click_at(&mut h, chip);
    h.run_steps(2);
    let hex = rect_at(&h.state().rects, "field:slideshowFadeColorHex").center();
    replace_text_at(&mut h, hex, "#112233");
    assert!(
        has_rect(&h.state().rects, "field:slideshowFadeColorHex"),
        "the colour popover stays open while typing: {:?}",
        h.state().rects.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().playback.fade_color, Some([0x11, 0x22, 0x33]));
    assert!(h.state().actions.contains(&PlaybackAction::SetFadeColor(Some([0x11, 0x22, 0x33]))));

    let random = rect_at(&h.state().rects, "check:settings.slideshowRandom").center();
    click_at(&mut h, random);
    let repeat = rect_at(&h.state().rects, "check:settings.slideshowRepeat").center();
    click_at(&mut h, repeat);
    let prepare = rect_at(&h.state().rects, "check:settings.slideshowPrepare").center();
    click_at(&mut h, prepare);
    h.run_steps(2);
    assert!(h.state().playback.random_order);
    assert!(!h.state().playback.repeat);
    assert!(!h.state().playback.prepare_previews);
    assert!(h.state().actions.contains(&PlaybackAction::SetRandomOrder(true)));
    assert!(h.state().actions.contains(&PlaybackAction::SetRepeat(false)));
    assert!(h.state().actions.contains(&PlaybackAction::SetPreparePreviews(false)));

    for (id, format) in [
        ("button:slideshowExportPdf", SlideshowExportFormat::Pdf),
        ("button:slideshowExportJpeg", SlideshowExportFormat::Jpeg),
        ("button:slideshowExportVideo", SlideshowExportFormat::Video),
    ] {
        let at = rect_at(&h.state().rects, id).center();
        click_at(&mut h, at);
        h.run_steps(2);
        assert_eq!(h.state().formats.last(), Some(&format), "clicking {id} launches {format:?}");
        assert!(h.state().observed.iter().any(|launch| launch.clicked && launch.enabled && launch.format == format));
    }

    h.state_mut().running = true;
    h.state_mut().formats.clear();
    h.run_steps(2);
    let last = h.state().observed.last().expect("export controls are observed");
    assert!(!last.enabled && !last.clicked, "running exports disable every launcher");
    let pdf = rect_at(&h.state().rects, "button:slideshowExportPdf").center();
    click_at(&mut h, pdf);
    h.run_steps(2);
    assert!(h.state().formats.is_empty(), "disabled export buttons emit no format");
}
struct LayoutUi {
    state: SlideSettings,
    look: SlideshowLook,
    host: settings::slide_layout::LayoutHost,
    actions: Vec<LayoutAction>,
    rects: Vec<(String, Rect)>,
    renders: Vec<settings::slide_layout::PreviewRender>,
    template_note: Option<String>,
}

fn layout_harness() -> Harness<'static, LayoutUi> {
    let state = SlideSettings {
        link_margins: true,
        show_guides: true,
        stroke_border: true,
        cast_shadow: true,
        color_wash: true,
        background_image: Some(99),
        ..SlideSettings::default()
    };
    let look = SlideshowLook { layout: state.clone(), ..SlideshowLook::default() };
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1100.0, 2600.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, s: &mut LayoutUi| {
            let _ = registry::take_registries(ui.ctx());
            let t = Tokens::get(ui.ctx());
            let labels = Labels::default();
            let chrome = PageChrome { workspace: true };
            s.actions.extend(settings::slide_layout::sections(ui, &t, &labels, chrome, &mut s.state, &s.host));
            s.look.layout.clone_from(&s.state);
            let mut renders = Vec::new();
            let mut render = |request: settings::slide_layout::PreviewRender| {
                renders.push(request);
                Some(settings::slide_layout::PreviewFrame { id: TextureId::User(1), size: vec2(320.0, 180.0) })
            };
            let mut host = settings::slide_layout::PreviewHost {
                look: &s.look,
                own_aspect: SlideAspect::Screen,
                screen_aspect: 1.6,
                active_photo: s.host.active_photo,
                template_note: s.template_note.clone(),
                render: &mut render,
            };
            settings::slide_layout::preview(ui, &t, &labels, chrome, 240.0, &mut host);
            s.renders.extend(renders);
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        LayoutUi {
            state,
            look,
            host: settings::slide_layout::LayoutHost { active_photo: Some(42), background_name: Some("Bg.jpg".into()) },
            actions: Vec::new(),
            rects: Vec::new(),
            renders: Vec::new(),
            template_note: Some("Template preview: Plain Black".into()),
        },
    )
}

#[test]
fn slide_layout_view_adapts_controls_colour_drafts_background_and_preview_callback() {
    let mut h = layout_harness();
    h.run_steps(3);
    for id in [
        "heading:Layout",
        "check:settings.slideshowLinkMargins",
        "slider:slideshowMargins",
        "check:settings.slideshowGuides",
        "button:settingsSlideshowAspect-0",
        "button:settingsSlideshowAspect-1",
        "button:settingsSlideshowAspect-2",
        "heading:Options",
        "check:settings.slideshowZoomToFill",
        "check:settings.slideshowStroke",
        "button:slideshowStrokeColor",
        "slider:slideshowStrokeWidth",
        "check:settings.slideshowShadow",
        "slider:slideshowShadowOpacity",
        "slider:slideshowShadowOffset",
        "slider:slideshowShadowRadius",
        "slider:slideshowShadowAngle",
        "heading:Backdrop",
        "button:slideshowBackdropColor",
        "check:settings.slideshowWash",
        "button:slideshowWashColor",
        "slider:slideshowWashOpacity",
        "slider:slideshowWashAngle",
        "check:settings.slideshowBackgroundImage",
        "button:slideshowUseSelected",
        "slider:slideshowBackgroundOpacity",
        "button:slideshowResetLayout",
        "heading:Preview",
        "slideshow:preview",
        "button:settingsSlideshowPreviewShows-0",
        "button:settingsSlideshowPreviewShows-1",
        "button:settingsSlideshowPreviewShows-2",
    ] {
        assert!(has_rect(&h.state().rects, id), "Slide layout registers {id}");
    }
    assert!(h.query_by_label("Bg.jpg").is_some());
    let live = h.state().renders.last().expect("the live preview requests a render");
    assert_eq!(live.title, None);
    assert!(live.width >= 16 && live.height >= 16);

    let linked = rect_at(&h.state().rects, "check:settings.slideshowLinkMargins").center();
    click_at(&mut h, linked);
    h.run_steps(2);
    assert!(h.state().actions.contains(&LayoutAction::SetLinkMargins(false)));
    h.state_mut().state.link_margins = false;
    h.run_steps(2);
    for id in ["slider:slideshowMarginLeft", "slider:slideshowMarginRight", "slider:slideshowMarginTop", "slider:slideshowMarginBottom"] {
        assert!(has_rect(&h.state().rects, id), "unlinked margins expose {id}");
    }
    assert!(!has_rect(&h.state().rects, "slider:slideshowMargins"));

    let guides = rect_at(&h.state().rects, "check:settings.slideshowGuides").center();
    click_at(&mut h, guides);
    assert!(h.state().actions.contains(&LayoutAction::SetShowGuides(false)));
    let wide = rect_at(&h.state().rects, "button:settingsSlideshowAspect-1").center();
    click_at(&mut h, wide);
    h.run_steps(2);
    assert_eq!(h.state().state.aspect, SlideAspect::Wide);
    assert!(h.state().actions.contains(&LayoutAction::SetAspect(SlideAspect::Wide)));
    let zoom = rect_at(&h.state().rects, "check:settings.slideshowZoomToFill").center();
    click_at(&mut h, zoom);
    assert!(h.state().actions.contains(&LayoutAction::SetZoomToFill(true)));

    let stroke = rect_at(&h.state().rects, "button:slideshowStrokeColor").center();
    click_at(&mut h, stroke);
    h.run_steps(2);
    let hex = rect_at(&h.state().rects, "field:slideshowStrokeColorHex").center();
    replace_text_at(&mut h, hex, "#102030");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().state.stroke_color, [0x10, 0x20, 0x30]);
    assert!(h.state().actions.contains(&LayoutAction::SetStrokeColor([0x10, 0x20, 0x30])));

    h.state_mut().actions.clear();
    let width = rect_at(&h.state().rects, "sliderValue:slideshowStrokeWidth").center();
    replace_text_at(&mut h, width, "2");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(
        h.state().actions.iter().any(|action| matches!(
            action,
            LayoutAction::Set(LayoutSliderKey::StrokeWidth, value) if (*value - 0.02).abs() < 0.001
        )),
        "typing stroke width commits a typed layout action: {:?}",
        h.state().actions
    );

    let backdrop = rect_at(&h.state().rects, "button:slideshowBackdropColor").center();
    click_at(&mut h, backdrop);
    h.run_steps(2);
    let hex = rect_at(&h.state().rects, "field:slideshowBackdropColorHex").center();
    replace_text_at(&mut h, hex, "#203040");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().state.backdrop_color, [0x20, 0x30, 0x40]);
    assert!(h.state().actions.contains(&LayoutAction::SetBackdropColor([0x20, 0x30, 0x40])));
    let backdrop = rect_at(&h.state().rects, "button:slideshowBackdropColor").center();
    click_at(&mut h, backdrop);
    h.run_steps(2);
    assert!(!has_rect(&h.state().rects, "field:slideshowBackdropColorHex"), "the colour popover closes on the chip");

    let wash = rect_at(&h.state().rects, "button:slideshowWashColor").center();
    click_at(&mut h, wash);
    h.run_steps(2);
    let hex = rect_at(&h.state().rects, "field:slideshowWashColorHex").center();
    replace_text_at(&mut h, hex, "#405060");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().state.wash_color, [0x40, 0x50, 0x60]);
    assert!(h.state().actions.contains(&LayoutAction::SetWashColor([0x40, 0x50, 0x60])));
    let wash_toggle = rect_at(&h.state().rects, "check:settings.slideshowWash").center();
    click_at(&mut h, wash_toggle);
    assert!(h.state().actions.contains(&LayoutAction::SetColorWash(false)));

    let use_selected = rect_at(&h.state().rects, "button:slideshowUseSelected").center();
    click_at(&mut h, use_selected);
    assert!(h.state().actions.contains(&LayoutAction::SetBackgroundImage(Some(42))));
    let background = rect_at(&h.state().rects, "check:settings.slideshowBackgroundImage").center();
    click_at(&mut h, background);
    assert!(h.state().actions.contains(&LayoutAction::SetBackgroundImage(None)));

    let reset = rect_at(&h.state().rects, "button:slideshowResetLayout").center();
    click_at(&mut h, reset);
    assert!(h.state().actions.contains(&LayoutAction::Reset));

    h.state_mut().look.titles.intro.enabled = true;
    h.state_mut().renders.clear();
    settings::slide_titles::set_preview_shows(&h.ctx, Some(SlideTitle::Intro));
    h.run_steps(2);
    assert!(h.query_by_label("The intro screen, before the first photo.").is_some());
    let intro = h.state().renders.last().expect("title preview also renders through the callback");
    assert_eq!(intro.title, Some(SlideTitle::Intro));
    assert!(intro.width >= 16 && intro.height >= 16);
    settings::slide_titles::set_preview_shows(&h.ctx, None);
}

struct OverlaysUi {
    state: OverlaySettings,
    host: OverlayHost,
    generation: u64,
    warnings: Vec<String>,
    actions: Vec<OverlayAction>,
    removed: bool,
    rects: Vec<(String, Rect)>,
}

fn overlays_harness() -> Harness<'static, OverlaysUi> {
    let mut state = OverlaySettings::default();
    state.identity_plate.enabled = true;
    state.identity_plate.text = "Studio".into();
    state.identity_plate.image = "logo.png".into();
    state.rating_stars.enabled = true;
    state.texts = vec![TextOverlay::default()];
    state.show_watermark = true;
    state.watermark.text = "© Example".into();
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1100.0, 3600.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, ui_state: &mut OverlaysUi| {
            let _ = registry::take_registries(ui.ctx());
            let t = Tokens::get(ui.ctx());
            let labels = Labels::default();
            let chrome = PageChrome { workspace: true };
            let OverlaysUi { state, host, generation, warnings, actions, removed, rects } = ui_state;
            let overlay = settings::slide_overlays::OverlayContext { host: *host, generation: *generation, warnings };
            let (out, did_remove) = settings::slide_overlays::sections(ui, &t, &labels, chrome, state, &overlay);
            actions.extend(out);
            *removed |= did_remove;
            *rects = registry::take_registries(ui.ctx()).0;
        },
        OverlaysUi {
            state,
            host: OverlayHost { can_pick_image: true, has_export_watermark: true },
            generation: 1,
            warnings: vec!["Overlay warning".into()],
            actions: Vec::new(),
            removed: false,
            rects: Vec::new(),
        },
    )
}

fn overlays_plate_actions(h: &mut Harness<'static, OverlaysUi>) {
    let choose = rect_at(&h.state().rects, "button:slideshowPlateChoose").center();
    click_at(h, choose);
    assert!(h.state().actions.contains(&OverlayAction::ChoosePlateImage));
    let text_style = rect_at(&h.state().rects, "button:slideshowPlateStyle-0").center();
    click_at(h, text_style);
    h.run_steps(2);
    assert!(h.state().state.identity_plate.image.is_empty());
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Plate(PlateField::Image(String::new())))));
    assert!(has_rect(&h.state().rects, "field:slideshowPlateText"));
    assert!(has_rect(&h.state().rects, "button:slideshowPlateColor"));
    assert!(!has_rect(&h.state().rects, "field:slideshowPlateImage"));

    let text = rect_at(&h.state().rects, "field:slideshowPlateText").center();
    replace_text_at(h, text, "New Studio");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Plate(PlateField::Text("New Studio".into())))));

    let colour = rect_at(&h.state().rects, "button:slideshowPlateColor").center();
    click_at(h, colour);
    h.run_steps(2);
    let hex = rect_at(&h.state().rects, "field:slideshowPlateColorHex").center();
    replace_text_at(h, hex, "#abcdef");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Plate(PlateField::Color([0xab, 0xcd, 0xef])))));
    let colour = rect_at(&h.state().rects, "button:slideshowPlateColor").center();
    click_at(h, colour);
    h.run_steps(2);
    assert!(!has_rect(&h.state().rects, "field:slideshowPlateColorHex"));

    let behind = rect_at(&h.state().rects, "check:settings.slideshowPlateBehind").center();
    click_at(h, behind);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Plate(PlateField::Behind(true)))));
    let relative = rect_at(&h.state().rects, "button:slideshowPlateRelativeTo-1").center();
    click_at(h, relative);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Plate(PlateField::RelativeTo(RelativeTo::Photo)))));
    let anchor = rect_at(&h.state().rects, "button:slideshowPlateAnchor-4").center();
    click_at(h, anchor);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Plate(PlateField::Anchor(Anchor::Center)))));
    h.state_mut().actions.clear();
    let size = rect_at(&h.state().rects, "sliderValue:slideshowPlateSize").center();
    replace_text_at(h, size, "10");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|action| matches!(
        action,
        OverlayAction::Commit(OverlayEdit::Plate(PlateField::Size(value))) if (*value - 0.1).abs() < 0.005
    )));
    let plate = rect_at(&h.state().rects, "check:settings.slideshowPlate").center();
    click_at(h, plate);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Plate(PlateField::Enabled(false)))));
}

fn overlays_stars_and_text_actions(h: &mut Harness<'static, OverlaysUi>) {
    h.state_mut().actions.clear();
    let star_colour = rect_at(&h.state().rects, "button:slideshowStarsColor").center();
    click_at(h, star_colour);
    h.run_steps(2);
    let hex = rect_at(&h.state().rects, "field:slideshowStarsColorHex").center();
    replace_text_at(h, hex, "#ff8800");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Stars(StarsField::Color([255, 136, 0])))));
    let star_colour = rect_at(&h.state().rects, "button:slideshowStarsColor").center();
    click_at(h, star_colour);
    h.run_steps(2);
    let anchor = rect_at(&h.state().rects, "button:slideshowStarsAnchor-0").center();
    click_at(h, anchor);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Stars(StarsField::Anchor(Anchor::TopLeft)))));
    let stars = rect_at(&h.state().rects, "check:settings.slideshowStars").center();
    click_at(h, stars);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Stars(StarsField::Enabled(false)))));

    h.state_mut().actions.clear();
    let text = rect_at(&h.state().rects, "field:slideshowText0").center();
    replace_text_at(h, text, "{title}");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(
        !h.state().actions.iter().any(|action| matches!(action, OverlayAction::Commit(OverlayEdit::Text { .. }))),
        "Escape discards the text draft"
    );
    let text = rect_at(&h.state().rects, "field:slideshowText0").center();
    replace_text_at(h, text, "{title} · {exposure}");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Text {
        index: 0,
        total: 1,
        change: TextChange::Text("{title} · {exposure}".into()),
    })));
    let shadow = rect_at(&h.state().rects, "check:settings.slideshowText0Shadow").center();
    click_at(h, shadow);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Text { index: 0, total: 1, change: TextChange::Shadow(true) })));
    h.state_mut().state.texts[0].shadow.on = true;
    h.run_steps(2);
    for id in [
        "slider:slideshowText0ShadowOpacity",
        "slider:slideshowText0ShadowOffset",
        "slider:slideshowText0ShadowRadius",
        "slider:slideshowText0ShadowAngle",
    ] {
        assert!(has_rect(&h.state().rects, id), "a text shadow exposes {id}");
    }
    let anchor = rect_at(&h.state().rects, "button:slideshowText0Anchor-2").center();
    click_at(h, anchor);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Text {
        index: 0,
        total: 1,
        change: TextChange::Anchor(Anchor::TopRight),
    })));
    let add = rect_at(&h.state().rects, "button:slideshowAddText").center();
    click_at(h, add);
    h.run_steps(2);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::AddText)));
    assert_eq!(h.state().state.texts.len(), 2);
    let remove = rect_at(&h.state().rects, "button:slideshowText1Remove").center();
    click_at(h, remove);
    h.run_steps(2);
    assert_eq!(h.state().state.texts.len(), 1);
    assert!(h.state().removed);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::RemoveText(1))));
    h.state_mut().removed = false;
    h.state_mut().state.texts = vec![TextOverlay::default(); MAX_TEXTS];
    h.run_steps(2);
    assert!(!has_rect(&h.state().rects, "button:slideshowAddText"), "the text overlay limit hides Add");
    h.state_mut().state.texts = vec![TextOverlay::default()];
    h.run_steps(2);
}

fn overlays_watermark_and_host_actions(h: &mut Harness<'static, OverlaysUi>) {
    h.state_mut().actions.clear();
    let watermark_text = rect_at(&h.state().rects, "field:slideshowWatermarkText").center();
    replace_text_at(h, watermark_text, "Watermark");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Watermark(WatermarkField::Text("Watermark".into())))));
    let watermark_anchor = rect_at(&h.state().rects, "button:slideshowWatermarkAnchor-0").center();
    click_at(h, watermark_anchor);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::Watermark(WatermarkField::Anchor(Anchor::TopLeft)))));
    let use_export = rect_at(&h.state().rects, "button:slideshowUseExportWatermark").center();
    click_at(h, use_export);
    assert!(h.state().actions.contains(&OverlayAction::UseExportWatermark));
    let watermark = rect_at(&h.state().rects, "check:settings.slideshowWatermark").center();
    click_at(h, watermark);
    assert!(h.state().actions.contains(&OverlayAction::Commit(OverlayEdit::ShowWatermark(false))));

    h.state_mut().host = OverlayHost { can_pick_image: false, has_export_watermark: false };
    h.run_steps(2);
    assert!(!has_rect(&h.state().rects, "button:slideshowUseExportWatermark"));
    assert!(!has_rect(&h.state().rects, "button:slideshowPlateChoose"));
}

#[test]
fn slide_overlays_view_adapts_plate_stars_texts_and_watermark_with_draft_cancel() {
    let mut h = overlays_harness();
    h.run_steps(3);
    for id in [
        "heading:Overlays",
        "check:settings.slideshowPlate",
        "button:slideshowPlateStyle-0",
        "button:slideshowPlateStyle-1",
        "button:slideshowPlateChoose",
        "field:slideshowPlateImage",
        "slider:slideshowPlateSize",
        "slider:slideshowPlateOpacity",
        "button:slideshowPlateRelativeTo-0",
        "button:slideshowPlateRelativeTo-1",
        "slider:slideshowPlateOffsetX",
        "slider:slideshowPlateOffsetY",
        "check:settings.slideshowPlateBehind",
        "check:settings.slideshowStars",
        "button:slideshowStarsColor",
        "slider:slideshowStarsSize",
        "button:slideshowStarsRelativeTo-0",
        "button:slideshowStarsRelativeTo-1",
        "slider:slideshowStarsOffsetX",
        "slider:slideshowStarsOffsetY",
        "field:slideshowText0",
        "button:slideshowText0Remove",
        "slider:slideshowText0Size",
        "button:slideshowText0Color",
        "slider:slideshowText0Opacity",
        "button:slideshowText0RelativeTo-0",
        "button:slideshowText0RelativeTo-1",
        "slider:slideshowText0OffsetX",
        "slider:slideshowText0OffsetY",
        "check:settings.slideshowText0Shadow",
        "button:slideshowAddText",
        "check:settings.slideshowWatermark",
        "field:slideshowWatermarkText",
        "slider:slideshowWatermarkSize",
        "slider:slideshowWatermarkOpacity",
        "button:slideshowUseExportWatermark",
    ] {
        assert!(has_rect(&h.state().rects, id), "Overlays registers {id}");
    }
    for i in 0..9 {
        let id = format!("button:slideshowPlateAnchor-{i}");
        assert!(has_rect(&h.state().rects, &id), "Overlays registers {id}");
    }
    for id in ["button:slideshowStarsAnchor-0", "button:slideshowText0Anchor-0"] {
        assert!(has_rect(&h.state().rects, id), "Overlays registers {id}");
    }
    assert!(h.query_by_label("Overlay warning").is_some());
    overlays_plate_actions(&mut h);
    overlays_stars_and_text_actions(&mut h);
    overlays_watermark_and_host_actions(&mut h);
}

fn template_listing() -> TemplateListing {
    TemplateListing {
        templates: vec![
            TemplateEntry { id: "classic".into(), name: "Plain Black".into(), description: String::new(), builtin: true, current: true },
            TemplateEntry { id: "gallery".into(), name: "Gallery Wall".into(), description: String::new(), builtin: true, current: false },
            TemplateEntry { id: "mine".into(), name: "My Look".into(), description: String::new(), builtin: false, current: false },
        ],
        previous: Some(TemplateEntry {
            id: PREVIOUS_TEMPLATE.into(),
            name: "Previous settings".into(),
            description: String::new(),
            builtin: false,
            current: false,
        }),
        problems: vec!["bad json".into(), "missing file".into()],
        has_dir: true,
        can_import: true,
        can_export: true,
    }
}

struct TemplatesUi {
    listing: TemplateListing,
    actions: Vec<TemplateAction>,
    rects: Vec<(String, Rect)>,
    hovered: Option<String>,
}

fn templates_harness() -> Harness<'static, TemplatesUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1100.0, 2000.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut TemplatesUi| {
            let _ = registry::take_registries(ui.ctx());
            let actions =
                settings::slide_templates::section(ui, &Tokens::get(ui.ctx()), &Labels::default(), PageChrome { workspace: true }, &state.listing);
            state.actions.extend(actions);
            state.hovered = settings::slide_templates::hovered(ui.ctx());
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        TemplatesUi { listing: template_listing(), actions: Vec::new(), rects: Vec::new(), hovered: None },
    )
}

fn templates_hover_and_menu_actions(h: &mut Harness<'static, TemplatesUi>) {
    let gallery = rect_at(&h.state().rects, "template:gallery").center();
    click_at(h, gallery);
    assert!(h.state().actions.contains(&TemplateAction::Apply("gallery".into())));

    let mine = rect_at(&h.state().rects, "template:mine").center();
    h.event(Event::PointerMoved(mine));
    h.run_steps(2);
    assert_eq!(h.state().hovered.as_deref(), Some("mine"), "pointing at a row previews it");
    h.event(Event::PointerGone);
    h.run_steps(2);
    assert_eq!(h.state().hovered, None, "leaving the browser clears the preview");

    secondary_click_at(h, mine);
    for id in [
        "button:slideshowTemplateApply",
        "button:slideshowTemplateUpdate",
        "button:slideshowTemplateRename",
        "button:slideshowTemplateExport",
        "button:slideshowTemplateDelete",
    ] {
        assert!(has_rect(&h.state().rects, id), "the user-template menu offers {id}");
    }
    let update = rect_at(&h.state().rects, "button:slideshowTemplateUpdate").center();
    click_at(h, update);
    h.run_steps(2);
    assert!(h.state().actions.contains(&TemplateAction::Update("mine".into())));

    let mine = rect_at(&h.state().rects, "template:mine").center();
    secondary_click_at(h, mine);
    let export = rect_at(&h.state().rects, "button:slideshowTemplateExport").center();
    click_at(h, export);
    h.run_steps(2);
    assert!(h.state().actions.contains(&TemplateAction::Export("mine".into())));
}

fn templates_rename_delete_and_previous(h: &mut Harness<'static, TemplatesUi>) {
    let mine = rect_at(&h.state().rects, "template:mine").center();
    secondary_click_at(h, mine);
    let rename = rect_at(&h.state().rects, "button:slideshowTemplateRename").center();
    click_at(h, rename);
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "field:slideshowTemplateRename"));
    assert!(!has_rect(&h.state().rects, "template:mine"));
    let field = rect_at(&h.state().rects, "field:slideshowTemplateRename").center();
    replace_text_at(h, field, "Renamed Look");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&TemplateAction::Rename { id: "mine".into(), name: "Renamed Look".into() }));
    assert!(has_rect(&h.state().rects, "template:mine"), "the row returns after renaming");

    let mine = rect_at(&h.state().rects, "template:mine").center();
    secondary_click_at(h, mine);
    let delete = rect_at(&h.state().rects, "button:slideshowTemplateDelete").center();
    click_at(h, delete);
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "button:slideshowTemplateDeleteConfirm"));
    assert!(has_rect(&h.state().rects, "button:slideshowTemplateDeleteCancel"));
    assert!(h.query_by_label("Delete “My Look”?").is_some());
    let cancel = rect_at(&h.state().rects, "button:slideshowTemplateDeleteCancel").center();
    click_at(h, cancel);
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "template:mine"));
    assert!(!h.state().actions.iter().any(|action| matches!(action, TemplateAction::Delete(_))));

    let mine = rect_at(&h.state().rects, "template:mine").center();
    secondary_click_at(h, mine);
    let delete = rect_at(&h.state().rects, "button:slideshowTemplateDelete").center();
    click_at(h, delete);
    h.run_steps(2);
    let confirm = rect_at(&h.state().rects, "button:slideshowTemplateDeleteConfirm").center();
    click_at(h, confirm);
    h.run_steps(2);
    assert!(h.state().actions.contains(&TemplateAction::Delete("mine".into())));

    let before_cancel = h.state().actions.len();
    let mine = rect_at(&h.state().rects, "template:mine").center();
    secondary_click_at(h, mine);
    let rename = rect_at(&h.state().rects, "button:slideshowTemplateRename").center();
    click_at(h, rename);
    h.run_steps(2);
    let field = rect_at(&h.state().rects, "field:slideshowTemplateRename").center();
    replace_text_at(h, field, "Discard");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "template:mine"));
    assert_eq!(h.state().actions.len(), before_cancel, "Escape cancels rename without an action");

    let previous = rect_at(&h.state().rects, "template:previous").center();
    secondary_click_at(h, previous);
    assert!(has_rect(&h.state().rects, "button:slideshowTemplateApply"));
    for id in ["button:slideshowTemplateUpdate", "button:slideshowTemplateRename", "button:slideshowTemplateExport", "button:slideshowTemplateDelete"]
    {
        assert!(!has_rect(&h.state().rects, id), "the previous-settings row hides {id}");
    }
    let apply = rect_at(&h.state().rects, "button:slideshowTemplateApply").center();
    click_at(h, apply);
    h.run_steps(2);
    assert!(h.state().actions.contains(&TemplateAction::Apply(PREVIOUS_TEMPLATE.into())));
}

fn templates_save_import_and_empty_listing(h: &mut Harness<'static, TemplatesUi>) {
    h.state_mut().actions.clear();
    let name = rect_at(&h.state().rects, "field:slideshowTemplateName").center();
    replace_text_at(h, name, "  Brand New  ");
    let save = rect_at(&h.state().rects, "button:slideshowTemplateSave").center();
    click_at(h, save);
    h.run_steps(2);
    assert_eq!(h.state().actions, [TemplateAction::Save("Brand New".into())]);
    h.state_mut().actions.clear();
    let import = rect_at(&h.state().rects, "button:slideshowTemplateImport").center();
    click_at(h, import);
    h.run_steps(2);
    assert_eq!(h.state().actions, [TemplateAction::Import]);

    h.state_mut().listing.templates.retain(|template| template.builtin);
    h.state_mut().listing.has_dir = false;
    h.state_mut().listing.can_import = false;
    h.state_mut().listing.can_export = false;
    h.run_steps(2);
    assert!(h.query_by_label("None yet: save the current settings as a template below.").is_some());
    assert!(h.query_by_label("Your own templates need a settings folder, which this build doesn't have; the built-in ones work.").is_some());
    assert!(!has_rect(&h.state().rects, "button:slideshowTemplateImport"));
}

#[test]
fn slide_templates_view_adapts_hover_context_menu_rename_delete_and_save() {
    let mut h = templates_harness();
    h.run_steps(3);
    for id in [
        "heading:Templates",
        "template:classic",
        "template:gallery",
        "template:mine",
        "template:previous",
        "field:slideshowTemplateName",
        "button:slideshowTemplateSave",
        "button:slideshowTemplateImport",
    ] {
        assert!(has_rect(&h.state().rects, id), "Templates registers {id}");
    }
    for text in ["Built-in", "Your templates", "Before the last template", "Skipped bad json", "Skipped missing file"] {
        assert!(h.query_by_label(text).is_some(), "Templates shows {text}");
    }
    templates_hover_and_menu_actions(&mut h);
    templates_rename_delete_and_previous(&mut h);
    templates_save_import_and_empty_listing(&mut h);
}

fn titles_state() -> TitleSettings {
    let mut titles = TitleSettings::default();
    titles.intro.enabled = true;
    titles.intro.content = TitleContent::Text;
    titles.intro.text = "Welcome".into();
    titles.intro.override_color = true;
    titles.intro.scale = 0.15;
    titles.intro.duration = Some(3.0);
    titles
}

struct TitlesUi {
    titles: TitleSettings,
    slide_duration: f64,
    warnings: Vec<String>,
    actions: Vec<TitleAction>,
    rects: Vec<(String, Rect)>,
    preview: Option<SlideTitle>,
}

fn titles_harness() -> Harness<'static, TitlesUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1100.0, 2200.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut TitlesUi| {
            let _ = registry::take_registries(ui.ctx());
            let t = Tokens::get(ui.ctx());
            let labels = Labels::default();
            let chrome = PageChrome { workspace: true };
            let actions = settings::slide_titles::sections(ui, &t, &labels, chrome, &mut state.titles, state.slide_duration, &state.warnings);
            state.actions.extend(actions);
            settings::slide_titles::preview_choice_in(ui, &labels, chrome);
            state.preview = settings::slide_titles::preview_shows(ui.ctx());
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        TitlesUi {
            titles: titles_state(),
            slide_duration: 5.0,
            warnings: vec!["Title warning".into()],
            actions: Vec::new(),
            rects: Vec::new(),
            preview: None,
        },
    )
}

fn titles_preview_and_content_flow(h: &mut Harness<'static, TitlesUi>) {
    let intro_choice = rect_at(&h.state().rects, "button:settingsSlideshowPreviewShows-1").center();
    click_at(h, intro_choice);
    h.run_steps(2);
    assert_eq!(h.state().preview, Some(SlideTitle::Intro));
    assert_eq!(settings::slide_titles::preview_shows(&h.ctx), Some(SlideTitle::Intro));
    let ending_choice = rect_at(&h.state().rects, "button:settingsSlideshowPreviewShows-2").center();
    click_at(h, ending_choice);
    h.run_steps(2);
    assert_eq!(h.state().preview, Some(SlideTitle::Ending));
    let photo_choice = rect_at(&h.state().rects, "button:settingsSlideshowPreviewShows-0").center();
    click_at(h, photo_choice);
    h.run_steps(2);
    assert_eq!(h.state().preview, None);

    h.get_by_label("Identity plate").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Identity plate").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().titles.intro.content, TitleContent::IdentityPlate);
    assert!(h.state().actions.contains(&TitleAction::SetContent(SlideTitle::Intro, TitleContent::IdentityPlate)));
    assert_eq!(h.state().preview, Some(SlideTitle::Intro), "changing a title screen previews it");
    assert!(!has_rect(&h.state().rects, "field:slideshowIntroText"));
    let text_content = rect_at(&h.state().rects, "button:settingsSlideshowIntroContent-1").center();
    click_at(h, text_content);
    h.run_steps(2);
    assert_eq!(h.state().titles.intro.content, TitleContent::Text);
    assert!(h.state().actions.contains(&TitleAction::SetContent(SlideTitle::Intro, TitleContent::Text)));
    assert!(has_rect(&h.state().rects, "field:slideshowIntroText"));

    h.state_mut().actions.clear();
    let text = rect_at(&h.state().rects, "field:slideshowIntroText").center();
    replace_text_at(h, text, "Discard");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().actions.iter().any(|action| matches!(action, TitleAction::SetText(..))), "Escape discards the title draft");
    let text = rect_at(&h.state().rects, "field:slideshowIntroText").center();
    replace_text_at(h, text, "Hello World");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&TitleAction::SetText(SlideTitle::Intro, "Hello World".into())));
}

fn titles_colours_and_duration_flow(h: &mut Harness<'static, TitlesUi>) {
    h.state_mut().actions.clear();
    let scale = rect_at(&h.state().rects, "sliderValue:slideshowIntroScale").center();
    replace_text_at(h, scale, "25");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|action| matches!(
        action,
        TitleAction::SetScale { title: SlideTitle::Intro, value, preview: false } if (*value - 0.25).abs() < 0.005
    )));

    let text_colour = rect_at(&h.state().rects, "button:slideshowIntroTextColor").center();
    click_at(h, text_colour);
    h.run_steps(2);
    let hex = rect_at(&h.state().rects, "field:slideshowIntroTextColorHex").center();
    replace_text_at(h, hex, "#00ff00");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&TitleAction::SetTextColor(SlideTitle::Intro, [0, 255, 0])));
    let text_colour = rect_at(&h.state().rects, "button:slideshowIntroTextColor").center();
    click_at(h, text_colour);
    h.run_steps(2);
    let background = rect_at(&h.state().rects, "button:slideshowIntroColor").center();
    click_at(h, background);
    h.run_steps(2);
    let hex = rect_at(&h.state().rects, "field:slideshowIntroColorHex").center();
    replace_text_at(h, hex, "#112233");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.contains(&TitleAction::SetColor(SlideTitle::Intro, [0x11, 0x22, 0x33])));
    let background = rect_at(&h.state().rects, "button:slideshowIntroColor").center();
    click_at(h, background);
    h.run_steps(2);

    let override_colour = rect_at(&h.state().rects, "check:settings.slideshowIntroOverride").center();
    click_at(h, override_colour);
    h.run_steps(2);
    assert!(!h.state().titles.intro.override_color);
    assert!(h.state().actions.contains(&TitleAction::SetOverrideColor(SlideTitle::Intro, false)));
    assert!(!has_rect(&h.state().rects, "button:slideshowIntroTextColor"));
    let override_colour = rect_at(&h.state().rects, "check:settings.slideshowIntroOverride").center();
    click_at(h, override_colour);
    h.run_steps(2);
    assert!(h.state().titles.intro.override_color);
    assert!(has_rect(&h.state().rects, "button:slideshowIntroTextColor"));
}

fn titles_duration_and_ending_flow(h: &mut Harness<'static, TitlesUi>) {
    let own_duration = rect_at(&h.state().rects, "check:settings.slideshowIntroOwnDuration").center();
    click_at(h, own_duration);
    h.run_steps(2);
    assert_eq!(h.state().titles.intro.duration, None);
    assert!(h.state().actions.contains(&TitleAction::SetOwnDuration { title: SlideTitle::Intro, own: false, slide_duration: 5.0 }));
    assert!(!has_rect(&h.state().rects, "slider:slideshowIntroDuration"));
    let own_duration = rect_at(&h.state().rects, "check:settings.slideshowIntroOwnDuration").center();
    click_at(h, own_duration);
    h.run_steps(2);
    assert_eq!(h.state().titles.intro.duration, Some(5.0));
    assert!(h.state().actions.contains(&TitleAction::SetOwnDuration { title: SlideTitle::Intro, own: true, slide_duration: 5.0 }));
    assert!(has_rect(&h.state().rects, "slider:slideshowIntroDuration"));
    h.state_mut().actions.clear();
    let duration = rect_at(&h.state().rects, "sliderValue:slideshowIntroDuration").center();
    replace_text_at(h, duration, "8");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|action| matches!(
        action,
        TitleAction::SetDuration { title: SlideTitle::Intro, value, preview: false } if (*value - 8.0).abs() < 0.15
    )));

    let ending = rect_at(&h.state().rects, "check:settings.slideshowEnding").center();
    click_at(h, ending);
    h.run_steps(2);
    assert!(h.state().titles.ending.enabled);
    assert!(h.state().actions.contains(&TitleAction::SetEnabled(SlideTitle::Ending, true)));
    assert!(has_rect(&h.state().rects, "button:slideshowEndingColor"));
    assert!(has_rect(&h.state().rects, "button:settingsSlideshowEndingContent-0"));
    assert!(!has_rect(&h.state().rects, "field:slideshowEndingText"));
    let ending_text = rect_at(&h.state().rects, "button:settingsSlideshowEndingContent-1").center();
    click_at(h, ending_text);
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "field:slideshowEndingText"));

    let intro = rect_at(&h.state().rects, "check:settings.slideshowIntro").center();
    click_at(h, intro);
    h.run_steps(2);
    assert!(!h.state().titles.intro.enabled);
    assert!(h.state().actions.contains(&TitleAction::SetEnabled(SlideTitle::Intro, false)));
    assert!(!has_rect(&h.state().rects, "field:slideshowIntroText"));
    assert!(!has_rect(&h.state().rects, "button:slideshowIntroColor"));
    assert!(has_rect(&h.state().rects, "check:settings.slideshowIntro"));
}

#[test]
fn slide_titles_view_adapts_content_drafts_colours_duration_and_preview_selection() {
    let mut h = titles_harness();
    h.run_steps(3);
    for id in [
        "heading:Titles",
        "check:settings.slideshowIntro",
        "button:slideshowIntroColor",
        "button:settingsSlideshowIntroContent-0",
        "button:settingsSlideshowIntroContent-1",
        "button:settingsSlideshowIntroContent-2",
        "field:slideshowIntroText",
        "slider:slideshowIntroScale",
        "check:settings.slideshowIntroOverride",
        "button:slideshowIntroTextColor",
        "check:settings.slideshowIntroOwnDuration",
        "slider:slideshowIntroDuration",
        "check:settings.slideshowEnding",
        "button:settingsSlideshowPreviewShows-0",
        "button:settingsSlideshowPreviewShows-1",
        "button:settingsSlideshowPreviewShows-2",
    ] {
        assert!(has_rect(&h.state().rects, id), "Titles registers {id}");
    }
    assert!(!has_rect(&h.state().rects, "button:slideshowEndingColor"), "a disabled screen has no controls");
    assert!(!has_rect(&h.state().rects, "button:settingsSlideshowEndingContent-0"));
    assert!(h.query_by_label("Title warning").is_some());
    assert_eq!(h.state().preview, None);
    assert_eq!(settings::slide_titles::preview_shows(&h.ctx), None);
    titles_preview_and_content_flow(&mut h);
    titles_colours_and_duration_flow(&mut h);
    titles_duration_and_ending_flow(&mut h);
}

fn purity_overlays() -> OverlaySettings {
    let mut overlays = OverlaySettings::default();
    overlays.identity_plate.enabled = true;
    overlays.identity_plate.text = "Studio".into();
    overlays.rating_stars.enabled = true;
    overlays.texts = vec![TextOverlay::default()];
    overlays.show_watermark = true;
    overlays.watermark.text = "© Example".into();
    overlays
}

struct MigratedPurityUi {
    pass: Pass,
    performance: PerformanceSettings,
    import: ImportSettings,
    map: MapSettings,
    map_draft: MapDraft,
    playback: PlaybackSettings,
    export_running: bool,
    layout: SlideSettings,
    layout_look: SlideshowLook,
    overlays: OverlaySettings,
    overlay_generation: u64,
    overlay_warnings: Vec<String>,
    templates: TemplateListing,
    titles: TitleSettings,
    title_warnings: Vec<String>,
    slide_duration: f64,
    actions: Vec<String>,
    rects: Vec<(String, Rect)>,
    preview_calls: usize,
}

impl MigratedPurityUi {
    fn snapshot(&self) -> String {
        format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
            self.performance,
            self.import,
            self.map,
            self.map_draft,
            self.playback,
            self.layout,
            self.layout_look,
            self.overlays,
            self.templates,
            self.titles
        )
    }
}

fn migrated_purity_state() -> MigratedPurityUi {
    let layout = SlideSettings { stroke_border: true, cast_shadow: true, color_wash: true, background_image: Some(99), ..SlideSettings::default() };
    MigratedPurityUi {
        pass: Pass::Real,
        performance: performance_state(),
        import: import_state(),
        map: map_state(),
        map_draft: MapDraft::default(),
        playback: PlaybackSettings::default(),
        export_running: false,
        layout_look: SlideshowLook { layout: layout.clone(), ..SlideshowLook::default() },
        layout,
        overlays: purity_overlays(),
        overlay_generation: 1,
        overlay_warnings: vec!["Overlay warning".into()],
        templates: template_listing(),
        titles: titles_state(),
        title_warnings: vec!["Title warning".into()],
        slide_duration: 5.0,
        actions: Vec::new(),
        rects: Vec::new(),
        preview_calls: 0,
    }
}

fn draw_migrated_settings(ui: &mut Ui, state: &mut MigratedPurityUi) {
    let t = Tokens::get(ui.ctx());
    let labels = Labels::default();
    let chrome = PageChrome { workspace: true };
    state.actions.extend(settings::performance::show(ui, &t, &labels, chrome, &mut state.performance).iter().map(|action| format!("{action:?}")));
    state.actions.extend(settings::import::show(ui, &t, &labels, chrome, &mut state.import).iter().map(|action| format!("{action:?}")));
    state
        .actions
        .extend(settings::map::show(ui, &t, &labels, chrome, &mut state.map, &mut state.map_draft).iter().map(|action| format!("{action:?}")));
    state.actions.extend(settings::slideshow::playback(ui, &t, &labels, chrome, &mut state.playback).iter().map(|action| format!("{action:?}")));
    let mut clicked = Vec::new();
    let formats = settings::slideshow::export_section(ui, &t, &labels, chrome, state.export_running, |_, launch| {
        if launch.clicked {
            clicked.push(format!("{launch:?}"));
        }
    });
    state.actions.extend(formats.iter().map(|format| format!("{format:?}")));
    state.actions.extend(clicked);
    state.layout_look.layout.clone_from(&state.layout);
    let layout_host = settings::slide_layout::LayoutHost { active_photo: Some(42), background_name: Some("Bg.jpg".into()) };
    state.actions.extend(
        settings::slide_layout::sections(ui, &t, &labels, chrome, &mut state.layout, &layout_host).iter().map(|action| format!("{action:?}")),
    );
    let mut calls = 0;
    let mut render = |_: settings::slide_layout::PreviewRender| {
        calls += 1;
        Some(settings::slide_layout::PreviewFrame { id: TextureId::User(1), size: vec2(320.0, 180.0) })
    };
    let mut preview_host = settings::slide_layout::PreviewHost {
        look: &state.layout_look,
        own_aspect: SlideAspect::Screen,
        screen_aspect: 1.6,
        active_photo: Some(42),
        template_note: None,
        render: &mut render,
    };
    settings::slide_layout::preview(ui, &t, &labels, chrome, 240.0, &mut preview_host);
    state.preview_calls += calls;
    let overlay = settings::slide_overlays::OverlayContext {
        host: OverlayHost { can_pick_image: true, has_export_watermark: true },
        generation: state.overlay_generation,
        warnings: &state.overlay_warnings,
    };
    let (overlay_actions, _) = settings::slide_overlays::sections(ui, &t, &labels, chrome, &mut state.overlays, &overlay);
    state.actions.extend(overlay_actions.iter().map(|action| format!("{action:?}")));
    state.actions.extend(settings::slide_templates::section(ui, &t, &labels, chrome, &state.templates).iter().map(|action| format!("{action:?}")));
    state.actions.extend(
        settings::slide_titles::sections(ui, &t, &labels, chrome, &mut state.titles, state.slide_duration, &state.title_warnings)
            .iter()
            .map(|action| format!("{action:?}")),
    );
    settings::slide_titles::preview_choice_in(ui, &labels, chrome);
}

fn migrated_purity_harness() -> Harness<'static, MigratedPurityUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1100.0, 8000.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut MigratedPurityUi| {
            let _ = registry::take_registries(ui.ctx());
            match state.pass {
                Pass::Real => draw_migrated_settings(ui, state),
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                    draw_migrated_settings(&mut child, state);
                }
                Pass::Measure => {
                    let ctx = ui.ctx().clone();
                    craft::ui::runtime::measure::run(&ctx, || draw_migrated_settings(ui, state));
                }
            }
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        migrated_purity_state(),
    )
}

#[test]
fn all_migrated_settings_views_keep_sizing_and_measurement_passes_pure() {
    let mut h = migrated_purity_harness();
    h.run_steps(3);
    for id in [
        "check:settings.gpu",
        "field:settings.copyright",
        "field:mapTemplate",
        "slider:slideshowSlide",
        "button:slideshowResetLayout",
        "slideshow:preview",
        "button:slideshowTemplateSave",
        "field:slideshowIntroText",
    ] {
        assert!(has_rect(&h.state().rects, id), "the migrated views register {id}");
    }
    assert!(h.state().preview_calls > 0, "the live pass calls the preview host callback");
    assert!(h.state().actions.is_empty());
    assert!(h.ctx.memory(|memory| memory.focused()).is_none());
    let snapshot = h.state().snapshot();
    let calls = h.state().preview_calls;

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().actions.is_empty(), "{pass:?} emitted actions: {:?}", h.state().actions);
        assert!(h.state().rects.is_empty(), "{pass:?} published live automation aliases: {:?}", h.state().rects);
        assert_eq!(h.state().snapshot(), snapshot, "{pass:?} changed a settings snapshot");
        assert!(h.ctx.memory(|memory| memory.focused()).is_none(), "{pass:?} took keyboard focus");
        assert_eq!(h.state().preview_calls, calls, "{pass:?} called the preview host callback");
    }

    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state().actions.is_empty());
    assert!(has_rect(&h.state().rects, "slideshow:preview"), "controls return after speculative passes");
    assert!(h.state().preview_calls > calls, "the preview callback resumes after speculative passes");
}
