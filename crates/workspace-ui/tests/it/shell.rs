//! Shell/filter/prompt views: pure measurement passes, responsive layout and keyboard activation.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Ui, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    chips::{Chip, Intent as ChipIntent, Snapshot as ChipsSnapshot},
    empty_library::{ActionKind, Hint, Intent as EmptyIntent, Snapshot as EmptySnapshot},
    filterbar::{
        ColorLabel, FilterField, FilterPatch, FilterValue, Flag, Intent as FilterIntent, MediaKind, Page, Presentation, RatingOp,
        Snapshot as FilterSnapshot,
    },
    host::Space,
    library_problem::{
        Availability, BannerSnapshot, ChooserSnapshot, ERROR_WINDOW_ID, ErrorSnapshot, Intent as ProblemIntent, RowSnapshot, WindowSnapshot,
    },
    notices::{PromptAction, PromptModel},
};
use lightcraft_workspace_ui::{
    chips as chips_view, empty_library as empty_view, filterbar as filter_view, library_problem as problem_view, notices as notices_view, registry,
    registry::WidgetHit, text::Text,
};

use super::import_forms::setup;

struct English;

impl Text for English {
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

fn run_view<T>(ui: &mut Ui, pass: Pass, draw: impl FnOnce(&mut Ui) -> Option<T>) -> Option<T> {
    match pass {
        Pass::Real => draw(ui),
        Pass::Sizing => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            draw(&mut child)
        }
        Pass::Measure => {
            let ctx = ui.ctx().clone();
            craft::ui::runtime::measure::run(&ctx, || draw(ui))
        }
    }
}

fn anchor_focus(ui: &mut Ui, pass: Pass, arm: &mut bool) -> Option<egui::Id> {
    (pass != Pass::Real).then(|| {
        let rect = Rect::from_min_size(ui.max_rect().right_bottom() - vec2(16.0, 16.0), vec2(12.0, 12.0));
        let anchor = ui.interact(rect, egui::Id::unique("shell-test-focus-anchor"), Sense::click());
        if std::mem::take(arm) {
            anchor.request_focus();
        }
        anchor.id
    })
}

fn pointer<S>(h: &mut Harness<'_, S>, at: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click_at<S>(h: &mut Harness<'_, S>, at: Pos2) {
    pointer(h, at, true);
    pointer(h, at, false);
    h.run_steps(1);
}

fn double_click_at<S>(h: &mut Harness<'_, S>, at: Pos2) {
    for _ in 0..2 {
        h.event(Event::PointerMoved(at));
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(1);
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn shaped_text(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                shaped_text(shape, out);
            }
        }
        _ => {}
    }
}

fn painted<S>(h: &Harness<'_, S>) -> Vec<String> {
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        shaped_text(&clipped.shape, &mut out);
    }
    out
}

fn rect_of(rects: &[(String, Rect)], id: &str) -> Rect {
    rects
        .iter()
        .find_map(|(name, rect)| (name == id).then_some(*rect))
        .unwrap_or_else(|| panic!("missing widget {id}; have {:?}", rects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
}

fn hit_of<'a>(hits: &'a [(String, WidgetHit)], id: &str) -> &'a WidgetHit {
    hits.iter()
        .find_map(|(name, hit)| (name == id).then_some(hit))
        .unwrap_or_else(|| panic!("missing hit {id}; have {:?}", hits.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
}

fn click_id<S>(h: &mut Harness<'_, S>, id: &str, rects: impl Fn(&S) -> &[(String, Rect)]) {
    let at = rect_of(rects(h.state()), id).center();
    click_at(h, at);
}

#[derive(Default)]
struct EmptyState {
    pass: Pass,
    intents: Vec<EmptyIntent>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
    focus_before: Option<egui::Id>,
    focus_after: Option<egui::Id>,
    arm_focus: bool,
}

fn empty_harness() -> Harness<'static, EmptyState> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(900.0, 560.0)).build_ui_state(
        |ui, state: &mut EmptyState| {
            let _ = registry::take_registries(ui.ctx());
            let snapshot = EmptySnapshot::new(true, Some(Hint::desktop(Some("Ctrl+I".into()))), false);
            let pass = state.pass;
            let mut intent = None;
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                let _anchor = anchor_focus(ui, pass, &mut state.arm_focus);
                state.focus_before = ui.ctx().memory(|memory| memory.focused());
                intent = run_view(ui, pass, |ui| empty_view::show(ui, ui.max_rect(), &snapshot, &English));
                state.focus_after = ui.ctx().memory(|memory| memory.focused());
            });
            state.intents.extend(intent);
            (state.rects, state.hits) = registry::take_registries(ui.ctx());
        },
        EmptyState::default(),
    )
}

#[test]
fn empty_library_buttons_are_keyboard_accessible_and_measurement_passes_are_pure() {
    let mut h = empty_harness();
    h.run_steps(3);
    assert!(h.state().rects.iter().any(|(id, _)| id == "button:emptyImportPhotos"));
    assert!(h.state().rects.iter().any(|(id, _)| id == "button:emptyImportLightroom"));

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.state_mut().intents.clear();
        h.state_mut().arm_focus = true;
        h.run_steps(2);
        assert!(h.state().intents.is_empty(), "{pass:?} activated empty-library controls");
        assert!(h.state().rects.is_empty(), "{pass:?} registered live controls");
        assert!(h.state().hits.is_empty(), "{pass:?} registered live hits");
        assert_eq!(h.state().focus_before, h.state().focus_after, "{pass:?} moved keyboard focus");
        assert!(h.state().focus_after.is_some());
    }

    h.state_mut().pass = Pass::Real;
    h.state_mut().intents.clear();
    h.run_steps(2);
    h.get_by_label("Import Photos…").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Import Photos…").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().intents, [EmptyIntent::Run(ActionKind::ImportPhotos)]);

    click_id(&mut h, "button:emptyImportLightroom", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&EmptyIntent::Run(ActionKind::ImportLightroom)));
}

#[derive(Default)]
struct ChipsState {
    pass: Pass,
    intents: Vec<ChipIntent>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
    focus_before: Option<egui::Id>,
    focus_after: Option<egui::Id>,
    arm_focus: bool,
}

fn chips_harness() -> Harness<'static, ChipsState> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(380.0, 120.0)).build_ui_state(
        |ui, state: &mut ChipsState| {
            let _ = registry::take_registries(ui.ctx());
            let snapshot = ChipsSnapshot {
                library: 7,
                chips: vec![
                    Chip { id: 0, label: "Rating 4★".into(), clear_patch: FilterPatch::text("") },
                    Chip { id: 1, label: "Camera: Alpha".into(), clear_patch: FilterPatch::text("") },
                    Chip { id: 2, label: "Lens: Beta".into(), clear_patch: FilterPatch::text("") },
                    Chip { id: 3, label: "Keyword: Gamma".into(), clear_patch: FilterPatch::text("") },
                ],
            };
            let pass = state.pass;
            let mut intent = None;
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                let _anchor = anchor_focus(ui, pass, &mut state.arm_focus);
                state.focus_before = ui.ctx().memory(|memory| memory.focused());
                intent = run_view(ui, pass, |ui| chips_view::show(ui, &snapshot, &English));
                state.focus_after = ui.ctx().memory(|memory| memory.focused());
            });
            state.intents.extend(intent);
            (state.rects, state.hits) = registry::take_registries(ui.ctx());
        },
        ChipsState::default(),
    )
}

#[test]
fn chips_fold_remove_and_clear_through_real_controls_without_measurement_side_effects() {
    let mut h = chips_harness();
    h.run_steps(3);
    assert!(h.state().rects.iter().any(|(id, _)| id == "chip:0"));
    assert!(h.state().rects.iter().any(|(id, _)| id == "button:chipsMore"));
    assert!(h.state().rects.iter().any(|(id, _)| id == "button:chipsClearAll"));
    assert!(!h.state().rects.iter().any(|(id, _)| id == "chip:1"), "the narrow strip folds later chips");
    h.get_by_label("+3 more");
    h.get_by_label("Clear all");

    click_id(&mut h, "chip:0", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&ChipIntent::Remove { library: 7, id: 0 }));

    click_id(&mut h, "button:chipsMore", |state| &state.rects);
    h.run_steps(2);
    h.get_by_label("Camera: Alpha  ×").click();
    h.run_steps(2);
    assert_eq!(h.state().intents.last(), Some(&ChipIntent::Remove { library: 7, id: 1 }));

    click_id(&mut h, "button:chipsClearAll", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&ChipIntent::ClearAll { library: 7 }));

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.state_mut().intents.clear();
        h.state_mut().arm_focus = true;
        h.run_steps(2);
        assert!(h.state().intents.is_empty(), "{pass:?} emitted a chip intent");
        assert!(h.state().rects.is_empty(), "{pass:?} registered live chip controls");
        assert!(h.state().hits.is_empty(), "{pass:?} registered live chip hits");
        assert_eq!(h.state().focus_before, h.state().focus_after, "{pass:?} moved keyboard focus");
    }
    assert_eq!(chips_view::count_text(0, Some(14), true, &English), "0 of 14 photos");
}

fn filter_snapshot(presentation: Presentation) -> FilterSnapshot {
    FilterSnapshot {
        library: 11,
        rating: 3,
        rating_op: RatingOp::AtLeast,
        flags: vec![Flag::Pick],
        labels: vec![ColorLabel::Red],
        unlabeled: false,
        kind: None,
        merged: None,
        edited: None,
        virtual_copy: None,
        camera: None,
        lens: None,
        keyword: None,
        cameras: vec!["Alpha".into(), "Beta".into()],
        lenses: vec!["Prime".into()],
        keywords: vec!["Travel".into()],
        presets: vec!["Daylight".into()],
        filtering: true,
        label_names: vec!["Red".into(), "Yellow".into(), "Green".into(), "Blue".into(), "Purple".into()],
        presentation,
    }
}

struct FilterState {
    snapshot: FilterSnapshot,
    pass: Pass,
    intents: Vec<FilterIntent>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
    focus_before: Option<egui::Id>,
    focus_after: Option<egui::Id>,
    arm_focus: bool,
}

fn filter_harness(width: f32, presentation: Presentation) -> Harness<'static, FilterState> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(width, 160.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut FilterState| {
            let _ = registry::take_registries(ui.ctx());
            let snapshot = state.snapshot.clone();
            let pass = state.pass;
            let mut intents = Vec::new();
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                let _anchor = anchor_focus(ui, pass, &mut state.arm_focus);
                state.focus_before = ui.ctx().memory(|memory| memory.focused());
                intents.extend(run_view(ui, pass, |ui| filter_view::show(ui, &snapshot, &English)));
                state.focus_after = ui.ctx().memory(|memory| memory.focused());
            });
            for intent in intents {
                if let FilterIntent::Filter(patch) = &intent {
                    for (field, value) in patch.entries() {
                        match (field, value) {
                            (FilterField::Rating, FilterValue::Count(rating)) => state.snapshot.rating = *rating,
                            (FilterField::Kind, FilterValue::Kind(kind)) => state.snapshot.kind = Some(*kind),
                            _ => {}
                        }
                    }
                }
                state.intents.push(intent);
            }
            (state.rects, state.hits) = registry::take_registries(ui.ctx());
        },
        FilterState {
            snapshot: filter_snapshot(presentation),
            pass: Pass::Real,
            intents: Vec::new(),
            rects: Vec::new(),
            hits: Vec::new(),
            focus_before: None,
            focus_after: None,
            arm_focus: false,
        },
    )
}

#[test]
fn classic_filterbar_toggles_menus_and_actions_emit_typed_intents() {
    let mut h = filter_harness(1150.0, Presentation::Classic);
    h.run_steps(3);
    let bar = rect_of(&h.state().rects, "filterbar");
    assert!(bar.height() > filter_view::HEIGHT, "a classic bar below WIDE takes two rows");
    h.set_size(vec2(1280.0, 160.0));
    h.run_steps(2);
    assert!((rect_of(&h.state().rects, "filterbar").height() - filter_view::HEIGHT).abs() < 0.1);
    h.set_size(vec2(1600.0, 160.0));
    h.run_steps(2);

    click_id(&mut h, "filter:pick", |state| &state.rects);
    assert!(matches!(
        h.state().intents.last(),
        Some(FilterIntent::Filter(patch))
            if patch.entries().contains(&(FilterField::Flag, FilterValue::Null))
                && patch.entries().contains(&(FilterField::Flags, FilterValue::Flags(vec![])))
    ));

    click_id(&mut h, "filter:star4", |state| &state.rects);
    assert!(matches!(
        h.state().intents.last(),
        Some(FilterIntent::Filter(patch)) if patch.entries() == [(FilterField::Rating, FilterValue::Count(4))]
    ));

    click_id(&mut h, "dropdown:filter-kind", |state| &state.rects);
    h.run_steps(2);
    h.get_by_label("Raw").click();
    h.run_steps(2);
    assert!(matches!(
        h.state().intents.last(),
        Some(FilterIntent::Filter(patch))
            if patch.entries().contains(&(FilterField::Kind, FilterValue::Kind(MediaKind::Raw)))
                && patch.entries().contains(&(FilterField::Merged, FilterValue::Null))
    ));

    click_id(&mut h, "dropdown:filter-edited", |state| &state.rects);
    h.run_steps(2);
    h.get_by_label("Edited").click();
    h.run_steps(2);
    assert!(matches!(
        h.state().intents.last(),
        Some(FilterIntent::Filter(patch)) if patch.entries() == [(FilterField::Edited, FilterValue::Bool(true))]
    ));

    click_id(&mut h, "dropdown:filter-camera", |state| &state.rects);
    h.run_steps(2);
    h.get_by_label("Alpha").click();
    h.run_steps(2);
    assert!(matches!(
        h.state().intents.last(),
        Some(FilterIntent::Filter(patch)) if patch.entries() == [(FilterField::Camera, FilterValue::Text("Alpha".into()))]
    ));

    click_id(&mut h, "button:filterSave", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&FilterIntent::SaveSmartAlbum));
    click_id(&mut h, "button:filterClear", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&FilterIntent::Clear));

    click_id(&mut h, "button:filterPresets", |state| &state.rects);
    h.run_steps(2);
    h.get_by_label("Daylight").click();
    h.run_steps(2);
    assert_eq!(h.state().intents.last(), Some(&FilterIntent::ApplyPreset("Daylight".into())));
}

#[test]
fn workspace_filterbar_folds_rows_roves_rating_focus_and_stays_pure_in_measurement_passes() {
    let mut h = filter_harness(720.0, Presentation::Workspace(Some(Page::Properties)));
    h.run_steps(3);
    assert!(rect_of(&h.state().rects, "filterbar").height() > filter_view::HEIGHT);
    h.set_size(vec2(780.0, 160.0));
    h.run_steps(2);
    assert!((rect_of(&h.state().rects, "filterbar").height() - filter_view::HEIGHT).abs() < 0.1);

    h.get_by_label("3 ★").focus();
    h.run_steps(2);
    assert!(h.get_by_label("3 ★").is_focused());
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    assert!(matches!(
        h.state().intents.last(),
        Some(FilterIntent::Filter(patch)) if patch.entries() == [(FilterField::Rating, FilterValue::Count(4))]
    ));
    assert!(h.get_by_label("4 ★").is_focused(), "the roving stop follows the rating");

    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(!h.get_by_label("4 ★").is_focused(), "the five stars share one Tab stop");

    h.get_by_label("Picked").focus();
    h.run_steps(2);
    h.get_by_label("Picked").click();
    h.run_steps(2);
    assert_eq!(h.state().intents.last(), Some(&FilterIntent::Filter(FilterPatch::flags(&[]))));

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.state_mut().intents.clear();
        h.state_mut().arm_focus = true;
        h.run_steps(2);
        assert!(h.state().intents.is_empty(), "{pass:?} emitted a filter intent");
        assert!(h.state().rects.is_empty(), "{pass:?} registered live filter controls");
        assert!(h.state().hits.is_empty(), "{pass:?} registered live filter hits");
        assert_eq!(h.state().focus_before, h.state().focus_after, "{pass:?} moved keyboard focus");
        assert!(h.state().focus_after.is_some());
    }

    let metadata = filter_harness(900.0, Presentation::Workspace(Some(Page::Metadata)));
    let mut metadata = metadata;
    metadata.run_steps(3);
    assert!(metadata.query_by_label("Picked").is_none(), "metadata page hides property toggles");
    assert!(metadata.state().rects.iter().any(|(id, _)| id == "dropdown:filter-camera"));
    assert!(metadata.state().rects.iter().any(|(id, _)| id == "button:filterSave"));
}

struct NoticeState {
    pass: Pass,
    activate: Option<usize>,
    drawn: bool,
    layer: Option<egui::LayerId>,
    button_ids: Vec<(String, egui::Id)>,
    events: Vec<Event>,
    action: Option<PromptAction>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
    focus_before: Option<egui::Id>,
    focus_after: Option<egui::Id>,
    arm_focus: bool,
}

impl Default for NoticeState {
    fn default() -> Self {
        Self {
            pass: Pass::Real,
            activate: None,
            drawn: false,
            layer: None,
            button_ids: Vec::new(),
            events: Vec::new(),
            action: None,
            rects: Vec::new(),
            hits: Vec::new(),
            focus_before: None,
            focus_after: None,
            arm_focus: false,
        }
    }
}

fn notice_harness_in<T: Text + 'static>(model: PromptModel, text: T, pass: Pass) -> Harness<'static, NoticeState> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(900.0, 700.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        move |ui, state: &mut NoticeState| {
            let _ = registry::take_registries(ui.ctx());
            let pass = state.pass;
            let _anchor = anchor_focus(ui, pass, &mut state.arm_focus);
            state.focus_before = ui.ctx().memory(|memory| memory.focused());
            let action = {
                let render = notices_view::PromptRender {
                    activate: &mut state.activate,
                    drawn: &mut state.drawn,
                    layer: &mut state.layer,
                    button_ids: &mut state.button_ids,
                    events: &mut state.events,
                };
                run_view(ui, pass, |ui| notices_view::prompt(ui, &model, render, &text, 0))
            };
            state.focus_after = ui.ctx().memory(|memory| memory.focused());
            if action.is_some() {
                state.action = action;
            }
            (state.rects, state.hits) = registry::take_registries(ui.ctx());
        },
        NoticeState { pass, ..Default::default() },
    )
}

fn notice_harness<T: Text + 'static>(model: PromptModel, text: T) -> Harness<'static, NoticeState> {
    notice_harness_in(model, text, Pass::Real)
}

struct Translated;

impl Text for Translated {
    fn label<'a>(&'a self, key: &'a str) -> &'a str {
        match key {
            "OK" => "Acknowledge",
            "Cancel" => "Abort",
            _ => key,
        }
    }
}

#[test]
fn notices_prompt_is_measurement_pure_and_honours_keyboard_pointer_and_host_activation() {
    let mut h = notice_harness_in(PromptModel::unsaved("could not write"), English, Pass::Sizing);
    h.state_mut().arm_focus = true;
    h.state_mut().activate = Some(1);
    h.state_mut().events.push(Event::Text("x".into()));
    h.run_steps(2);
    assert!(!h.state().drawn, "sizing must not mark the prompt drawn");
    assert!(h.state().layer.is_none());
    assert!(h.state().button_ids.is_empty());
    assert_eq!(h.state().events.len(), 1, "sizing must not take the prompt events");
    assert_eq!(h.state().activate, Some(1), "sizing must not consume a pending activation");
    assert!(h.state().action.is_none());
    assert!(h.state().rects.is_empty() && h.state().hits.is_empty());
    assert_eq!(h.state().focus_before, h.state().focus_after);
    assert!(h.state().focus_after.is_some());

    h.state_mut().pass = Pass::Measure;
    h.state_mut().arm_focus = true;
    h.run_steps(2);
    assert!(!h.state().drawn, "measurement must not mark the prompt drawn");
    assert!(h.state().button_ids.is_empty());
    assert_eq!(h.state().events.len(), 1);
    assert_eq!(h.state().activate, Some(1));
    assert!(h.state().action.is_none());
    assert!(h.state().rects.is_empty() && h.state().hits.is_empty());
    assert_eq!(h.state().focus_before, h.state().focus_after);

    h.state_mut().pass = Pass::Real;
    h.run_steps(4);
    assert_eq!(h.state().action, Some(PromptAction::QuitAnyway), "an external activation is returned once");
    assert!(h.state().drawn);
    assert!(h.state().layer.is_some());
    assert!(h.state().button_ids.iter().any(|(name, _)| name == "button:quitAnyway"));

    let mut keyboard = notice_harness(PromptModel::unsaved("could not write"), Translated);
    keyboard.run_steps(4);
    keyboard.get_by_label("Abort");
    assert!(keyboard.get_by_label("Abort").is_focused(), "the safe choice takes initial focus");
    keyboard.key_press(Key::Enter);
    keyboard.run_steps(2);
    assert_eq!(keyboard.state().action, Some(PromptAction::Cancel));

    let mut pointer = notice_harness(PromptModel::notice("Settings file problem", "broken"), Translated);
    pointer.run_steps(4);
    pointer.get_by_label("Acknowledge").click();
    pointer.run_steps(2);
    assert_eq!(pointer.state().action, Some(PromptAction::Dismiss));

    let mut quit = notice_harness(PromptModel::tasks("Exporting"), English);
    quit.run_steps(4);
    click_id(&mut quit, "button:quitAnyway", |state| &state.rects);
    assert_eq!(quit.state().action, Some(PromptAction::QuitAnyway));
}

#[test]
fn notice_text_helpers_use_injected_translation_and_keep_the_gpu_policy() {
    assert_eq!(notices_view::tasks_message(1, "Exporting", &English), "1 task is still running: Exporting. Quitting stops it.");
    assert_eq!(
        notices_view::tasks_message(2, "Exporting, Importing", &English),
        "2 tasks are still running: Exporting, Importing. Quitting stops them."
    );
    assert_eq!(notices_view::unsaved_message(1, "denied", &English), "1 change couldn't be written to disk: denied\nIf you quit now, it is lost.");
    assert_eq!(
        notices_view::unsaved_message(2, "denied", &English),
        "2 changes couldn't be written to disk: denied\nIf you quit now, they are lost."
    );
    let disk = notices_view::disk_space_notice(&Space { available: 1 << 30, total: 500 << 30, cache: 1 << 20 }, &English);
    assert!(disk.contains("1.0 GB free of 500 GB") && disk.contains("1 MB"), "{disk}");
    let gpu = notices_view::gpu_notice(Some("no GPU adapter among Vulkan"), true, &English).expect("a missing adapter is reported");
    assert!(gpu.starts_with("No graphics processor found"));
    assert_eq!(gpu.contains("nix develop"), cfg!(target_os = "linux"));
    assert_eq!(notices_view::gpu_notice(Some("no GPU adapter among Vulkan"), false, &English), None);
    assert_eq!(notices_view::gpu_notice(Some("software adapter skipped"), true, &English), None);
}

struct ProblemState {
    snapshot: WindowSnapshot,
    pass: Pass,
    intents: Vec<ProblemIntent>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
    focus_before: Option<egui::Id>,
    focus_after: Option<egui::Id>,
    arm_focus: bool,
}

fn problem_harness_in(snapshot: WindowSnapshot, pass: Pass) -> Harness<'static, ProblemState> {
    let state = ProblemState {
        snapshot,
        pass,
        intents: Vec::new(),
        rects: Vec::new(),
        hits: Vec::new(),
        focus_before: None,
        focus_after: None,
        arm_focus: false,
    };
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(900.0, 720.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut ProblemState| {
            let _ = registry::take_registries(ui.ctx());
            let pass = state.pass;
            let snapshot = state.snapshot.clone();
            let mut intent = None;
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                let _anchor = anchor_focus(ui, pass, &mut state.arm_focus);
                state.focus_before = ui.ctx().memory(|memory| memory.focused());
                intent = run_view(ui, pass, |ui| problem_view::show(ui, &snapshot, &English, 0));
                state.focus_after = ui.ctx().memory(|memory| memory.focused());
            });
            state.intents.extend(intent);
            (state.rects, state.hits) = registry::take_registries(ui.ctx());
        },
        state,
    )
}

fn problem_harness(snapshot: WindowSnapshot) -> Harness<'static, ProblemState> {
    problem_harness_in(snapshot, Pass::Real)
}

fn error_window() -> WindowSnapshot {
    WindowSnapshot::Error(ErrorSnapshot { path: "/photos/missing".into(), error: "permission denied".into(), can_retry: true, can_pick: true })
}

fn chooser_window(over: Option<u64>) -> WindowSnapshot {
    WindowSnapshot::Chooser(ChooserSnapshot {
        rows: vec![
            RowSnapshot {
                index: 0,
                path: "/photos/a".into(),
                name: "Library A".into(),
                parent: "/photos".into(),
                last_opened: Some("2026-10-20".into()),
                status: Availability::Available,
                open_now: false,
            },
            RowSnapshot {
                index: 1,
                path: "/photos/b".into(),
                name: "Library B".into(),
                parent: "/photos".into(),
                last_opened: None,
                status: Availability::Missing("gone".into()),
                open_now: false,
            },
            RowSnapshot {
                index: 2,
                path: "/photos/c".into(),
                name: "Library C".into(),
                parent: "/photos".into(),
                last_opened: None,
                status: Availability::Checking { slow: true },
                open_now: true,
            },
            RowSnapshot {
                index: 3,
                path: "/photos/d".into(),
                name: "Library D".into(),
                parent: "/photos".into(),
                last_opened: None,
                status: Availability::Checking { slow: false },
                open_now: false,
            },
        ],
        selected: Some(0),
        error: "last open failed".into(),
        can_pick: true,
        over,
    })
}

#[test]
fn library_problem_window_measurement_passes_are_pure() {
    let mut h = problem_harness_in(error_window(), Pass::Sizing);
    h.state_mut().arm_focus = true;
    h.run_steps(2);
    assert!(h.state().intents.is_empty());
    assert!(h.state().rects.is_empty() && h.state().hits.is_empty());
    assert_eq!(h.state().focus_before, h.state().focus_after);
    assert!(h.state().focus_after.is_some());
    let height_key = egui::Id::unique(ERROR_WINDOW_ID).with("body-height");
    assert!(h.ctx.data(|data| data.get_temp::<f32>(height_key)).is_none(), "sizing must not record dialog height");

    h.state_mut().pass = Pass::Measure;
    h.state_mut().arm_focus = true;
    h.run_steps(2);
    assert!(h.state().intents.is_empty());
    assert!(h.state().rects.is_empty() && h.state().hits.is_empty());
    assert_eq!(h.state().focus_before, h.state().focus_after);
    assert!(h.ctx.data(|data| data.get_temp::<f32>(height_key)).is_none());

    h.state_mut().pass = Pass::Real;
    h.run_steps(4);
    for id in ["button:libraryRetry", "button:libraryChoose", "button:libraryTemporary", "button:libraryQuit"] {
        assert!(h.state().rects.iter().any(|(name, _)| name == id), "missing {id}");
    }
}

#[test]
fn library_problem_error_window_handles_pointer_and_keyboard_intents() {
    let mut h = problem_harness(error_window());
    h.run_steps(4);
    for id in ["button:libraryRetry", "button:libraryChoose", "button:libraryTemporary", "button:libraryQuit"] {
        assert!(h.state().rects.iter().any(|(name, _)| name == id), "missing {id}");
    }
    assert!(painted(&h).iter().any(|text| text.contains("permission denied")));

    click_id(&mut h, "button:libraryRetry", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Retry));
    click_id(&mut h, "button:libraryChoose", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Choose));
    click_id(&mut h, "button:libraryTemporary", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Temporary));
    click_id(&mut h, "button:libraryQuit", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Quit));

    h.get_by_label("Continue Without Saving").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Temporary));
}

#[test]
fn library_chooser_renders_states_and_handles_rows_buttons_and_keyboard() {
    let mut h = problem_harness(chooser_window(None));
    h.run_steps(4);
    for id in [
        "libraryRecent:0",
        "libraryRecent:1",
        "libraryRecent:2",
        "libraryRecent:3",
        "button:libraryOpen",
        "button:libraryOpenAnother",
        "button:libraryNew",
        "button:libraryForget",
        "button:libraryQuit",
    ] {
        assert!(h.state().rects.iter().any(|(name, _)| name == id), "missing {id}");
    }
    let text = painted(&h);
    for expected in
        ["Library A", "Last opened 2026-10-20", "Open now", "Library B", "gone", "Checking…", "Not answering yet: the drive may be asleep or offline"]
    {
        assert!(text.iter().any(|shown| shown == expected), "missing painted text {expected:?}; have {text:?}");
    }

    let row = rect_of(&h.state().rects, "libraryRecent:1").center();
    click_at(&mut h, row);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Select(1)));
    let row = rect_of(&h.state().rects, "libraryRecent:2").center();
    double_click_at(&mut h, row);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Open(2)));

    click_id(&mut h, "button:libraryOpen", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Open(0)));
    click_id(&mut h, "button:libraryOpenAnother", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Choose));
    click_id(&mut h, "button:libraryNew", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::New));
    click_id(&mut h, "button:libraryForget", |state| &state.rects);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Forget(0)));

    h.get_by_label("Open").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Open(0)));

    if let WindowSnapshot::Chooser(chooser) = &mut h.state_mut().snapshot {
        chooser.selected = Some(1);
    }
    h.run_steps(3);
    assert!(!hit_of(&h.state().hits, "button:libraryOpen").enabled, "a missing row cannot be opened");
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Open(0)));

    if let WindowSnapshot::Chooser(chooser) = &mut h.state_mut().snapshot {
        chooser.rows.clear();
        chooser.selected = None;
    }
    h.run_steps(3);
    assert!(h.state().rects.iter().any(|(id, _)| id == "indicator:noRecentLibraries"));
    assert!(!hit_of(&h.state().hits, "button:libraryOpen").enabled);

    let mut escape = problem_harness(chooser_window(Some(7)));
    escape.run_steps(4);
    escape.key_press(Key::Escape);
    escape.run_steps(3);
    assert_eq!(escape.state().intents.last(), Some(&ProblemIntent::Keep));

    let mut quit = problem_harness(chooser_window(None));
    quit.run_steps(4);
    quit.key_press(Key::Escape);
    quit.run_steps(3);
    assert_eq!(quit.state().intents.last(), Some(&ProblemIntent::Quit));
}

#[test]
fn chooser_keys_own_arrows_and_unfocused_enter_but_not_a_focused_button() {
    #[derive(Default)]
    struct KeyState {
        selected: Option<usize>,
        opened: usize,
        clicked: usize,
    }
    let mut h = Harness::builder().with_context_setup(setup).build_ui_state(
        |ui, state: &mut KeyState| {
            let (selected, open) = problem_view::chooser_keys(ui.ctx(), 3, state.selected, Some(7));
            if selected.is_some() {
                state.selected = selected;
            }
            state.opened += usize::from(open);
            state.clicked += usize::from(ui.button("Open").clicked());
        },
        KeyState::default(),
    );
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.state().selected, Some(0));
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.state().selected, Some(1));
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    assert_eq!(h.state().selected, Some(0));
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    assert_eq!(h.state().selected, Some(0), "the selection clamps at the first row");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().opened, 1);
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(h.get_by_label("Open").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!((h.state().opened, h.state().clicked), (1, 1));
}

#[derive(Default)]
struct BannerState {
    visible: bool,
    pass: Pass,
    intents: Vec<ProblemIntent>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
    focus_before: Option<egui::Id>,
    focus_after: Option<egui::Id>,
    arm_focus: bool,
}

fn banner_harness(visible: bool) -> Harness<'static, BannerState> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(900.0, 180.0)).build_ui_state(
        |ui, state: &mut BannerState| {
            let _ = registry::take_registries(ui.ctx());
            let pass = state.pass;
            let snapshot = BannerSnapshot::new(state.visible);
            let _anchor = anchor_focus(ui, pass, &mut state.arm_focus);
            state.focus_before = ui.ctx().memory(|memory| memory.focused());
            let intent = run_view(ui, pass, |ui| problem_view::banner(ui, &snapshot, &English));
            state.focus_after = ui.ctx().memory(|memory| memory.focused());
            state.intents.extend(intent);
            (state.rects, state.hits) = registry::take_registries(ui.ctx());
        },
        BannerState { visible, ..Default::default() },
    )
}

#[test]
fn temporary_session_banner_is_accessible_and_pure_when_measured() {
    let mut h = banner_harness(true);
    h.run_steps(3);
    assert!(h.state().rects.iter().any(|(id, _)| id == "indicator:temporarySession"));
    assert!(h.state().rects.iter().any(|(id, _)| id == "button:libraryReopen"));
    h.get_by_label("Open Library…").click();
    h.run_steps(2);
    assert_eq!(h.state().intents.last(), Some(&ProblemIntent::Reopen));

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.state_mut().intents.clear();
        h.state_mut().arm_focus = true;
        h.run_steps(2);
        assert!(h.state().intents.is_empty(), "{pass:?} activated the banner");
        assert!(h.state().rects.is_empty(), "{pass:?} registered banner controls");
        assert!(h.state().hits.is_empty(), "{pass:?} registered banner hits");
        assert_eq!(h.state().focus_before, h.state().focus_after, "{pass:?} moved keyboard focus");
        assert!(h.state().focus_after.is_some());
    }

    let hidden = banner_harness(false);
    let mut hidden = hidden;
    hidden.run_steps(3);
    assert!(hidden.state().intents.is_empty());
    assert!(hidden.state().rects.is_empty());
}
