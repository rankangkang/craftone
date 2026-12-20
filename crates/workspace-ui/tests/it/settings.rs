//! Headless Settings shell, shared controls and core tab views.

use std::sync::Arc;

use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, Rect, Ui, Vec2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::settings::{
    AgentAction, AgentSettings, AgentStatus, AgentsSettings, AppearanceAction, AppearanceSettings, DisplayAction, DisplayKind, DisplayProfileInfo,
    DisplaySettings, EditFile, EditFormat, GeneralAction, GeneralSettings, GridBadges, InfoOverlay, InterfaceAction, InterfaceSettings, KeywordChips,
    LanguageOption, LaunchLibrary, LensDatabase, LibraryAction, LibraryLaunch, LightroomImport, LoupeAction, LoupeInfo, LoupeSettings, RecentLibrary,
    Section, StartupView, TempScale, WhenAppClosed,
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
    let mut h = agents_harness(AgentsSettings { supported: true, status: Default::default(), settings: Default::default() });
    h.run_steps(2);
    assert!(h.query_by_label("AI apps reach the open Craftone window once ArtCraft Launcher › Settings › AI agents is available on this computer. Until then they work with Craftone without a window.").is_some());
    assert!(!has_rect(&h.state().rects, "field:agentsReadRoot"));

    h.state_mut().state.supported = false;
    h.run_steps(2);
    assert!(h.query_by_label("AI apps work with the desktop app; the web version has no connection for them.").is_some());
    assert!(!has_rect(&h.state().rects, "field:agentsReadRoot"));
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
