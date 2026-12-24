//! Lens Blur controls run on display data and emit typed actions only on real activation.
use super::import_forms::setup;
use egui::{Event, Key, Modifiers, PointerButton, Rect, accesskit::Role, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::{Parameter, Ramp, Scalar},
    lens_blur::{Action, Brush, FocusMask, FocusShape, LensBlur, Tool, Waiting},
};
use lightcraft_workspace_ui::{labels::Labels, lens_blur, registry};

const PHOTO: PhotoRef = PhotoRef { library: 9, id: 42 };

fn scalar(id: &'static str, value: f64, min: f64, max: f64, default: f64, enabled: bool) -> Scalar {
    Scalar {
        parameter: Parameter { id, value, default, min, max, step: 1., position: ((value - min) / (max - min)).clamp(0., 1.), enabled },
        label: "Synthetic control",
        id: None,
        spoken: None,
        shown: format!("{value:.0}"),
        ramp: Ramp::Plain,
    }
}

fn brush(enabled: bool) -> Brush {
    Brush {
        amount: scalar("ui.lensBlurBrushAmount", 100., 1., 100., 100., enabled),
        size: scalar("ui.brushSize", 16., 1., 100., 1., enabled),
        feather: scalar("ui.brushFeather", 50., 0., 100., 0., enabled),
        flow: scalar("ui.brushFlow", 60., 1., 100., 1., enabled),
        auto_mask: false,
    }
}

fn model(enabled: bool) -> LensBlur {
    LensBlur {
        photo: PHOTO,
        enabled,
        amount: scalar("lensBlur.amount", 25., 0., 100., 0., enabled),
        boost: scalar("lensBlur.boost", 0., 0., 100., 0., enabled),
        transition: scalar("lensBlur.transition", 50., 0., 100., 50., enabled),
        focus_mask: None,
        masks: Vec::new(),
        has_mask: false,
        shape: FocusShape::Auto,
        centered: true,
        waiting: Waiting::None,
        painted: false,
        brush: brush(enabled),
        tool: None,
    }
}

fn pointer<S>(h: &Harness<'_, S>, at: egui::Pos2, pressed: bool) {
    if pressed {
        h.event(Event::PointerMoved(at));
    }
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
}

fn click_at<S>(h: &mut Harness<'_, S>, at: egui::Pos2) {
    h.event(Event::PointerMoved(at));
    h.run_steps(1);
    pointer(h, at, true);
    h.run_steps(1);
    pointer(h, at, false);
    h.run_steps(3);
}

fn assert_only_clears_tool(actions: &[Action], photo: PhotoRef) {
    assert!(!actions.is_empty(), "expected tool recovery");
    assert!(actions.iter().all(|action| *action == Action::SetTool { photo, tool: None }), "unexpected actions: {actions:?}");
}

#[test]
fn apply_is_photo_scoped_keyboard_reachable_and_pure_when_measured() {
    struct State {
        model: LensBlur,
        enabled: Vec<bool>,
        ids: Vec<String>,
        rect: Option<Rect>,
        measure: bool,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(420., 160.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            let ctx = ui.ctx().clone();
            let mut draw = |ui: &mut egui::Ui| {
                if let Some(enabled) = lens_blur::apply(ui, s.model.photo, s.model.enabled, &text) {
                    s.enabled.push(enabled);
                }
            };
            if s.measure {
                craft::ui::runtime::measure::run(&ctx, || draw(ui));
            } else {
                draw(ui);
            }
            let (rects, _) = registry::take_registries(ui.ctx());
            s.rect = rects.iter().find(|(id, _)| id == "check:lensBlur.enabled").map(|(_, rect)| *rect);
            s.ids = rects.into_iter().map(|(id, _)| id).collect();
        },
        State { model: model(false), enabled: Vec::new(), ids: Vec::new(), rect: None, measure: false },
    );
    h.run_steps(3);
    assert!(h.state().ids.iter().any(|id| id == "check:lensBlur.enabled"));
    h.get_by_label("Apply").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Apply").is_focused());
    h.key_press(Key::Space);
    h.run_steps(2);
    assert_eq!(h.state().enabled, [true]);
    h.state_mut().enabled.clear();
    h.state_mut().model.enabled = true;
    h.run_steps(3);
    h.get_by_label("Apply").click();
    h.run_steps(2);
    assert_eq!(h.state().enabled, [false]);
    h.state_mut().enabled.clear();

    let at = h.state().rect.expect("apply rect").center();
    pointer(&h, at, true);
    h.run_steps(2);
    h.state_mut().model.photo = PhotoRef { library: 9, id: 43 };
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert!(h.state().enabled.is_empty(), "a held release from the previous photo must not apply to the new one");

    h.state_mut().measure = true;
    h.run_steps(2);
    assert!(h.state().ids.is_empty());
    assert!(h.state().enabled.is_empty());
}

#[test]
fn focus_menu_uses_mask_ids_and_subject_and_drops_a_stale_row_press() {
    struct State {
        model: LensBlur,
        actions: Vec<Action>,
        rects: Vec<(String, Rect)>,
    }
    let mut m = model(true);
    m.masks = vec![FocusMask { id: 17, name: "Same name".into() }, FocusMask { id: 93, name: "Same name".into() }];
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(420., 360.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            s.actions.extend(lens_blur::focus_menu(ui, &s.model, &text));
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        State { model: m, actions: Vec::new(), rects: Vec::new() },
    );
    h.run_steps(3);
    let rect = |h: &Harness<'_, State>, id: &str| h.state().rects.iter().find(|(name, _)| name == id).unwrap().1;

    let at = rect(&h, "dropdown:lensBlurFocus").center();
    click_at(&mut h, at);
    assert_ne!(rect(&h, "lensBlurFocus:mask:17").center(), rect(&h, "lensBlurFocus:mask:93").center());
    let at = rect(&h, "lensBlurFocus:mask:93").center();
    pointer(&h, at, true);
    h.run_steps(2);
    h.state_mut().model.photo = PhotoRef { library: 9, id: 43 };
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert!(h.state().actions.is_empty(), "a stale row release must not pick a mask: {:?}", h.state().actions);

    h.state_mut().model.photo = PHOTO;
    h.run_steps(3);
    if h.query_by_role_and_label(Role::ListBoxOption, "Same name").is_none() {
        let at = rect(&h, "dropdown:lensBlurFocus").center();
        click_at(&mut h, at);
    }
    let at = rect(&h, "lensBlurFocus:mask:17").center();
    pointer(&h, at, true);
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert_eq!(h.state().actions, [Action::SelectFocus { photo: PHOTO, mask: Some(17) }]);
    h.state_mut().actions.clear();

    h.state_mut().model.focus_mask = Some(17);
    h.state_mut().model.masks[0].name = "Renamed".into();
    h.run_steps(3);
    let at = rect(&h, "dropdown:lensBlurFocus").center();
    click_at(&mut h, at);
    let at = rect(&h, "lensBlurFocus:subject").center();
    pointer(&h, at, true);
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert_eq!(h.state().actions, [Action::SelectFocus { photo: PHOTO, mask: None }]);
}

#[test]
fn focus_menu_reorders_and_renames_without_losing_row_identity() {
    struct State {
        model: LensBlur,
        actions: Vec<Action>,
        ids: Vec<(String, egui::Id)>,
        rects: Vec<(String, Rect)>,
    }
    let mut m = model(true);
    m.masks = vec![FocusMask { id: 17, name: "Same name".into() }, FocusMask { id: 93, name: "Same name".into() }];
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(420., 360.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            s.actions.extend(lens_blur::focus_menu(ui, &s.model, &text));
            let (rects, hits) = registry::take_registries(ui.ctx());
            s.rects = rects;
            s.ids = hits.into_iter().map(|(name, hit)| (name, hit.id)).collect();
        },
        State { model: m, actions: Vec::new(), ids: Vec::new(), rects: Vec::new() },
    );
    h.run_steps(3);
    let rect = |h: &Harness<'_, State>, id: &str| h.state().rects.iter().find(|(name, _)| name == id).unwrap().1;
    let at = rect(&h, "dropdown:lensBlurFocus").center();
    click_at(&mut h, at);
    let id_of = |h: &Harness<'_, State>, name: &str| h.state().ids.iter().find(|(id, _)| id == name).unwrap().1;
    let first = id_of(&h, "lensBlurFocus:mask:17");
    let second = id_of(&h, "lensBlurFocus:mask:93");
    assert_ne!(first, second);
    h.key_press(Key::Escape);
    h.run_steps(3);

    h.state_mut().model.masks = vec![FocusMask { id: 93, name: "Renamed mask".into() }, FocusMask { id: 17, name: "Same name".into() }];
    h.run_steps(3);
    let at = rect(&h, "dropdown:lensBlurFocus").center();
    click_at(&mut h, at);
    assert_eq!(id_of(&h, "lensBlurFocus:mask:17"), first);
    assert_eq!(id_of(&h, "lensBlurFocus:mask:93"), second);
    h.get_by_label("Renamed mask").click();
    h.run_steps(3);
    assert_eq!(h.state().actions.last(), Some(&Action::SelectFocus { photo: PHOTO, mask: Some(93) }));
}

#[test]
fn focus_controls_respect_blur_state_masks_and_tool_recovery_only_on_real_passes() {
    struct State {
        model: LensBlur,
        actions: Vec<Action>,
        ids: Vec<String>,
        rect: Option<Rect>,
        measure: bool,
    }
    let mut m = model(false);
    m.tool = Some(Tool::Shape);
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(420., 420.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            let ctx = ui.ctx().clone();
            let mut draw = |ui: &mut egui::Ui| s.actions.extend(lens_blur::focus_controls(ui, &s.model, &text));
            if s.measure {
                craft::ui::runtime::measure::run(&ctx, || draw(ui));
            } else {
                draw(ui);
            }
            let (rects, _) = registry::take_registries(ui.ctx());
            s.rect = rects.iter().find(|(id, _)| id == "button:lensBlurFindSubject").map(|(_, rect)| *rect);
            s.ids = rects.into_iter().map(|(id, _)| id).collect();
        },
        State { model: m, actions: Vec::new(), ids: Vec::new(), rect: None, measure: false },
    );
    h.run_steps(3);
    assert_only_clears_tool(&h.state().actions, PHOTO);
    h.state_mut().actions.clear();
    h.state_mut().model.tool = None;
    h.run_steps(2);
    assert!(h.state().ids.iter().any(|id| id == "dropdown:lensBlurFocus"));
    assert!(h.state().ids.iter().any(|id| id == "lensBlurShape:auto"));
    assert!(h.state().ids.iter().any(|id| id == "lensBlurShape:round"));
    assert!(h.state().ids.iter().any(|id| id == "lensBlurShape:wide"));
    assert!(h.state().ids.iter().any(|id| id == "lensBlurShape:tall"));
    assert!(h.state().ids.iter().any(|id| id == "button:lensBlurFindSubject"));
    assert!(!h.state().ids.iter().any(|id| id == "button:lensBlurEditShape"), "Auto has no fixed shape to move");

    // Disabled shape buttons do nothing.
    h.get_by_role_and_label(Role::Button, "Round").click();
    h.run_steps(2);
    assert!(h.state().actions.is_empty());
    h.state_mut().model.enabled = true;
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Round").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::SetShape { photo: PHOTO, shape: FocusShape::Round }]);
    h.state_mut().actions.clear();

    h.state_mut().model.shape = FocusShape::Wide;
    h.state_mut().model.centered = false;
    h.run_steps(3);
    assert!(h.state().ids.iter().any(|id| id == "button:lensBlurEditShape"));
    h.get_by_label("Move & Resize").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::SetTool { photo: PHOTO, tool: Some(Tool::Shape) }]);
    h.state_mut().actions.clear();

    // A focus mask hides the shape row and Move & Resize; recovery defers to a real pass.
    h.state_mut().model.enabled = false;
    h.state_mut().model.has_mask = true;
    h.state_mut().model.tool = Some(Tool::Shape);
    h.state_mut().model.shape = FocusShape::Auto;
    h.run_steps(3);
    assert_only_clears_tool(&h.state().actions, PHOTO);
    h.state_mut().actions.clear();
    h.state_mut().model.tool = Some(Tool::Shape);
    h.state_mut().measure = true;
    h.run_steps(2);
    assert!(h.state().actions.is_empty(), "measurement defers tool recovery");
    assert!(h.state().ids.is_empty());
    h.state_mut().measure = false;
    h.state_mut().model.tool = Some(Tool::Shape);
    h.run_steps(3);
    assert_only_clears_tool(&h.state().actions, PHOTO);
    h.state_mut().actions.clear();
    h.state_mut().model.tool = None;
    h.state_mut().model.enabled = true;
    h.run_steps(3);
    assert!(!h.state().ids.iter().any(|id| id.starts_with("lensBlurShape:")));
    assert!(!h.state().ids.iter().any(|id| id == "button:lensBlurEditShape"));

    // Find Subject and the waiting notes.
    h.state_mut().model.waiting = Waiting::Finding;
    h.get_by_label("Find Subject").click();
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|action| matches!(action, Action::FindSubject { photo } if *photo == PHOTO)));
    h.get_by_label("Finding the subject… The first time on a photo takes a while.");
    h.state_mut().model.waiting = Waiting::NotSelected;
    h.run_steps(3);
    h.get_by_label("The subject wasn't selected. Try Find Subject again, or click it in Masking (M).");
    h.state_mut().actions.clear();
    let at = h.state().rect.expect("find subject rect").center();
    pointer(&h, at, true);
    h.run_steps(2);
    h.state_mut().model.photo = PhotoRef { library: 9, id: 43 };
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert!(h.state().actions.is_empty(), "a held Find Subject press must not follow onto another photo");
    h.state_mut().model.photo = PHOTO;
    h.run_steps(3);

    // Measurement publishes no ids and no tool recovery.
    h.state_mut().actions.clear();
    h.state_mut().model.enabled = false;
    h.state_mut().model.tool = Some(Tool::Shape);
    h.state_mut().model.has_mask = true;
    h.state_mut().measure = true;
    h.run_steps(2);
    assert!(h.state().ids.is_empty());
    assert!(h.state().actions.is_empty());
}

#[test]
fn brush_controls_emit_tool_reset_and_auto_mask_actions_with_photo_scope() {
    struct State {
        model: LensBlur,
        actions: Vec<Action>,
        ids: Vec<String>,
        rect: Option<Rect>,
        measure: bool,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(420., 260.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            let ctx = ui.ctx().clone();
            let mut draw = |ui: &mut egui::Ui| s.actions.extend(lens_blur::brush(ui, &s.model, &text));
            if s.measure {
                craft::ui::runtime::measure::run(&ctx, || draw(ui));
            } else {
                draw(ui);
            }
            let (rects, _) = registry::take_registries(ui.ctx());
            s.rect = rects.iter().find(|(id, _)| id == "button:lensBlurFocus").map(|(_, rect)| *rect);
            s.ids = rects.into_iter().map(|(id, _)| id).collect();
        },
        State { model: model(true), actions: Vec::new(), ids: Vec::new(), rect: None, measure: false },
    );
    h.run_steps(3);
    for id in ["button:lensBlurFocus", "button:lensBlurBlur", "button:lensBlurBrushReset"] {
        assert!(h.state().ids.iter().any(|name| name == id), "missing {id}: {:?}", h.state().ids);
    }
    h.get_by_label("Focus").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::SetTool { photo: PHOTO, tool: Some(Tool::FocusBrush) }]);
    h.state_mut().actions.clear();
    let at = h.state().rect.expect("focus brush rect").center();
    pointer(&h, at, true);
    h.run_steps(2);
    h.state_mut().model.photo = PhotoRef { library: 9, id: 43 };
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert!(h.state().actions.is_empty(), "a held brush press must not follow onto another photo");
    h.state_mut().model.photo = PHOTO;
    h.run_steps(3);
    h.state_mut().model.tool = Some(Tool::FocusBrush);
    h.run_steps(3);
    h.get_by_label("Focus").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::SetTool { photo: PHOTO, tool: None }]);
    h.state_mut().actions.clear();

    h.get_by_label("Blur").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::SetTool { photo: PHOTO, tool: Some(Tool::BlurBrush) }]);
    h.state_mut().actions.clear();

    h.get_by_label("Reset").click();
    h.run_steps(2);
    assert!(h.state().actions.is_empty(), "nothing painted, nothing to reset");
    h.state_mut().model.painted = true;
    h.run_steps(3);
    h.get_by_label("Reset").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::ResetBrush { photo: PHOTO }]);
    h.state_mut().actions.clear();

    h.get_by_label("Auto Mask").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::SetAutoMask { photo: PHOTO, on: true }]);
    h.state_mut().actions.clear();

    // Turning the blur off puts an active brush down only on a real pass.
    h.state_mut().model.enabled = false;
    h.state_mut().model.tool = Some(Tool::BlurBrush);
    h.state_mut().measure = true;
    h.run_steps(2);
    assert!(h.state().ids.is_empty());
    assert!(h.state().actions.is_empty());
    h.state_mut().measure = false;
    h.run_steps(3);
    assert_only_clears_tool(&h.state().actions, PHOTO);
    h.state_mut().actions.clear();
}
