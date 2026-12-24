//! Headless coverage for the migrated Presets and Keyword List surfaces.
use std::collections::HashMap;
use std::sync::Arc;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, TextureId, Ui, Vec2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    keyword_list::{Action as KeywordAction, DropTarget, Flat, KeywordNode, PhotoDrop, Shown, Ticks},
    presets::{Action as PresetAction, Applied, PresetEntry, PresetGroup, PresetPanel, grouped},
};
use lightcraft_workspace_ui::{
    keyword_list as keyword_view,
    labels::Labels,
    presets as presets_view,
    registry::{self, WidgetHit},
};

use super::import_forms::setup;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pass {
    #[default]
    Real,
    Sizing,
    Measure,
}

#[derive(Default)]
struct Capture {
    pass: Pass,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Capture {
    fn rect(&self, id: &str) -> Rect {
        self.rects
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("missing rect {id}; have {:?}", self.rects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }

    fn has(&self, id: &str) -> bool {
        self.rects.iter().any(|(name, _)| name == id)
    }

    fn hit(&self, id: &str) -> WidgetHit {
        self.hits.iter().find(|(name, _)| name == id).map(|(_, hit)| *hit).expect("published hit")
    }
}

fn draw_capture(state: &mut Capture, ui: &mut Ui, mut draw: impl FnMut(&mut Ui)) {
    let _ = registry::take_registries(ui.ctx());
    let ctx = ui.ctx().clone();
    match state.pass {
        Pass::Real => draw(ui),
        Pass::Sizing => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            draw(&mut child);
        }
        Pass::Measure => craft::ui::runtime::measure::run(&ctx, || draw(ui)),
    }
    (state.rects, state.hits) = registry::take_registries(ui.ctx());
}

fn click_at<S: 'static>(h: &mut Harness<'static, S>, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.run_steps(2);
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

struct PresetHost {
    thumbs: bool,
    hover: Option<(String, String)>,
    thumb_requests: Vec<String>,
}

impl presets_view::Host for PresetHost {
    fn thumbnails(&self) -> bool {
        self.thumbs
    }
    fn set_thumbnails(&mut self, on: bool) {
        self.thumbs = on;
    }
    fn thumbnail(&mut self, id: &str) -> Option<(TextureId, Vec2)> {
        self.thumb_requests.push(id.to_owned());
        Some((TextureId::User(1), vec2(64., 42.)))
    }
    fn hover(&mut self, _: &egui::Context, id: &str, label: &str) {
        self.hover = Some((id.to_owned(), label.to_owned()));
    }
    fn hover_active(&self) -> bool {
        self.hover.is_some()
    }
}

struct PresetsState {
    model: PresetPanel,
    options: presets_view::Options,
    host: PresetHost,
    actions: Vec<PresetAction>,
    capture: Capture,
}

fn preset_model() -> PresetPanel {
    let entries: Arc<[PresetEntry]> = vec![
        PresetEntry { id: "p1".into(), name: "Warm".into(), group: "Color".into(), builtin: true, favorite: true },
        PresetEntry { id: "p2".into(), name: "Cool".into(), group: "Color".into(), builtin: true, favorite: false },
        PresetEntry { id: "p3".into(), name: "Mine".into(), group: "Mine".into(), builtin: false, favorite: false },
    ]
    .into();
    let groups: Arc<[PresetGroup]> = grouped(&entries, &[], &[]).into();
    PresetPanel { library: 1, generation: 1, entries, groups }
}

fn presets_harness() -> Harness<'static, PresetsState> {
    let model = preset_model();
    Harness::builder().with_context_setup(setup).with_size(vec2(420., 640.)).build_ui_state(
        |ui, state: &mut PresetsState| {
            state.host.hover = None;
            let model = state.model.clone();
            let options = state.options.clone();
            let host = &mut state.host;
            let actions = &mut state.actions;
            draw_capture(&mut state.capture, ui, |ui| {
                let output = presets_view::show(ui, &model, &options, host, &Labels::default());
                actions.extend(output.actions);
            });
        },
        PresetsState {
            model,
            options: presets_view::Options { workspace: true, inline: false, active: Some(7), marked: None, applied: None },
            host: PresetHost { thumbs: false, hover: None, thumb_requests: Vec::new() },
            actions: Vec::new(),
            capture: Capture::default(),
        },
    )
}

#[test]
fn presets_search_fold_hover_menus_and_thumbnails_emit_clean_intents() {
    let mut h = presets_harness();
    h.run_steps(3);
    assert!(h.state().capture.has("preset:p1"));
    assert!(h.state().capture.has("preset:p2"));
    assert!(h.state().capture.has("presetGroup:Color"));
    let p1 = h.state().capture.rect("preset:p1").center();
    h.event(Event::PointerMoved(p1));
    h.run_steps(2);
    assert_eq!(h.state().host.hover.as_ref().map(|(id, _)| id.as_str()), Some("p1"));
    let group = h.state().capture.rect("presetGroup:Color").center();
    h.event(Event::PointerMoved(group));
    h.run_steps(2);
    assert_eq!(h.state().host.hover.as_ref().map(|(id, _)| id.as_str()), Some("p1"), "moving across a header restores the hovered preset");

    let group = h.state().capture.rect("presetGroup:Color").center();
    click_at(&mut h, group);
    assert!(!h.state().capture.has("preset:p2"), "a closed group hides its rows");
    let group = h.state().capture.rect("presetGroup:Color").center();
    click_at(&mut h, group);
    assert!(h.state().capture.has("preset:p2"));

    let field = h.state().capture.rect("field:filterPresets").center();
    click_at(&mut h, field);
    h.event(Event::Text("cool".into()));
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().capture.has("preset:p2"));
    assert!(!h.state().capture.has("preset:p1") && !h.state().capture.has("preset:p3"));
    assert!(h.state().capture.has("button:presetShowAll"));
    let show = h.state().capture.rect("button:presetShowAll").center();
    click_at(&mut h, show);
    assert!(h.state().capture.has("preset:p1"));

    h.state_mut().host.thumbs = true;
    h.run_steps(3);
    assert!(h.state().host.thumb_requests.iter().any(|id| id == "p1"), "thumbnail slot receives the host texture");

    let more = h.state().capture.rect("icon:presetMore").center();
    click_at(&mut h, more);
    assert!(h.state().capture.has("presetMenu:thumbnails"));
    let thumbs = h.state().capture.rect("presetMenu:thumbnails").center();
    click_at(&mut h, thumbs);
    assert!(h.state().actions.contains(&PresetAction::ToggleThumbnails));
    h.key_press(Key::Escape);
    h.run_steps(3);

    let p2 = h.state().capture.rect("preset:p2").center();
    h.event(Event::PointerMoved(p2));
    h.run_steps(2);
    h.event(Event::PointerButton { pos: p2, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerButton { pos: p2, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    h.get_by_label("Add to Favorites").click();
    h.run_steps(2);
    assert!(h.state().actions.contains(&PresetAction::Favorite { id: "p2".into(), favorite: true }));
    let p2 = h.state().capture.rect("preset:p2").center();
    click_at(&mut h, p2);
    assert!(h.state().actions.iter().any(|a| matches!(a, PresetAction::Apply { id, .. } if id == "p2")));
}

#[test]
fn presets_picker_rows_and_measurement_purity() {
    #[derive(Default)]
    struct PickerState {
        picked: Option<String>,
        rects: Vec<(String, Rect)>,
    }
    let entries: Arc<[PresetEntry]> = preset_model().entries;
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(360., 240.)).build_ui_state(
        |ui, state: &mut PickerState| {
            let _ = registry::take_registries(ui.ctx());
            if let Some(picked) = presets_view::picker_rows(ui, "pick", 1, &entries, Some("p2"), &Labels::default()) {
                state.picked = Some(picked);
            }
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        PickerState::default(),
    );
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Mine").click();
    h.run_steps(2);
    assert_eq!(h.state().picked.as_deref(), Some("p3"));

    for pass in [Pass::Measure, Pass::Sizing] {
        let mut h = presets_harness();
        h.state_mut().options.applied = Some(Applied { id: "p1".into(), amount: 100.0 });
        h.run_steps(2);
        let target = h.state().capture.rect("preset:p1").center();
        h.state_mut().capture.pass = pass;
        h.run_steps(3);
        let before = h.state().actions.len();
        click_at(&mut h, target);
        assert_eq!(h.state().actions.len(), before, "measuring never emits an action");
        assert!(!h.state().capture.hits.iter().any(|(id, _)| id.starts_with("preset:") || id.starts_with("presetMenu:")));
    }
}

struct KeywordHost {
    flat: Arc<Flat>,
    ticks: Arc<Ticks>,
    drops: HashMap<String, PhotoDrop>,
}

impl keyword_view::Host for KeywordHost {
    fn rows(&mut self, filter: &str, open: &[String]) -> (Arc<Flat>, Arc<Vec<Shown>>, Arc<Ticks>) {
        (self.flat.clone(), Arc::new(self.flat.rows(filter, open)), self.ticks.clone())
    }
    fn shown_under(&self, _: &Ui, rect: Rect, pointer: Option<Pos2>) -> bool {
        pointer.is_some_and(|p| rect.contains(p))
    }
    fn photo_drop(&self, path: &str) -> PhotoDrop {
        self.drops.get(path).copied().unwrap_or(PhotoDrop { total: 2, lacking: 1 })
    }
}

struct KeywordState {
    host: KeywordHost,
    open: Vec<String>,
    selected: Option<String>,
    dragging_keyword: Option<String>,
    dragging_photos: Option<Vec<u64>>,
    reveal: Option<String>,
    folded: bool,
    actions: Vec<KeywordAction>,
    capture: Capture,
}

fn keyword_harness() -> Harness<'static, KeywordState> {
    let tree = vec![
        KeywordNode { path: "beach".into(), name: "beach".into(), count: 1, children: vec![] },
        KeywordNode {
            path: "travel".into(),
            name: "travel".into(),
            count: 2,
            children: vec![
                KeywordNode {
                    path: "travel|Italy".into(),
                    name: "Italy".into(),
                    count: 1,
                    children: vec![KeywordNode { path: "travel|Italy|Rome".into(), name: "Rome".into(), count: 1, children: vec![] }],
                },
                KeywordNode { path: "travel|Spain".into(), name: "Spain".into(), count: 1, children: vec![] },
            ],
        },
    ];
    let flat = Arc::new(Flat::of(&tree));
    let lists = [vec!["beach".to_string(), "travel|Italy|Rome".to_string()], vec!["travel|Spain".to_string()]];
    let ticks = Arc::new(Ticks::from_keyword_lists(lists.iter().map(Vec::as_slice)));
    Harness::builder().with_context_setup(setup).with_size(vec2(460., 720.)).build_ui_state(
        |ui, state: &mut KeywordState| {
            let labels = Labels::default();
            let mut emitted = Vec::new();
            {
                let model = keyword_view::Model {
                    open: &state.open,
                    selected: state.selected.as_deref(),
                    dragging_keyword: state.dragging_keyword.as_deref(),
                    dragging_photos: state.dragging_photos.as_deref(),
                    reveal: state.reveal.as_deref(),
                    has_selection: true,
                    default_parent: Some("travel"),
                    shortcuts: &["beach".to_string()],
                    folded: state.folded,
                };
                let host = &mut state.host;
                draw_capture(&mut state.capture, ui, |ui| {
                    emitted = keyword_view::panel_view(ui, &model, host, &labels).actions;
                });
            }
            for action in &emitted {
                match action {
                    KeywordAction::TogglePanel => state.folded = !state.folded,
                    KeywordAction::ToggleOpen { path, open } => {
                        let key = path.to_lowercase();
                        if *open {
                            if !state.open.iter().any(|known| known.eq_ignore_ascii_case(&key)) {
                                state.open.push(key);
                            }
                        } else {
                            state.open.retain(|known| !known.eq_ignore_ascii_case(&key));
                        }
                    }
                    KeywordAction::Select(path) => state.selected = Some(path.clone()),
                    KeywordAction::StartKeywordDrag(path) => state.dragging_keyword = Some(path.clone()),
                    KeywordAction::CancelKeywordDrag(_) => state.dragging_keyword = None,
                    KeywordAction::DropKeyword { .. } | KeywordAction::DropPhotos { .. } | KeywordAction::EndPhotoDrag => {
                        state.dragging_keyword = None;
                        state.dragging_photos = None;
                    }
                    KeywordAction::RevealTaken(_) => state.reveal = None,
                    _ => {}
                }
            }
            state.actions.extend(emitted);
        },
        KeywordState {
            host: KeywordHost { flat, ticks, drops: HashMap::new() },
            open: Vec::new(),
            selected: None,
            dragging_keyword: None,
            dragging_photos: None,
            reveal: None,
            folded: false,
            actions: Vec::new(),
            capture: Capture::default(),
        },
    )
}

#[test]
fn keyword_rows_ticks_fold_check_search_and_focus_follow_intents() {
    let mut h = keyword_harness();
    h.run_steps(3);
    assert!(h.state().capture.has("keywordRow:beach") && h.state().capture.has("keywordRow:travel"));
    assert!(h.state().capture.has("keywordRowToggle:travel"));
    assert!(h.state().capture.has("keywordInside:travel"));
    assert!(!h.state().capture.has("keywordRow:travel|Italy"));
    let toggle = h.state().capture.rect("keywordRowToggle:travel").center();
    click_at(&mut h, toggle);
    assert!(h.state().capture.has("keywordRow:travel|Italy") && h.state().capture.has("keywordRow:travel|Spain"));

    let check = h.state().capture.rect("keywordCheck:beach").center();
    click_at(&mut h, check);
    assert!(h.state().actions.contains(&KeywordAction::Check { path: "beach".into(), remove: false }));

    let field = h.state().capture.rect("field:keywordFilter").center();
    click_at(&mut h, field);
    h.event(Event::Text("italy".into()));
    h.run_steps(3);
    assert!(h.state().capture.has("keywordRow:travel|Italy"));
    assert!(!h.state().capture.has("keywordRow:beach"), "the filter hides non-matches");
    let _ = h.state().capture.rect("field:keywordFilter").center();
    click_at(&mut h, field);
    h.key_press_modifiers(Modifiers { command: true, ctrl: true, ..Default::default() }, Key::A);
    h.run_steps(2);
    h.key_press(Key::Backspace);
    h.run_steps(3);
    assert!(h.state().capture.has("keywordRow:beach"));

    let field = h.state().capture.rect("field:keywordFilter").center();
    click_at(&mut h, field);
    h.key_press(Key::Tab);
    h.run_steps(2);
    let create = h.state().capture.hit("keywordList:create").id;
    assert_eq!(craft::ui::runtime::focus::focused_rec(&h.ctx).map(|r| r.stop.id), Some(create));
    h.key_press(Key::Tab);
    h.run_steps(2);
    let first = h.state().capture.hit("keywordRow:beach").id;
    assert_eq!(craft::ui::runtime::focus::focused_rec(&h.ctx).map(|r| r.stop.id), Some(first), "Tab skips disabled Delete and reaches the first row");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().selected.as_deref(), Some("beach"));
}

#[test]
fn keyword_drag_drop_rules_and_measuring_purity() {
    let mut h = keyword_harness();
    h.run_steps(3);
    let toggle = h.state().capture.rect("keywordRowToggle:travel").center();
    click_at(&mut h, toggle);

    h.state_mut().dragging_keyword = Some("travel".into());
    let child = h.state().capture.rect("keywordRow:travel|Spain").center();
    h.event(Event::PointerMoved(child));
    h.run_steps(2);
    h.event(Event::PointerButton { pos: child, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(!h.state().actions.iter().any(|a| matches!(a, KeywordAction::DropKeyword { .. })), "a keyword never drops inside itself");
    assert!(!h.ctx.data(|d| d.get_temp::<(u64, String)>(egui::Id::unique("drag-keyword-hint"))).is_none());

    h.state_mut().dragging_keyword = Some("beach".into());
    let travel = h.state().capture.rect("keywordRow:travel").center();
    h.event(Event::PointerMoved(travel));
    h.run_steps(2);
    h.event(Event::PointerButton { pos: travel, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(
        h.state().actions.iter().any(
            |a| matches!(a, KeywordAction::DropKeyword { keyword, target: DropTarget::Keyword(path) } if keyword == "beach" && path == "travel")
        )
    );

    h.state_mut().dragging_photos = Some(vec![1, 2]);
    let beach = h.state().capture.rect("keywordRow:beach").center();
    h.event(Event::PointerMoved(beach));
    h.run_steps(2);
    h.event(Event::PointerButton { pos: beach, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|a| matches!(a, KeywordAction::DropPhotos { ids, path } if ids == &[1, 2] && path == "beach")));

    for pass in [Pass::Measure, Pass::Sizing] {
        let mut h = keyword_harness();
        h.run_steps(2);
        let beach = h.state().capture.rect("keywordRow:beach").center();
        h.state_mut().capture.pass = pass;
        h.run_steps(3);
        let before = h.state().actions.len();
        click_at(&mut h, beach);
        assert_eq!(h.state().actions.len(), before, "measuring emits no row actions");
        assert!(!h.state().capture.hits.iter().any(|(id, _)| id.starts_with("keywordRow:")));
    }
}
