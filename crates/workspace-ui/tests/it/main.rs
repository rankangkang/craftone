//! A window-free workspace host. Its only data comes from the public contract.
//! Recording an intent cannot edit a library or start an engine task.
use egui::{FontId, Key, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{FilterKey, QuickFilter, Status};
use lightcraft_workspace_ui::{Labels, Style, quick_filters, status_line};

#[derive(Default)]
struct Host {
    model: Status,
    activity_opens: usize,
    actions: Vec<FilterKey>,
}

fn host(width: f32) -> Harness<'static, Host> {
    let model = Status { selected: 2, visible: 5, dimensions: Some([6000, 4000]), ..Default::default() };
    Harness::builder().with_size(vec2(width, 160.)).build_ui_state(
        |ui, host: &mut Host| {
            let style = Style {
                normal: ui.visuals().text_color(),
                dim: ui.visuals().weak_text_color(),
                accent: ui.visuals().strong_text_color(),
                label: FontId::proportional(11.5),
                small: FontId::proportional(11.),
                key: FontId::proportional(12.),
            };
            let summary = format!("{} selected · {} photos", host.model.selected, host.model.visible);
            let labels = Labels { selection: &summary, activity: "Activity", notice: Some("Ready") };
            egui::Panel::bottom("status").exact_size(25.).show(ui, |ui| {
                let line = status_line(ui, host.model, &style, labels, Some(("Working", "Working")));
                if line.activity.is_some_and(|b| b.clicked()) {
                    host.activity_opens += 1;
                }
                if let Some(notice) = line.notice {
                    assert!(!notice.rect.intersects(line.selection.rect));
                }
            });
            ui.horizontal(|ui| {
                let keys = [
                    (FilterKey { filter: QuickFilter::Picks, selected: false }, "Picks"),
                    (FilterKey { filter: QuickFilter::Unrated, selected: true }, "Unrated"),
                ];
                if let Some(key) = quick_filters(ui, &style, keys, |_, _, _| {}) {
                    host.actions.push(key);
                }
            });
        },
        Host { model, ..Default::default() },
    )
}

#[test]
fn selection_and_activity_follow_the_host_without_moving_keyboard_focus() {
    let mut h = host(1000.);
    h.run_steps(3);
    h.get_by_label("2 selected · 5 photos");
    h.get_by_label("6000 × 4000");
    for _ in 0..6 {
        if h.get_by_label("Activity").is_focused() {
            break;
        }
        h.key_press(Key::Tab);
        h.run_steps(2);
    }
    assert!(h.get_by_label("Activity").is_focused());
    h.state_mut().model.visible = 4;
    h.run_steps(2);
    h.get_by_label("2 selected · 4 photos");
    assert!(h.get_by_label("Activity").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().activity_opens, 1);
    h.state_mut().model.has_tasks = true;
    h.run_steps(3);
    h.get_by_label("Working");
    assert!(h.query_by_label("Activity").is_none());
}

#[test]
fn narrow_status_and_a_filter_click_return_only_the_requested_intent() {
    let mut h = host(420.);
    h.run_steps(3);
    assert!(h.query_by_label("6000 × 4000").is_none());
    h.get_by_label("Unrated").click();
    h.run_steps(3);
    assert_eq!(h.state().actions, [FilterKey { filter: QuickFilter::Unrated, selected: true }]);
    assert_eq!(h.state().activity_opens, 0);
}

#[test]
fn navigator_uses_one_host_texture_and_the_native_view_only_requests_the_visible_region() {
    use lightcraft_workspace_api::{DisplayMode, PhotoRef};
    use lightcraft_workspace_ui::preview;
    let photo = PhotoRef { library: 7, id: 4 };
    let mut h = Harness::builder().with_size(vec2(640., 480.)).with_pixels_per_point(2.).build_ui(move |ui| {
        let mut calls = 0;
        let frame = preview::navigator(ui, photo, |request| {
            calls += 1;
            assert_eq!(request.photo, photo);
            Some((egui::TextureId::User(1), [240, 120]))
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert!((frame.width() / frame.height() - 2.).abs() < 0.001);
        let screen = ui.ctx().content_rect();
        let image = screen.expand(50.);
        let target = preview::precision_target(photo, DisplayMode::P3, ui.ctx(), image, screen).unwrap();
        assert_eq!(target.request.photo, photo);
        assert!(target.request.origin.into_iter().all(|start| start > 0));
        assert!(target.request.extent[0] < target.request.size[0]);
        assert_eq!(target.request.extent[1], (screen.height() * ui.ctx().pixels_per_point()) as usize);
        assert!(preview::precision_target(photo, DisplayMode::Hdr, ui.ctx(), image, egui::Rect::NOTHING).is_none());
    });
    h.run_steps(2);
}

#[test]
fn keyboard_activation_of_a_film_cell_emits_one_scoped_selection() {
    use lightcraft_workspace_api::{Photo, PhotoRef, Request, SelectionMode};
    use lightcraft_workspace_ui::{film, sheet};
    let key = PhotoRef { library: 7, id: 23 };
    let mut h = Harness::builder().with_size(vec2(420., 160.)).build_ui_state(
        move |ui, events: &mut Vec<sheet::Action>| {
            let photo = Photo { key, name: "Frame 23", format: "JPEG", copy: None, active: true, selected: true, marks: Default::default() };
            let r = egui::Rect::from_min_size(ui.min_rect().min, vec2(120., 90.));
            let response = film::target(ui, r, photo, photo.name);
            if let Some(action) = sheet::interaction(ui, &response, key, sheet::Input::Film) {
                events.push(action);
            }
        },
        Vec::new(),
    );
    h.run_steps(2);
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(h.get_by_label("Frame 23").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().as_slice(), [sheet::Action::Select(Request::Select(key, SelectionMode::Replace))]);
}

#[test]
fn virtual_rows_and_a_scrolled_strip_keep_work_local_to_the_window() {
    use lightcraft_workspace_api::Order;
    use lightcraft_workspace_ui::{film, grid};
    let mut h = Harness::builder().with_size(vec2(880., 560.)).build_ui(|ui| {
        let n = 85000;
        let vp = egui::Rect::from_min_size(egui::pos2(42000., 42000.), vec2(800., 480.));
        let order = Order { len: n, library: 1, generation: 1, active: None, position: None, selected: 0, filtered: false };
        let range = film::window(ui, vp, vp, order, false, egui::Vec2::ZERO).range;
        assert!(range.start > 0 && range.end < n && range.len() < n / 100);
        for square in [false, true] {
            let layout = grid::arrange(&vec![1.5; n], &[], 800., 150., square, true);
            let rows = grid::rows_between(&layout.rows, vp.top(), vp.bottom());
            let first = rows.first().unwrap();
            assert!(first.start > 0 && rows.last().unwrap().end < n);
            assert!(rows.len() < layout.rows.len() / 100);
            assert!(grid::vertical_neighbor(&layout, first.start, true).unwrap() >= first.end);
        }
    });
    h.run_steps(1);
}

#[test]
fn a_reused_photo_number_cannot_restore_a_scroll_offset_in_another_library() {
    use lightcraft_workspace_api::PhotoRef;
    use lightcraft_workspace_ui::layout::{Mode, Navigation, Switch};
    let mut nav = Navigation::default();
    let key = PhotoRef { library: 1, id: 3 };
    let plan = Switch::plan(Mode::Library, Mode::Develop, true, true, true, false).unwrap();
    assert!(plan.finish_edit);
    nav.switch(plan, Some(key), Some(150.));
    assert!(nav.restore(Some(PhotoRef { library: 2, ..key }), true).is_none());
    assert!(nav.restore(Some(key), true).is_none());
    assert!(Switch::plan(Mode::Library, Mode::Develop, false, true, false, false).is_none());
}

fn palette(ui: &egui::Ui) -> lightcraft_workspace_ui::Palette {
    let v = ui.visuals();
    let ink = v.text_color();
    let face = v.panel_fill;
    lightcraft_workspace_ui::Palette {
        cell: face,
        cell_selected: v.selection.bg_fill,
        ring_active: ink,
        hover: face,
        canvas: face,
        divider: ink,
        inset: face,
        text_dim: ink,
        skeleton: face,
        text: ink,
        text_label: ink,
        text_disabled: ink,
        button: face,
        chrome: face,
        tool_active: face,
        accent: ink,
        caution: ink,
        star: ink,
        icon: ink,
        pick: ink,
        reject: ink,
        field: face,
        ink,
        bold: egui::FontFamily::Proportional,
    }
}

#[test]
fn title_and_compare_actions_are_navigable_without_a_session() {
    use lightcraft_workspace_api::ReviewAction;
    use lightcraft_workspace_ui::{bar, compare};
    #[derive(Default)]
    struct State {
        titles: Vec<bar::Action>,
        actions: Vec<ReviewAction>,
    }
    for width in [510., 1200.] {
        let mut h = Harness::builder().with_size(vec2(width, 160.)).build_ui_state(
            |ui, state: &mut State| {
                let t = palette(ui);
                egui::Panel::top("title").exact_size(36.).show(ui, |ui| {
                    let model = bar::Title {
                        library: true,
                        has_photo: true,
                        arranging: false,
                        library_label: "Library",
                        develop_label: "Develop",
                        export_label: "Export",
                        panels_label: "Panels",
                        done_label: "Done",
                    };
                    let (_, outputs) = bar::title(ui, &t, model);
                    for (action, shown) in outputs {
                        if shown.response.clicked() {
                            state.titles.push(action);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    let model = compare::Toolbar {
                        labels: ["Selected only", "100%", "Fit", "Link views"],
                        scoped: false,
                        linked: true,
                        fit: true,
                        actual: false,
                        position: None,
                        name: Some("Synthetic"),
                    };
                    for (action, r) in compare::toolbar(ui, &t, model).0 {
                        if r.clicked() {
                            state.actions.push(action);
                        }
                    }
                });
            },
            State::default(),
        );
        h.run_steps(2);
        h.get_by_label("Develop").click();
        h.run_steps(2);
        assert_eq!(h.state().titles, [bar::Action::Develop]);
        for _ in 0..10 {
            if h.get_by_label("Selected only").is_focused() {
                break;
            }
            h.key_press(Key::Tab);
            h.run_steps(2);
        }
        assert!(h.get_by_label("Selected only").is_focused());
        h.key_press(Key::Enter);
        h.run_steps(2);
        assert_eq!(h.state().actions, [ReviewAction::Scope]);
    }
}

#[test]
fn keyboard_nudges_are_single_edits_and_accessibility_reads_are_passive() {
    use lightcraft_workspace_api::edit::{Input, Motion, Parameter};
    use lightcraft_workspace_ui::parameter::{Labels, Style, row};
    for width in [200., 342.] {
        let mut h = Harness::builder().with_size(vec2(width, 96.)).build_ui_state(
            |ui, events: &mut Vec<Input>| {
                let t = palette(ui);
                let style = Style { palette: &t, height: 36., plain: t.chrome, stops: None };
                let model = Parameter { id: "exposure", value: 0., min: -5., max: 5., step: 0.01, position: 0.5, default: 0., enabled: true };
                let labels = Labels {
                    caption: "Exposure",
                    shown: "0",
                    spoken: "Exposure",
                    reset: "Reset",
                    reset_name: "Reset exposure",
                    value_name: "Exposure value",
                    value_hint: "Enter a number",
                };
                let r = row(ui, &style, ui.make_persistent_id(model.id), model, labels);
                assert!(!r.parts().track.intersects(r.parts().value));
                assert!(!r.track.rect.intersects(r.value_response.rect));
                let input = r.input(ui, false);
                if input != Input::default() {
                    events.push(input);
                }
                r.paint(ui, &style, "Exposure", "0", model, lightcraft_workspace_ui::parameter::Readout::Value);
            },
            Vec::new(),
        );
        h.run_steps(3);
        h.get_by_label("Exposure value");
        h.key_press(Key::Tab);
        h.run_steps(2);
        assert!(h.get_by_label("Exposure").is_focused());
        assert!(h.state().is_empty());
        h.key_press(Key::ArrowUp);
        h.run_steps(3);
        assert!(matches!(h.state().as_slice(),[Input{begin:true,end:true,cancel:false,motion:Some(Motion::Nudge(n))}] if *n>0.));
    }
}

#[test]
fn curve_drag_stays_between_neighbours_and_keeps_the_original_for_cancel() {
    use lightcraft_workspace_ui::develop::{Point, with_moved, with_point};
    let original = [Point::new(0., 0.), Point::new(1., 1.)];
    let (i, points) = with_point(&original, 0.5, 0.6).unwrap();
    assert!(with_point(&points, points[i].x, 0.9).is_none());
    let moved = with_moved(&points, i, 2., 0.7).unwrap();
    assert!(moved[i].x > points[i].x && moved[i].x < moved[i + 1].x);
    assert!(with_moved(&original, i + 1, 0.1, 0.1).is_none());
}

#[test]
fn task_summary_and_cancellation_track_the_actual_row() {
    use lightcraft_workspace_api::activity::{Task, Unit};
    use lightcraft_workspace_ui::{activity_summary, cancellation};
    let mut task = Task {
        id: 9,
        label: "Exporting".into(),
        detail: String::new(),
        done: 1,
        total: 4,
        unit: Unit::Count,
        age_ms: 600,
        waiting: true,
        cancelling: false,
        cancellable: true,
    };
    assert!(activity_summary(std::slice::from_ref(&task), 500).is_none());
    task.waiting = false;
    let (label, n) = activity_summary(std::slice::from_ref(&task), 500).unwrap();
    assert_eq!(label, task.label);
    assert_eq!(n, "25%");
    let request = cancellation(&task, 7).unwrap();
    assert_eq!((request.id, request.library), (task.id, 7));
    task.cancelling = true;
    assert!(cancellation(&task, 7).is_none());
}

#[test]
fn switching_precision_modes_invalidates_the_placed_layer() {
    use lightcraft_workspace_api::{DisplayMode, PhotoRef};
    use lightcraft_workspace_ui::preview::Canvas;
    let mut canvas = Canvas { available: true, ..Default::default() };
    canvas.set_mode(DisplayMode::P3, Some(true)).unwrap();
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let area = ui.max_rect();
        canvas.place(PhotoRef { library: 1, id: 1 }, ui.ctx(), area, area);
    });
    output.textures_delta.clear();
    assert!(canvas.target.is_some());
    canvas.set_mode(DisplayMode::Hdr, Some(true)).unwrap();
    assert!(canvas.target.is_none());
    assert_eq!(canvas.presented, DisplayMode::Standard);
    assert_eq!(canvas.requested, DisplayMode::Hdr);
}

#[test]
fn import_grid_moves_real_focus_and_activates_only_the_focused_item() {
    use lightcraft_workspace_ui::files::{Candidate, candidate, grid_keys};
    let mut h = Harness::builder().with_size(vec2(340., 240.)).build_ui_state(
        |ui, events: &mut Vec<usize>| {
            let theme = palette(ui);
            grid_keys(ui, 3, 2);
            let origin = ui.min_rect().min;
            for (index, name) in ["North", "East", "West"].into_iter().enumerate() {
                let rect = egui::Rect::from_min_size(origin + vec2((index % 2) as f32 * 100., (index / 2) as f32 * 110.), vec2(85., 105.));
                let item = Candidate { index, name, label: name, tip: name, badge: None, checked: false, enabled: true, texture: None };
                if candidate(ui, &theme, item, rect, true, false).is_some() {
                    events.push(index);
                }
            }
        },
        Vec::new(),
    );
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(h.get_by_label("North").is_focused());
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    assert!(h.get_by_label("East").is_focused());
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert!(h.get_by_label("West").is_focused());
    assert!(h.state().is_empty());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().as_slice(), [2]);
}

#[test]
fn chooser_owns_arrows_but_a_focused_button_owns_enter() {
    use lightcraft_workspace_ui::lifecycle::chooser_keys;
    #[derive(Default)]
    struct State {
        current: Option<usize>,
        opened: usize,
        clicked: usize,
    }
    let mut h = Harness::builder().build_ui_state(
        |ui, state: &mut State| {
            let (selected, open) = chooser_keys(ui.ctx(), 2, state.current);
            state.current = selected.or(state.current);
            state.opened += usize::from(open);
            state.clicked += usize::from(ui.button("Choose").clicked());
        },
        State::default(),
    );
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.state().current, Some(0));
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.state().current, Some(1));
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().opened, 1);
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(h.get_by_label("Choose").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!((h.state().opened, h.state().clicked), (1, 1));
}

#[test]
fn face_selection_uses_the_region_not_just_the_photo_and_ignores_an_old_anchor() {
    use lightcraft_workspace_api::people::{Bounds, Unnamed, UnnamedFace};
    use lightcraft_workspace_ui::people::toggle;
    let faces = (0..4).map(|index| UnnamedFace { photo: 17, index, view: Bounds { x0: 0., y0: 0., x1: 1., y1: 1. }, suggestion: None }).collect();
    let list = Unnamed { faces, ..Default::default() };
    let mut anchor = Some(99);
    let mut selected = Default::default();
    toggle(&list, 3, true, &mut anchor, &mut selected);
    toggle(&list, 1, true, &mut anchor, &mut selected);
    toggle(&list, 2, false, &mut anchor, &mut selected);
    assert_eq!(selected, std::collections::HashSet::from([(17, 1), (17, 3)]));
}

#[test]
fn independent_sdk_text_commits_and_escape_restore_the_draft_with_one_hit_owner() {
    use lightcraft_workspace_ui::{
        registry,
        text_field::{self, Ending, Options, TextField},
    };
    #[derive(Default)]
    struct Draft {
        value: String,
        focused: bool,
        endings: Vec<Ending>,
    }
    let mut h = Harness::builder()
        .with_context_setup(|ctx| {
            lightcraft_workspace_ui::install(ctx, craft::host::target::ShellInfo::default(), false).unwrap();
        })
        .with_size(vec2(420., 220.))
        .build_ui_state(
            |ui, d: &mut Draft| {
                let shown = TextField::singleline("draft", &mut d.value)
                    .label("Template name")
                    .hint("Template name")
                    .select_on_focus(true)
                    .width(220.)
                    .show(ui, Options::default());
                d.focused = text_field::focused(ui.ctx(), "draft");
                if let Some(ending) = shown.ending {
                    d.endings.push(ending);
                }
                let (rects, hits) = registry::take_registries(ui.ctx());
                assert!(rects.iter().any(|(name, _)| name == "draft"));
                assert_eq!(hits.iter().filter(|(name, _)| name == "draft").count(), 1);
                let _ = ui.button("Apply");
            },
            Draft { value: "Original".into(), ..Default::default() },
        );
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(h.state().focused);
    h.event(egui::Event::Text("Replaced".into()));
    h.run_steps(2);
    assert_eq!(h.state().value, "Replaced");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().value, "Original");
    assert_eq!(h.state().endings, vec![Ending::Escape]);
    h.key_press(Key::Tab);
    h.run_steps(2);
    h.event(egui::Event::Text("Confirmed".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().value, "Confirmed");
    assert_eq!(h.state().endings, vec![Ending::Escape, Ending::Return]);
    assert!(!h.state().focused);
}

mod import_forms;

mod print_map;

mod map_view;
mod menubar;

mod retouch;

mod saved_views;

mod shell;

mod sidebar;

mod numbers;

mod sections;

mod curve;

mod denoise;
mod detail;

mod optics;

mod aidefringe;

mod lens_blur;

mod mask_effects;
mod masking;

mod presets_keyword;

mod mixer;

mod grading;

mod edit;

mod aux_panels;
mod dialogs;
mod monitors;
mod panels;
mod settings;
