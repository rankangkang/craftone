//! Standalone rendering and interaction coverage for the classic top bar, bottom bar and tool strip.

use egui::{Event, Key, Modifiers, MouseWheelSource, PointerButton, Pos2, Rect, TouchPhase, Ui, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    bottombar as bottom,
    strip::{self as strip_api},
    topbar::{self as top},
};
use lightcraft_workspace_ui::{
    bottombar as bottom_view,
    registry::{self, WidgetHit},
    strip as strip_view,
    text::Text,
    theme::Tokens,
    topbar as top_view,
};

use super::import_forms::setup;

struct TestText;

impl Text for TestText {
    fn label<'a>(&'a self, key: &'a str) -> &'a str {
        key
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pass {
    #[default]
    Real,
    Sizing,
    Measure,
}

#[derive(Default)]
struct Capture {
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Capture {
    fn has(&self, id: &str) -> bool {
        self.rects.iter().any(|(name, _)| name == id)
    }

    fn rect(&self, id: &str) -> Rect {
        self.rects
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("missing rect {id}; have {:?}", self.rects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }

    fn hit(&self, id: &str) -> WidgetHit {
        self.hits
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, hit)| *hit)
            .unwrap_or_else(|| panic!("missing hit {id}; have {:?}", self.hits.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }
}

trait HasCapture {
    fn capture(&self) -> &Capture;
}

fn pointer<S>(h: &mut Harness<'_, S>, at: Pos2, button: PointerButton, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click_at<S>(h: &mut Harness<'_, S>, at: Pos2, button: PointerButton) {
    pointer(h, at, button, true);
    pointer(h, at, button, false);
    h.run_steps(1);
}

fn click_id<S: HasCapture>(h: &mut Harness<'_, S>, id: &str, button: PointerButton) {
    let at = h.state().capture().rect(id).center();
    click_at(h, at, button);
}

fn settle<S: HasCapture>(h: &mut Harness<'_, S>, ids: &[&str]) {
    let mut last = Vec::new();
    let mut still = 0;
    for _ in 0..80 {
        h.run_steps(1);
        let now: Vec<Rect> =
            ids.iter().filter_map(|id| h.state().capture().rects.iter().find(|(name, _)| name == id).map(|(_, rect)| *rect)).collect();
        if !now.is_empty() && now == last {
            still += 1;
            if still >= 3 {
                return;
            }
        } else {
            still = 0;
            last = now;
        }
    }
}

fn api_rect(rect: Rect) -> lightcraft_workspace_api::geometry::Rect {
    lightcraft_workspace_api::geometry::Rect::new(rect.min.x, rect.min.y, rect.max.x, rect.max.y)
}

fn full_visibility(rect: Rect, visible: Rect) -> bool {
    let shown = rect.intersect(visible);
    shown.is_positive() && shown.height() >= rect.height() - 0.5
}

fn wheel<S>(h: &mut Harness<'_, S>, at: Pos2, dy: f32) {
    h.event(Event::PointerMoved(at));
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(4);
}

#[derive(Default)]
struct TopbarState {
    capture: Capture,
    actions: Vec<top::Action>,
    menu_rooms: Vec<f32>,
    search: String,
    focus_search: bool,
    filter_bar: bool,
    filter_count: usize,
    left_panel: bool,
    appearance: top::AppearanceMode,
    selected_theme: String,
    favorite_themes: Vec<String>,
    pass: Pass,
}

impl HasCapture for TopbarState {
    fn capture(&self) -> &Capture {
        &self.capture
    }
}

fn draw_topbar(ui: &mut Ui, state: &mut TopbarState) {
    let _ = registry::take_registries(ui.ctx());
    let pass = state.pass;
    let mut draw = |ui: &mut Ui| {
        let full = ui.max_rect();
        let layout_state = top::LayoutState {
            integrated_titlebar: false,
            fullscreen: false,
            workspace_controls: true,
            native_menu: false,
            unsaved: false,
            menu_width: 0.0,
        };
        let layout = top::layout(api_rect(full), layout_state);
        let snapshot = top::Snapshot {
            search: top::SearchModel { library: 1, text: state.search.clone(), focus: state.focus_search, carrying: false },
            filters: top::FilterModel { active: state.filter_bar, count: state.filter_count, bar: state.filter_bar },
            layout: layout_state,
            left_panel: state.left_panel,
            appearance: state.appearance,
            favorite_themes: state.favorite_themes.clone(),
            selected_theme: state.selected_theme.clone(),
            import_shortcut: None,
            unsaved: None,
        };
        let mut in_window = |_ui: &mut Ui, room: f32| state.menu_rooms.push(room);
        let actions = top_view::show(ui, &snapshot, &layout, &TestText, &mut in_window);
        state.actions.extend(actions);
    };
    egui::Panel::top("top_bar").exact_size(42.0).frame(egui::Frame::NONE).show(ui, |ui| match pass {
        Pass::Real => draw(ui),
        Pass::Sizing => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            draw(&mut child);
        }
        Pass::Measure => {
            let ctx = ui.ctx().clone();
            craft::ui::runtime::measure::run(&ctx, || draw(ui));
        }
    });
    let (rects, hits) = registry::take_registries(ui.ctx());
    state.capture = Capture { rects, hits };
}

fn topbar_harness(width: f32) -> Harness<'static, TopbarState> {
    Harness::builder().with_context_setup(setup).with_size(vec2(width, 420.0)).build_ui_state(
        |ui, state: &mut TopbarState| draw_topbar(ui, state),
        TopbarState {
            filter_bar: true,
            filter_count: 2,
            left_panel: true,
            favorite_themes: vec!["paper".into()],
            selected_theme: "charcoal".into(),
            ..Default::default()
        },
    )
}

#[test]
fn topbar_layout_adapts_to_narrow_and_wide_windows_without_overlap() {
    let mut widths = Vec::new();
    for (width, narrow) in [(620.0, true), (1400.0, false)] {
        let mut h = topbar_harness(width);
        h.run_steps(4);
        let capture = &h.state().capture;
        let search = capture.rect("field:search");
        let filter = capture.rect("icon:filter");
        let appearance = capture.rect("icon:appearance");
        let activity = capture.rect("icon:bell");
        widths.push(search.width());
        assert!(search.width() >= 24.0, "search keeps a usable width at {width}");
        assert!(search.intersect(filter).is_negative(), "filter sits beside search at {width}");
        assert!(filter.left() >= search.right() - 0.5);
        assert!(appearance.intersect(activity).is_negative(), "appearance and activity do not overlap at {width}");
        assert!(appearance.right() <= activity.left() + 0.5, "right icons stay right of the appearance button at {width}");
        for (id, rect) in &capture.rects {
            assert!(rect.left() >= 0.0 && rect.right() <= width, "{id} lies outside the window: {rect:?}");
        }
        assert_eq!(capture.has("icon:discord"), !narrow, "narrow layouts hide issue/help actions at {width}");
        assert_eq!(capture.has("icon:help"), !narrow, "narrow layouts hide help at {width}");
        assert!(!capture.has("icon:import") && !capture.has("icon:share"), "workspace controls hide import/share at {width}");
        assert!(h.state().menu_rooms.iter().any(|room| *room > 0.0), "in-window menus get positive room at {width}");
        assert!(h.query_by_label_contains("Filter bar").is_some());
    }
    assert!(widths[1] > widths[0], "the wide bar gives search more room: {widths:?}");
}

#[test]
fn topbar_controls_emit_navigation_filter_search_and_appearance_actions() {
    let mut h = topbar_harness(1400.0);
    h.run_steps(4);
    assert!(h.state().capture.has("icon:discord"));

    h.get_by_label_contains("Filter bar").click();
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&top::Action::ToggleFilterBar));

    h.get_by_label("Show/hide My Photos panel").click();
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&top::Action::ToggleLeftPanel));

    h.get_by_label("Back").click();
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&top::Action::Back));

    h.get_by_label("Activity").click();
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&top::Action::Activity));

    h.get_by_label("View Craftone issues").click();
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&top::Action::Discord));

    h.get_by_label("Keyboard shortcuts").click();
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&top::Action::KeyboardShortcuts));

    let search_at = h.state().capture.rect("field:search").center();
    click_at(&mut h, search_at, PointerButton::Primary);
    h.run_steps(2);
    h.event(Event::Text("moss".into()));
    h.run_steps(3);
    assert!(h.state().actions.iter().any(|action| matches!(action, top::Action::Search { library: 1, text } if text == "moss")));

    let appearance_at = h.state().capture.rect("icon:appearance").center();
    click_at(&mut h, appearance_at, PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(h.state().actions.last(), Some(&top::Action::CycleAppearance));

    click_at(&mut h, appearance_at, PointerButton::Secondary);
    h.run_steps(5);
    h.get_by_label_contains("Appearance Settings").click();
    h.run_steps(5);
    assert_eq!(h.state().actions.last(), Some(&top::Action::OpenAppearanceSettings));

    click_at(&mut h, appearance_at, PointerButton::Secondary);
    h.run_steps(5);
    h.get_by_label("Paper").click();
    h.run_steps(5);
    assert_eq!(h.state().actions.last(), Some(&top::Action::SelectTheme { id: "paper".into() }));
}

#[test]
fn topbar_measure_and_sizing_passes_do_not_focus_open_menus_or_publish_controls() {
    for pass in [Pass::Measure, Pass::Sizing] {
        let mut h = topbar_harness(900.0);
        h.run_steps(3);
        h.state_mut().pass = pass;
        h.state_mut().focus_search = true;
        h.state_mut().actions.clear();
        h.state_mut().menu_rooms.clear();
        h.ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::NULL));
        h.run_steps(4);
        assert!(h.state().actions.is_empty(), "{pass:?} emitted an action");
        assert!(h.state().menu_rooms.is_empty(), "{pass:?} invoked the in-window menu hook");
        assert!(h.state().capture.rects.is_empty(), "{pass:?} registered controls: {:?}", h.state().capture.rects);
        assert!(h.ctx.memory(|memory| memory.focused()).is_none(), "{pass:?} requested focus");
    }

    let mut h = topbar_harness(900.0);
    h.run_steps(3);
    h.state_mut().focus_search = true;
    h.run_steps(4);
    assert!(h.state().capture.has("field:search"));
    assert!(h.ctx.memory(|memory| memory.focused()).is_some(), "the real pass honours focus_search");
}

#[test]
fn topbar_search_keeps_focus_during_a_measure_pass() {
    let mut h = topbar_harness(900.0);
    h.state_mut().focus_search = true;
    h.run_steps(4);
    let focused = h.ctx.memory(|memory| memory.focused());
    assert!(focused.is_some(), "the real pass focuses the search field");
    h.state_mut().focus_search = false;

    h.state_mut().pass = Pass::Measure;
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(h.ctx.memory(|memory| memory.focused()), focused, "a measure pass blurred the search field");
    h.state_mut().pass = Pass::Real;
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert!(h.ctx.memory(|memory| memory.focused()).is_none(), "Return still blurs the search field in a real pass");
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum BottomPass {
    #[default]
    Real,
    Sizing,
    Measure,
}

struct BottomState {
    capture: Capture,
    actions: Vec<bottom::Action>,
    model: bottom::Snapshot,
    pass: BottomPass,
}

impl BottomState {
    fn new(view: bottom::ViewMode, active: Option<bottom::Marks>) -> Self {
        Self {
            capture: Capture::default(),
            actions: Vec::new(),
            model: bottom::Snapshot {
                library: 1,
                view,
                sort: bottom::SortState { key: bottom::SortKey::CaptureDate, ascending: true, group: bottom::GroupBy::Auto, hold_view: false },
                active,
                has_clipboard: false,
                zoom: bottom::Zoom::Fit,
                click_zoom: 200,
                thumb_size: 150.0,
                auto_advance: false,
                filmstrip: false,
                before_after: false,
                face_boxes: false,
                active_target: false,
                flag_owner: 1,
                transfer_owner: 1,
            },
            pass: BottomPass::Real,
        }
    }
}

impl HasCapture for BottomState {
    fn capture(&self) -> &Capture {
        &self.capture
    }
}

fn draw_bottom(ui: &mut Ui, state: &mut BottomState) {
    let _ = registry::take_registries(ui.ctx());
    let actions = match state.pass {
        BottomPass::Real => bottom_view::show(ui, &state.model, &TestText),
        BottomPass::Sizing => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            bottom_view::show(&mut child, &state.model, &TestText)
        }
        BottomPass::Measure => {
            let ctx = ui.ctx().clone();
            craft::ui::runtime::measure::run(&ctx, || bottom_view::show(ui, &state.model, &TestText))
        }
    };
    state.actions.extend(actions);
    let (rects, hits) = registry::take_registries(ui.ctx());
    state.capture = Capture { rects, hits };
}

fn bottom_harness(width: f32, height: f32, view: bottom::ViewMode) -> Harness<'static, BottomState> {
    Harness::builder().with_context_setup(setup).with_size(vec2(width, height)).build_ui_state(
        |ui, state: &mut BottomState| draw_bottom(ui, state),
        BottomState::new(view, Some(bottom::Marks { rating: 2, flag: bottom::Flag::Pick })),
    )
}

fn ensure_sort_menu(h: &mut Harness<'_, BottomState>) {
    if h.query_by_label("Ascending").is_none() {
        click_id(h, "icon:sort", PointerButton::Primary);
        h.run_steps(4);
    }
    assert!(h.query_by_label("Ascending").is_some(), "sort menu is open");
}

#[test]
fn bottombar_responsive_layout_separates_view_sort_pill_and_copy_controls() {
    for (width, compact, pill, copy) in [(320.0, true, false, false), (700.0, false, true, false), (1100.0, false, true, true)] {
        let mut h = bottom_harness(width, 220.0, bottom::ViewMode::PhotoGrid);
        h.run_steps(4);
        let capture = &h.state().capture;
        assert_eq!(capture.has("icon:viewOptions"), compact, "compact view menu at {width}");
        assert_eq!(capture.has("icon:photoGrid") && capture.has("icon:sort"), !compact, "wide view modes and sort at {width}");
        assert_eq!(capture.has("star:bottom:1"), pill, "pill visibility at {width}");
        assert_eq!(capture.has("button:copySettings") && capture.has("icon:copyGear"), copy, "copy controls at {width}");
        if pill {
            assert!(capture.has("flag:pick"));
        }
        for (id, rect) in &capture.rects {
            assert!(rect.left() >= 0.0 && rect.right() <= width, "{id} leaves the window at {width}: {rect:?}");
        }
        for (index, (id, rect)) in capture.rects.iter().enumerate() {
            for (other_id, other) in capture.rects.iter().skip(index + 1) {
                assert!(!rect.intersect(*other).is_positive(), "{id} overlaps {other_id} at {width}: {rect:?} / {other:?}");
            }
        }
        if copy {
            let pill_right = capture.rect("star:bottom:5").right();
            let button = capture.rect("button:copySettings");
            let gear = capture.rect("icon:copyGear");
            assert!(button.left() >= pill_right, "copy sits right of the rating pill");
            assert!(gear.left() >= button.right(), "copy settings gear follows the copy button");
        }
    }
}

#[test]
fn bottombar_sort_view_marks_and_transfer_controls_emit_typed_actions() {
    let mut h = bottom_harness(1100.0, 760.0, bottom::ViewMode::PhotoGrid);
    h.run_steps(4);

    h.get_by_label("Square Grid").click();
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::View(bottom::ViewMode::SquareGrid)));

    ensure_sort_menu(&mut h);
    h.get_by_label("File Name").click();
    h.run_steps(8);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::SortKey(bottom::SortKey::FileName)));

    ensure_sort_menu(&mut h);
    h.get_by_label("Descending").click();
    h.run_steps(8);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::SortDirection(false)));

    ensure_sort_menu(&mut h);
    h.get_by_label("Month").click();
    h.run_steps(8);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::SortGroup(bottom::GroupBy::Month)));

    h.state_mut().model.sort.key = bottom::SortKey::Random;
    h.state_mut().model.sort.hold_view = true;
    h.run_steps(2);
    ensure_sort_menu(&mut h);
    h.get_by_label("Reshuffle").click();
    h.run_steps(8);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::Reshuffle));
    ensure_sort_menu(&mut h);
    h.get_by_label("Refresh View").click();
    h.run_steps(8);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::Refresh));

    click_id(&mut h, "star:bottom:4", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::Rate(4)));
    click_id(&mut h, "flag:reject", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::Flag(bottom::Flag::Reject)));
    click_id(&mut h, "flag:unflag", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::Flag(bottom::Flag::None)));

    click_id(&mut h, "button:copySettings", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::Transfer));
    h.state_mut().model.has_clipboard = true;
    h.run_steps(2);
    assert!(h.query_by_label("Paste Edit Settings").is_some());
    click_id(&mut h, "button:copySettings", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::Transfer));
    click_id(&mut h, "icon:copyGear", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::CopySettings));
}

#[test]
fn bottombar_detail_zoom_menus_and_toggles_emit_typed_actions() {
    let mut h = bottom_harness(1100.0, 320.0, bottom::ViewMode::Detail);
    h.run_steps(4);
    assert!(h.state().capture.has("dropdown:zoom") && h.state().capture.has("dropdown:clickZoom"));

    for (label, action) in
        [("Before/After", bottom::Action::BeforeAfter), ("Face boxes", bottom::Action::FaceBoxes), ("Filmstrip", bottom::Action::Filmstrip)]
    {
        h.get_by_label(label).click();
        h.run_steps(2);
        assert_eq!(h.state().actions.last(), Some(&action), "{label}");
    }

    for (choice, expected) in
        [("200%", bottom::Zoom::Percent(200.0)), ("Fill", bottom::Zoom::Fill), ("1600%", bottom::Zoom::Percent(1600.0)), ("Fit", bottom::Zoom::Fit)]
    {
        click_id(&mut h, "dropdown:zoom", PointerButton::Primary);
        h.run_steps(4);
        h.get_by_role_and_label(egui::accesskit::Role::MenuItemRadio, choice).click();
        h.run_steps(8);
        assert_eq!(h.state().actions.last(), Some(&bottom::Action::Zoom(expected)), "{choice}");
    }

    click_id(&mut h, "dropdown:clickZoom", PointerButton::Primary);
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::MenuItemRadio, "4:1").click();
    h.run_steps(8);
    assert_eq!(h.state().actions.last(), Some(&bottom::Action::ClickZoom(400)));

    let mut compare = bottom_harness(1100.0, 320.0, bottom::ViewMode::Compare);
    compare.run_steps(4);
    compare.get_by_label("Auto Advance after rating or flagging").click();
    compare.run_steps(2);
    assert_eq!(compare.state().actions.last(), Some(&bottom::Action::AutoAdvance));
}

#[test]
fn bottombar_compact_menu_keeps_click_zoom_and_slider_steps_emit_thumb_size() {
    let mut compact = bottom_harness(320.0, 320.0, bottom::ViewMode::Detail);
    compact.run_steps(4);
    assert!(!compact.state().capture.has("dropdown:clickZoom"));
    compact.get_by_label("View").click();
    compact.run_steps(3);
    compact.get_by_label("Click 2:1").click();
    compact.run_steps(3);
    compact.get_by_label("8:1").click();
    compact.run_steps(4);
    assert_eq!(compact.state().actions.last(), Some(&bottom::Action::ClickZoom(800)));

    let mut grid = bottom_harness(1100.0, 320.0, bottom::ViewMode::PhotoGrid);
    grid.run_steps(4);
    assert!(grid.state().capture.has("slider:thumbSize"));
    grid.get_by_label("Thumbnail size").focus();
    grid.run_steps(2);
    grid.key_press(Key::ArrowRight);
    grid.run_steps(3);
    assert!(matches!(grid.state().actions.last(), Some(bottom::Action::ThumbSize(size)) if *size > 150.0));
}

#[test]
fn bottombar_measure_and_sizing_passes_stay_pure() {
    for pass in [BottomPass::Measure, BottomPass::Sizing] {
        let mut h = bottom_harness(1100.0, 320.0, bottom::ViewMode::Detail);
        h.run_steps(3);
        h.state_mut().pass = pass;
        h.state_mut().actions.clear();
        h.ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::NULL));
        h.run_steps(4);
        assert!(h.state().actions.is_empty(), "{pass:?} emitted an action");
        assert!(h.ctx.memory(|memory| memory.focused()).is_none(), "{pass:?} moved focus");
        let capture = &h.state().capture;
        assert!(!capture.has("star:bottom:1") && !capture.has("flag:pick"), "{pass:?} published marks");
        assert!(!capture.has("dropdown:zoom") && !capture.has("dropdown:clickZoom"), "{pass:?} published zoom menus");
        // The protected copy/paste flow tests keep the legacy automation observations for these two controls.
        assert!(
            capture.rects.iter().all(|(id, _)| id == "button:copySettings" || id == "icon:copyGear"),
            "{pass:?} published unexpected controls: {:?}",
            capture.rects
        );
        if pass == BottomPass::Sizing {
            for id in ["button:copySettings", "icon:copyGear"] {
                assert!(!capture.hit(id).interact_rect.is_positive(), "sizing {id} retains no interaction bounds");
            }
        }
    }
}

struct StripState {
    capture: Capture,
    actions: Vec<strip_api::Action>,
    model: strip_api::Snapshot,
    pass: Pass,
}

impl StripState {
    fn new() -> Self {
        Self {
            capture: Capture::default(),
            actions: Vec::new(),
            model: strip_api::Snapshot { library: 1, has_photo: true, right: strip_api::RightPanel::None, presets: false, locked: false },
            pass: Pass::Real,
        }
    }
}

impl HasCapture for StripState {
    fn capture(&self) -> &Capture {
        &self.capture
    }
}

fn draw_strip(ui: &mut Ui, state: &mut StripState) {
    let _ = registry::take_registries(ui.ctx());
    let actions = match state.pass {
        Pass::Real => strip_view::show(ui, &state.model, &TestText),
        Pass::Sizing => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            strip_view::show(&mut child, &state.model, &TestText)
        }
        Pass::Measure => {
            let ctx = ui.ctx().clone();
            craft::ui::runtime::measure::run(&ctx, || strip_view::show(ui, &state.model, &TestText))
        }
    };
    state.actions.extend(actions);
    let (rects, hits) = registry::take_registries(ui.ctx());
    state.capture = Capture { rects, hits };
}

fn strip_harness(width: f32, height: f32) -> Harness<'static, StripState> {
    Harness::builder()
        .with_context_setup(setup)
        .with_size(vec2(width, height))
        .build_ui_state(|ui, state: &mut StripState| draw_strip(ui, state), StripState::new())
}

const STRIP_BUTTONS: [&str; 11] = [
    "icon:presets",
    "icon:edit",
    "icon:crop",
    "icon:remove",
    "icon:masking",
    "icon:redeye",
    "icon:versions",
    "icon:activity",
    "icon:more",
    "icon:keywords",
    "icon:info",
];

#[test]
fn strip_tall_layout_anchors_groups_and_emits_panel_actions() {
    let mut h = strip_harness(300.0, 700.0);
    h.run_steps(4);
    let capture = &h.state().capture;
    let rects: Vec<Rect> = STRIP_BUTTONS.iter().map(|id| capture.rect(id)).collect();
    for pair in rects.windows(2) {
        assert!(pair[1].top() >= pair[0].bottom(), "strip buttons overlap: {:?}", pair);
    }
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 700.0));
    assert!(rects.iter().all(|rect| full_visibility(*rect, screen)));
    let top_gap = rects[0].top() - screen.top();
    let bottom_gap = screen.bottom() - rects[10].bottom();
    assert!((top_gap - bottom_gap).abs() < 1.5, "Presets starts {top_gap} below the top, Info ends {bottom_gap} above the bottom");
    assert!((rects[10].top() - rects[9].bottom() - strip_api::GAP).abs() < 0.5);
    assert!((rects[8].bottom() - rects[0].top() - strip_api::TOP_H).abs() < 0.5);

    for (id, action) in [
        ("icon:presets", strip_api::Action::Open(strip_api::Target::Presets)),
        ("icon:crop", strip_api::Action::Open(strip_api::Target::Crop)),
        ("icon:more", strip_api::Action::About),
        ("icon:keywords", strip_api::Action::Open(strip_api::Target::Keywords)),
        ("icon:info", strip_api::Action::Open(strip_api::Target::Info)),
    ] {
        click_id(&mut h, id, PointerButton::Primary);
        h.run_steps(2);
        assert_eq!(h.state().actions.last(), Some(&action), "{id}");
    }

    h.state_mut().model.has_photo = false;
    h.state_mut().actions.clear();
    h.run_steps(3);
    click_id(&mut h, "icon:crop", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.state().actions.is_empty(), "photo-only controls ignore clicks without a photo");
    click_id(&mut h, "icon:activity", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&strip_api::Action::Open(strip_api::Target::Activity)));
    click_id(&mut h, "icon:more", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&strip_api::Action::About));
}

#[test]
fn strip_short_window_scrolls_reveals_focus_and_returns_to_top() {
    let mut h = strip_harness(300.0, 440.0);
    settle(&mut h, &STRIP_BUTTONS);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 440.0));
    let capture = &h.state().capture;
    let presets = capture.rect("icon:presets");
    let more = capture.rect("icon:more");
    let keywords = capture.rect("icon:keywords");
    let info = capture.rect("icon:info");
    assert!((more.bottom() - presets.top() - strip_api::TOP_H).abs() < 0.5);
    assert!(keywords.top() >= more.bottom() && keywords.top() - more.bottom() <= strip_api::GAP + 2.0);
    assert!(!full_visibility(info, screen), "Info starts out of the short strip's view");
    assert!(full_visibility(presets, screen), "Presets starts in view");

    let strip_x = presets.center().x;
    wheel(&mut h, egui::pos2(strip_x, screen.center().y), -800.0);
    settle(&mut h, &STRIP_BUTTONS);
    assert!(full_visibility(h.state().capture.rect("icon:info"), screen), "wheel scrolling reaches Info");
    assert!(!full_visibility(h.state().capture.rect("icon:presets"), screen), "Presets scrolls out of view");

    wheel(&mut h, egui::pos2(strip_x, screen.center().y), 1200.0);
    settle(&mut h, &STRIP_BUTTONS);
    assert!(full_visibility(h.state().capture.rect("icon:presets"), screen), "wheel scrolling returns to Presets");

    let mut focused = false;
    for _ in 0..40 {
        h.key_press(Key::Tab);
        settle(&mut h, &STRIP_BUTTONS);
        let Some(record) = craft::ui::runtime::focus::focused_rec(&h.ctx) else { continue };
        let Some((id, _)) = h.state().capture.hits.iter().find(|(_, hit)| hit.id == record.stop.id) else {
            if focused {
                break;
            }
            continue;
        };
        focused = true;
        let rect = h.state().capture.rect(id);
        assert!(full_visibility(rect, screen), "focused {id} is out of view: {rect:?}");
    }
    assert!(focused, "Tab reaches the strip");

    wheel(&mut h, egui::pos2(strip_x, screen.center().y), -800.0);
    settle(&mut h, &STRIP_BUTTONS);
    h.set_size(vec2(300.0, 700.0));
    let tall = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 700.0));
    settle(&mut h, &STRIP_BUTTONS);
    assert!(STRIP_BUTTONS.iter().all(|id| full_visibility(h.state().capture.rect(id), tall)));
    h.set_size(vec2(300.0, 440.0));
    settle(&mut h, &STRIP_BUTTONS);
    assert!(full_visibility(h.state().capture.rect("icon:presets"), screen), "returning to a short window starts at the top");
}

#[test]
fn strip_context_menu_emits_dock_actions_and_respects_lock() {
    let mut h = strip_harness(300.0, 700.0);
    h.state_mut().model.right = strip_api::RightPanel::Edit;
    h.state_mut().model.presets = true;
    h.run_steps(4);

    click_id(&mut h, "icon:presets", PointerButton::Secondary);
    h.run_steps(4);
    h.get_by_label("Close panel").click();
    h.run_steps(4);
    assert_eq!(
        h.state().actions.last(),
        Some(&strip_api::Action::Dock(strip_api::DockAction {
            panel: strip_api::DockPanel::Presets,
            operation: strip_api::DockOperation::Close,
            target: None,
        }))
    );

    h.state_mut().actions.clear();
    click_id(&mut h, "icon:presets", PointerButton::Secondary);
    h.run_steps(4);
    h.get_by_label("Move to group").click();
    h.run_steps(4);
    h.get_by_label("Tools").click();
    h.run_steps(4);
    assert_eq!(
        h.state().actions.last(),
        Some(&strip_api::Action::Dock(strip_api::DockAction {
            panel: strip_api::DockPanel::Presets,
            operation: strip_api::DockOperation::Move,
            target: Some(strip_api::DockPanel::Tools),
        }))
    );

    h.state_mut().actions.clear();
    h.state_mut().model.locked = true;
    h.run_steps(3);
    click_id(&mut h, "icon:presets", PointerButton::Secondary);
    h.run_steps(4);
    assert!(h.query_by_label("Close panel").is_some());
    h.get_by_label("Close panel").click();
    h.run_steps(4);
    assert!(h.state().actions.is_empty(), "a locked workspace cannot close a docked panel");
}

#[test]
fn strip_measure_and_sizing_passes_stay_pure() {
    for pass in [Pass::Measure, Pass::Sizing] {
        let mut h = strip_harness(300.0, 440.0);
        h.run_steps(3);
        h.state_mut().pass = pass;
        h.state_mut().actions.clear();
        h.ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::NULL));
        h.run_steps(4);
        assert!(h.state().actions.is_empty(), "{pass:?} emitted an action");
        assert!(h.state().capture.rects.is_empty(), "{pass:?} published controls: {:?}", h.state().capture.rects);
        assert!(h.ctx.memory(|memory| memory.focused()).is_none(), "{pass:?} moved focus");
    }
    let mut h = strip_harness(300.0, 700.0);
    h.run_steps(3);
    let t = Tokens::get(&h.ctx);
    assert!(t.strip_w > 0.0);
    assert!(strip_view::shell_extent(&h.ctx) > 0.0 && strip_view::shell_extent(&h.ctx) <= t.strip_w + 2.0);
    assert!(h.state().capture.has("icon:presets"));
}
