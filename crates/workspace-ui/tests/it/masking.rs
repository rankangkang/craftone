//! Independent Masking parameter views: display models in, typed actions and no engine.
use super::import_forms::setup;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2, accesskit::Role, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::Input,
    masking::{
        AdjustmentAction, AdjustmentField, AdjustmentScalar, Adjustments, AiStatus, Brush, BrushAction, BrushField, BrushOwner, Combine, Component,
        ComponentAction, ComponentField, ComponentRow, ComponentShape, CreateAction, CreateKind, CreationModel, DescribeDraft, DownloadStatus,
        EditEvent, EditTarget, GradientKind, GradientPlacement, HighlightReview, HighlightTarget, LocalField, MaskKind, MaskLayer, MaskOp, MaskStack,
        MaskTitle, OVERLAY_COLORS, Overlay, OverlayAction, OverlayMode, PeoplePicker, PersonPart, RangeEvent, RangeUi, StackAction, Surface,
    },
};
use lightcraft_workspace_ui::{
    labels::Labels,
    masking as view,
    registry::{self, WidgetHit},
};

const PHOTO: PhotoRef = PhotoRef { library: 9, id: 42 };
const OTHER: PhotoRef = PhotoRef { library: 9, id: 43 };
const MASK: u32 = 5;
const OTHER_MASK: u32 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Real,
    Sizing,
    Measure,
}

trait Recorded {
    fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>);
    fn rects(&self) -> &[(String, Rect)];
    fn hits(&self) -> &[(String, WidgetHit)];
    fn rect(&self, name: &str) -> Rect {
        self.rects()
            .iter()
            .find(|(id, _)| id == name)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("missing rect {name}; have {:?}", self.rects().iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>()))
    }
    fn has(&self, name: &str) -> bool {
        self.rects().iter().any(|(id, _)| id == name)
    }
    fn hit(&self, name: &str) -> WidgetHit {
        self.hits()
            .iter()
            .find(|(id, _)| id == name)
            .map(|(_, hit)| *hit)
            .unwrap_or_else(|| panic!("missing hit {name}; have {:?}", self.hits().iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>()))
    }
}

struct View<M, A, X = ()> {
    model: M,
    extra: X,
    pass: Pass,
    disabled: bool,
    actions: Vec<A>,
    focus: Vec<egui::Id>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl<M, A, X> View<M, A, X> {
    fn new(model: M, extra: X) -> Self {
        Self { model, extra, pass: Pass::Real, disabled: false, actions: Vec::new(), focus: Vec::new(), rects: Vec::new(), hits: Vec::new() }
    }
    fn take(&mut self) -> Vec<A> {
        std::mem::take(&mut self.actions)
    }
}

impl<M, A, X> Recorded for View<M, A, X> {
    fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
        self.rects = rects;
        self.hits = hits;
    }
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
    fn hits(&self) -> &[(String, WidgetHit)] {
        &self.hits
    }
}

fn harness<S: Recorded + 'static>(size: Vec2, state: S, mut draw: impl FnMut(&mut egui::Ui, &mut S) + 'static) -> Harness<'static, S> {
    Harness::builder().with_context_setup(setup).with_size(size).with_step_dt(1.0 / 60.0).build_ui_state(
        move |ui, s: &mut S| {
            let _ = registry::take_registries(ui.ctx());
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| draw(ui, s));
            let (rects, hits) = registry::take_registries(ui.ctx());
            s.record(rects, hits);
        },
        state,
    )
}

fn run_pass(ui: &mut egui::Ui, pass: Pass, disabled: bool, draw: impl FnOnce(&mut egui::Ui)) {
    match pass {
        Pass::Real => {
            if disabled {
                ui.add_enabled_ui(false, draw);
            } else {
                draw(ui);
            }
        }
        Pass::Sizing => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            if disabled {
                child.add_enabled_ui(false, draw);
            } else {
                draw(&mut child);
            }
        }
        Pass::Measure => {
            let ctx = ui.ctx().clone();
            craft::ui::runtime::measure::run(&ctx, || {
                if disabled {
                    ui.add_enabled_ui(false, draw);
                } else {
                    draw(ui);
                }
            });
        }
    }
}

fn button<S: Recorded>(h: &mut Harness<'_, S>, at: Pos2, down: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: down, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click_at<S: Recorded>(h: &mut Harness<'_, S>, at: Pos2) {
    button(h, at, true);
    button(h, at, false);
    h.run_steps(1);
}

fn click<S: Recorded>(h: &mut Harness<'_, S>, name: &str) {
    let at = h.state().rect(name).center();
    click_at(h, at);
}

fn tab_to<S: Recorded>(h: &mut Harness<'_, S>, name: &str) {
    let id = h.state().hit(name).id;
    h.event(Event::PointerGone);
    for _ in 0..80 {
        if h.ctx.memory(|memory| memory.has_focus(id)) {
            return;
        }
        h.key_press(Key::Tab);
        h.run_steps(2);
    }
    panic!("natural Tab did not reach {name}; wanted {id:?}, have {:?}", h.ctx.memory(|memory| memory.focused()));
}

fn replace_text<S: Recorded>(h: &mut Harness<'_, S>, field: &str, text: &str) {
    click(h, field);
    h.run_steps(3);
    h.event(Event::ModifiersChanged(Modifiers { ctrl: true, command: true, ..Default::default() }));
    h.key_press(Key::A);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);
    h.event(Event::Text(text.to_owned()));
    h.run_steps(2);
}

fn overwrite_text<S: Recorded>(h: &mut Harness<'_, S>, field: &str, text: &str) {
    click(h, field);
    h.run_steps(3);
    h.key_press_modifiers(Modifiers { ctrl: true, command: true, ..Default::default() }, Key::A);
    h.run_steps(2);
    h.event(Event::Text(text.to_owned()));
    h.run_steps(2);
}

fn adjustments(photo: PhotoRef, mask: u32) -> Adjustments {
    let mut model = Adjustments::empty(photo);
    model.revision = 7;
    model.header.mask = Some(MaskTitle { id: mask, name: format!("Mask {mask}"), invert: false });
    model.lens_blur.enabled = true;
    model
}

fn set_adjustment(model: &mut Adjustments, field: AdjustmentField, value: f64) {
    match field {
        AdjustmentField::Local(_) => {
            if let Some(row) = model.locals.iter_mut().find(|row| row.field == field) {
                *row = AdjustmentScalar::new(field, value);
            }
        }
        AdjustmentField::Amount => model.amount = AdjustmentScalar::new(field, value),
        AdjustmentField::Refine => model.refine = AdjustmentScalar::new(field, value),
        AdjustmentField::Feather => model.feather = AdjustmentScalar::new(field, value),
        AdjustmentField::Edge => model.edge = AdjustmentScalar::new(field, value),
        AdjustmentField::LensBlur(_) => {
            if let Some(row) = model.lens_blur.rows.iter_mut().find(|row| row.field == field) {
                *row = AdjustmentScalar::new(field, value);
            }
        }
    }
}

fn overlay() -> Overlay {
    Overlay {
        photo: PHOTO,
        revision: 4,
        shown: true,
        active_shown: true,
        mode: OverlayMode::Color,
        color: OVERLAY_COLORS[0],
        opacity: 50.0,
        pins: false,
        overlay_all: false,
    }
}

fn brush(owner: BrushOwner) -> Brush {
    Brush {
        owner,
        revision: 3,
        size: 25.0,
        feather: 40.0,
        flow: 60.0,
        density: 80.0,
        auto_mask: false,
        pressure: true,
        erase: false,
        workspace: true,
    }
}

#[test]
fn local_scalar_keeps_ids_keyboard_typed_edit_and_measurement_purity() {
    let mut model = adjustments(PHOTO, MASK);
    set_adjustment(&mut model, AdjustmentField::Local(LocalField::Exposure), 0.25);
    let mut h = harness(vec2(460., 160.), View::<_, AdjustmentAction>::new(model, ()), |ui, s| {
        let pass = s.pass;
        let mut emitted = view::Emitted::default();
        run_pass(ui, pass, s.disabled, |ui| {
            emitted = view::local_scalar(ui, &s.model, AdjustmentField::Local(LocalField::Exposure), &Labels::default());
        });
        s.actions.extend(emitted.actions);
        s.focus.extend(emitted.focus);
    });
    h.run_steps(3);
    for id in ["slider:exposure", "slider:maskLocal:exposure", "sliderValue:exposure", "sliderField:exposure", "sliderRow:maskLocal:exposure"] {
        assert!(h.state().has(id), "missing classic local locator {id}");
    }
    assert!(h.state().actions.is_empty(), "a passive pass emits no edit");

    tab_to(&mut h, "slider:exposure");
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    let actions = h.state_mut().take();
    assert_eq!(
        actions,
        [AdjustmentAction::Edit(lightcraft_workspace_api::masking::AdjustmentEdit {
            photo: PHOTO,
            mask: MASK,
            target: EditTarget::Adjustment(AdjustmentField::Local(LocalField::Exposure)),
            control: "mask-local:exposure".into(),
            event: EditEvent::Commit { value: 0.29 },
            live: false,
            interaction: None,
        })],
        "a keyboard nudge commits one model step for the owning mask"
    );
    assert!(!h.state().focus.is_empty(), "the focused classic row publishes its root for the host's focus registration");
    h.state_mut().focus.clear();

    replace_text(&mut h, "sliderValue:exposure", "1.25");
    h.key_press(Key::Enter);
    h.run_steps(2);
    let actions = h.state_mut().take();
    assert!(
        matches!(
            actions.as_slice(),
            [AdjustmentAction::Edit(edit)]
                if edit.photo == PHOTO
                    && edit.mask == MASK
                    && edit.target == EditTarget::Adjustment(AdjustmentField::Local(LocalField::Exposure))
                    && edit.event == EditEvent::Commit { value: 1.25 }
                    && !edit.live
        ),
        "typed input commits the exact value to the same mask: {actions:?}"
    );

    let track = h.state().rect("slider:exposure");
    let start = egui::pos2(egui::lerp(track.x_range(), 0.45), track.center().y);
    button(&mut h, start, true);
    h.event(Event::PointerMoved(egui::pos2(egui::lerp(track.x_range(), 0.62), track.center().y)));
    h.run_steps(2);
    let release = egui::pos2(egui::lerp(track.x_range(), 0.62), track.center().y);
    button(&mut h, release, false);
    h.run_steps(2);
    let actions = h.state_mut().take();
    assert!(
        actions.iter().any(|a| matches!(a, AdjustmentAction::Edit(e) if matches!(e.event, EditEvent::Begin { label: "Exposure" }) && e.mask == MASK)),
        "a held drag begins an interaction on the owning mask: {actions:?}"
    );
    assert!(
        actions.iter().any(|a| matches!(a, AdjustmentAction::Edit(e) if matches!(e.event, EditEvent::Live { .. }) && e.live)),
        "a held drag publishes live values: {actions:?}"
    );
    assert!(
        actions.iter().any(|a| matches!(a, AdjustmentAction::Edit(e) if matches!(e.event, EditEvent::End) && e.live)),
        "releasing the drag ends its interaction: {actions:?}"
    );
    assert!(actions.iter().all(|a| matches!(a, AdjustmentAction::Edit(e) if e.photo == PHOTO && e.mask == MASK)));

    // Measurement and sizing passes publish no targets, keep the row's height, and never act on input.
    assert!(h.state().has("sliderRow:maskLocal:exposure"));
    let at = rect_center(h.state(), "slider:exposure");
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.state_mut().actions.clear();
        h.state_mut().focus.clear();
        h.run_steps(2);
        assert!(h.state().rects.is_empty(), "{pass:?} publishes no automation target");
        assert!(h.state().hits.is_empty());
        assert!(h.state().actions.is_empty() && h.state().focus.is_empty());
        click_at(&mut h, at);
        h.key_press(Key::ArrowUp);
        h.run_steps(2);
        assert!(h.state().actions.is_empty(), "{pass:?} input never edits");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state().actions.is_empty(), "speculative input is not replayed on the next real pass");
    assert!(h.state().has("slider:exposure"));

    h.state_mut().disabled = true;
    h.run_steps(2);
    click_at(&mut h, at);
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    assert!(h.state().actions.is_empty(), "a disabled row emits no edit");
    h.state_mut().disabled = false;
    h.run_steps(2);
    assert!(h.state().actions.is_empty());
}

fn rect_center<S: Recorded>(state: &S, name: &str) -> Pos2 {
    state
        .rects()
        .iter()
        .find(|(id, _)| id == name)
        .map(|(_, rect)| rect.center())
        .unwrap_or_else(|| panic!("missing rect {name}; have {:?}", state.rects().iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>()))
}

#[test]
fn workbench_header_sections_and_lens_blur_use_the_owner_and_keep_measurement_pure() {
    use std::cell::Cell;
    use std::rc::Rc;

    let mut model = adjustments(PHOTO, MASK);
    set_adjustment(&mut model, AdjustmentField::Local(LocalField::Exposure), 0.1);
    set_adjustment(&mut model, AdjustmentField::Local(LocalField::Tint), 12.0);
    let light_draws = Rc::new(Cell::new(0usize));
    let light_seen = light_draws.clone();
    let mut h = harness(vec2(460., 1600.), View::<_, AdjustmentAction>::new(model, ()), move |ui, s| {
        let pass = s.pass;
        let labels = Labels::default();
        let mut emitted = view::Emitted::default();
        run_pass(ui, pass, s.disabled, |ui| {
            let header = view::workbench_header(ui, &s.model.header, &labels);
            emitted.actions.extend(header.actions);
            let mut nudge = |_ui: &mut egui::Ui, _control: &str, _enabled: bool, _input: &mut Input| {};
            let options = lightcraft_workspace_ui::text_field::Options::default();
            let amount = view::workbench_amount(ui, &s.model, &labels, options, &mut nudge);
            emitted.actions.extend(amount.actions);
            let mut light = |_ui: &mut egui::Ui| light_seen.set(light_seen.get() + 1);
            let sections = view::workbench_sections(ui, &s.model, &labels, options, true, &mut nudge, &mut light);
            emitted.actions.extend(sections.actions);
            let refine = view::workbench_refine(ui, &s.model, &labels);
            emitted.actions.extend(refine.actions);
            let lens = view::lens_blur_block(ui, &s.model, true, true, &labels);
            emitted.actions.extend(lens.actions);
        });
        s.actions.extend(emitted.actions);
        s.focus.extend(emitted.focus);
    });
    h.run_steps(3);
    assert!(light_draws.get() >= 3, "the host's mask curve and zones draw once per frame inside the Light section: {}", light_draws.get());
    for id in [
        "button:maskInvert",
        "icon:maskDelete",
        "section:mask-Light",
        "section:mask-Color",
        "section:mask-Effects",
        "section:mask-Detail",
        "slider:exposure",
        "slider:amount",
        "slider:refine",
        "section:maskLensBlur",
        "sectionEye:maskLensBlur",
        "button:maskLensBlurSide-inside",
        "button:maskLensBlurSide-outside",
        "slider:lens_blur",
        "slider:lens_blur_boost",
        "slider:lens_blur_transition",
    ] {
        assert!(h.state().has(id), "missing workbench locator {id}");
    }

    click(&mut h, "button:maskInvert");
    assert_eq!(h.state_mut().take(), [AdjustmentAction::InvertMask { photo: PHOTO, mask: MASK }]);
    click(&mut h, "icon:maskDelete");
    assert_eq!(h.state_mut().take(), [AdjustmentAction::DeleteMask { photo: PHOTO, mask: MASK }]);

    click(&mut h, "section:mask-Color");
    assert!(!h.state().has("slider:tint"), "a closed section hides its rows");
    assert!(h.state().has("slider:exposure"), "other sections stay open");
    click(&mut h, "section:mask-Color");
    assert!(h.state().has("slider:tint"));

    click(&mut h, "section:maskLensBlur");
    assert_eq!(h.state_mut().take(), [AdjustmentAction::ToggleLensBlurFolded { photo: PHOTO, mask: MASK }]);
    click(&mut h, "sectionEye:maskLensBlur");
    assert_eq!(h.state_mut().take(), [AdjustmentAction::SetLensBlurEnabled { photo: PHOTO, mask: MASK, on: false }]);
    click(&mut h, "button:maskLensBlurSide-outside");
    assert_eq!(h.state_mut().take(), [AdjustmentAction::SetLensBlurOutside { photo: PHOTO, mask: MASK, outside: true }]);

    tab_to(&mut h, "slider:exposure");
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    let actions = h.state_mut().take();
    assert!(
        matches!(actions.as_slice(), [AdjustmentAction::Edit(e)]
            if e.photo == PHOTO && e.mask == MASK
                && e.target == EditTarget::Adjustment(AdjustmentField::Local(LocalField::Exposure))
                && e.control == "exposure"
                && matches!(e.event, EditEvent::Commit { value } if value > 0.1)),
        "a grouped section row keeps its exact id and emits one typed commit: {actions:?}"
    );

    // Measurement and sizing passes publish no targets and never invoke a host callback.
    let drawn = light_draws.get();
    let at = rect_center(h.state(), "button:maskInvert");
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty(), "{pass:?} publishes no locator");
        assert!(h.state().actions.is_empty());
        click_at(&mut h, at);
        assert!(h.state().actions.is_empty(), "{pass:?} cannot activate the header or sections");
    }
    assert!(light_draws.get() > drawn, "the host's mask curve and zones still draw while measuring");
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state().actions.is_empty());

    // An empty header disables the grouped preview: no mask buttons and no enabled rows.
    let empty = Adjustments::empty(PHOTO);
    let mut h = harness(vec2(460., 1200.), View::<_, AdjustmentAction>::new(empty, ()), |ui, s| {
        let labels = Labels::default();
        let mut emitted = view::Emitted::default();
        let header = view::workbench_header(ui, &s.model.header, &labels);
        assert!(header.empty, "the header tells the host no mask is selected");
        emitted.actions.extend(header.actions);
        let mut nudge = |_ui: &mut egui::Ui, _control: &str, _enabled: bool, _input: &mut Input| {};
        let options = lightcraft_workspace_ui::text_field::Options::default();
        // Empty previews are drawn disabled, as the host does, so no interaction reaches the model.
        ui.add_enabled_ui(false, |ui| {
            let mut light = |_ui: &mut egui::Ui| {};
            let shown = view::workbench_sections(ui, &s.model, &labels, options, true, &mut nudge, &mut light);
            emitted.actions.extend(shown.actions);
        });
        s.actions.extend(emitted.actions);
    });
    h.run_steps(2);
    assert!(!h.state().has("button:maskInvert") && !h.state().has("icon:maskDelete"));
    if let Some(at) = h.state().rects().iter().find(|(id, _)| id == "slider:exposure").map(|(_, rect)| rect.center()) {
        click_at(&mut h, at);
    }
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    assert!(h.state().actions.is_empty(), "an empty preview emits nothing");
}

#[test]
fn overlay_classic_and_compact_controls_map_to_photo_scoped_actions() {
    let mut h = harness(vec2(460., 560.), View::<_, OverlayAction>::new(overlay(), ()), |ui, s| {
        let pass = s.pass;
        let mut emitted = view::Emitted::default();
        run_pass(ui, pass, s.disabled, |ui| {
            let mut pins = |ui: &mut egui::Ui| {
                ui.label("Tool overlay options");
            };
            emitted = view::classic(ui, &s.model, &Labels::default(), &mut pins);
        });
        s.actions.extend(emitted.actions);
        s.focus.extend(emitted.focus);
    });
    h.run_steps(3);
    for id in [
        "check:maskOverlay",
        "dropdown:maskOverlayMode",
        "sliderLabel:ui.maskOverlayOpacity",
        "slider:ui.maskOverlayOpacity",
        "sliderValue:ui.maskOverlayOpacity",
        "sliderField:ui.maskOverlayOpacity",
        "sliderRow:ui.maskOverlayOpacity",
        "check:maskPins",
    ] {
        assert!(h.state().has(id), "missing classic overlay locator {id}");
    }
    for color in OVERLAY_COLORS {
        let id = format!("maskOverlayColor:{:02x}{:02x}{:02x}", color[0], color[1], color[2]);
        assert!(h.state().has(&id), "missing preset swatch {id}");
    }

    click(&mut h, "check:maskOverlay");
    assert_eq!(h.state_mut().take(), [OverlayAction::SetShown { photo: PHOTO, show: false }]);
    let green = OVERLAY_COLORS[1];
    click(&mut h, &format!("maskOverlayColor:{:02x}{:02x}{:02x}", green[0], green[1], green[2]));
    assert_eq!(h.state_mut().take(), [OverlayAction::SetColor { photo: PHOTO, color: green }]);
    click(&mut h, "check:maskPins");
    assert_eq!(h.state_mut().take(), [OverlayAction::SetPins { photo: PHOTO, show: true }]);

    click(&mut h, "dropdown:maskOverlayMode");
    h.run_steps(3);
    let option = h.get_by_role_and_label(Role::ListBoxOption, "White on Black");
    option.click();
    h.run_steps(3);
    assert_eq!(h.state_mut().take(), [OverlayAction::SetMode { photo: PHOTO, mode: OverlayMode::WhiteOnBlack }]);

    replace_text(&mut h, "sliderField:ui.maskOverlayOpacity", "74");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state_mut().take(), [OverlayAction::SetOpacity { photo: PHOTO, value: 74.0 }]);

    // Opacity follows the mode and the overlay preference; non-colored modes hide the swatches.
    let opacity_at = h.state().rect("slider:ui.maskOverlayOpacity").center();
    h.state_mut().model.shown = false;
    h.run_steps(2);
    click_at(&mut h, opacity_at);
    assert!(h.state_mut().take().is_empty(), "a hidden overlay cannot edit opacity");
    h.state_mut().model.shown = true;
    h.state_mut().model.mode = OverlayMode::WhiteOnBlack;
    h.run_steps(2);
    for color in OVERLAY_COLORS {
        assert!(!h.state().has(&format!("maskOverlayColor:{:02x}{:02x}{:02x}", color[0], color[1], color[2])));
    }
    click_at(&mut h, opacity_at);
    assert!(h.state_mut().take().is_empty(), "a non-colored overlay cannot edit opacity");

    // Measurement passes preserve the row height, publish no target and ignore old coordinates.
    h.state_mut().model.mode = OverlayMode::Color;
    h.run_steps(2);
    let pins_at = h.state().rect("check:maskPins").center();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no overlay locator");
        click_at(&mut h, pins_at);
        assert!(h.state_mut().take().is_empty(), "{pass:?} cannot toggle a preference");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty());

    // Compact workbench strip: the checkbox, swatch chip, "all" toggle, pins and settings popup.
    let mut h = harness(vec2(460., 90.), View::<_, OverlayAction, bool>::new(overlay(), true), |ui, s| {
        let pass = s.pass;
        let mut emitted = view::Emitted::default();
        run_pass(ui, pass, s.disabled, |ui| {
            let mut pins = |ui: &mut egui::Ui| {
                ui.label("Tool overlay options");
            };
            emitted = view::compact(ui, &s.model, s.extra, &Labels::default(), &mut pins);
        });
        s.actions.extend(emitted.actions);
    });
    h.run_steps(3);
    for id in ["icon:maskOverlay", "button:maskOverlayColor", "icon:overlaySettings", "icon:maskOverlayAll", "check:maskPins"] {
        assert!(h.state().has(id), "missing compact overlay locator {id}");
    }
    click(&mut h, "icon:maskOverlay");
    assert_eq!(h.state_mut().take(), [OverlayAction::SetShown { photo: PHOTO, show: false }]);
    click(&mut h, "icon:maskOverlayAll");
    assert_eq!(h.state_mut().take(), [OverlayAction::ToggleAll { photo: PHOTO }]);
    click(&mut h, "check:maskPins");
    assert_eq!(h.state_mut().take(), [OverlayAction::SetPins { photo: PHOTO, show: true }]);

    click(&mut h, "icon:overlaySettings");
    h.run_steps(3);
    assert!(h.state().has("dropdown:maskOverlayMode"), "the settings popup carries the full options");
    assert!(h.state().has("slider:ui.maskOverlayOpacity"));
    let first = OVERLAY_COLORS[0];
    assert!(h.state().has(&format!("maskOverlayColor:{:02x}{:02x}{:02x}", first[0], first[1], first[2])), "the popup draws the preset swatches");
    click(&mut h, "check:maskOverlay");
    assert_eq!(h.state_mut().take(), [OverlayAction::SetShown { photo: PHOTO, show: false }]);

    // A press held across a photo change cannot activate the replacement photo's overlay controls.
    let mut h = harness(vec2(460., 90.), View::<_, OverlayAction, bool>::new(overlay(), true), |ui, s| {
        let mut pins = |_ui: &mut egui::Ui| {};
        let shown = view::compact(ui, &s.model, true, &Labels::default(), &mut pins);
        s.actions.extend(shown.actions);
    });
    h.run_steps(2);
    let before_id = h.state().hit("icon:maskOverlay").id;
    let at = h.state().rect("icon:maskOverlay").center();
    button(&mut h, at, true);
    h.state_mut().model.photo = OTHER;
    h.run_steps(2);
    assert_ne!(h.state().hit("icon:maskOverlay").id, before_id, "the compact bar identity follows its photo");
    button(&mut h, at, false);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "a held press from another photo must not toggle this overlay");
}

#[test]
fn brush_settings_keep_units_ids_keyboard_typed_edit_and_owner_isolation() {
    let owner = BrushOwner { photo: PHOTO, mask: MASK };
    let mut h = harness(vec2(460., 520.), View::<_, BrushAction, bool>::new(brush(owner), true), |ui, s| {
        let pass = s.pass;
        s.model.workspace = s.extra;
        let mut emitted = view::Emitted::default();
        run_pass(ui, pass, s.disabled, |ui| emitted = view::settings(ui, &s.model, &Labels::default()));
        s.actions.extend(emitted.actions);
        s.focus.extend(emitted.focus);
    });
    h.run_steps(3);
    for id in [
        "button:brushAdd",
        "button:brushErase",
        "check:brushAutoMask",
        "check:brushPressure",
        "slider:ui.brushSize",
        "sliderValue:ui.brushSize",
        "sliderField:ui.brushSize",
        "sliderLabel:ui.brushSize",
        "slider:ui.brushFeather",
        "slider:ui.brushFlow",
        "slider:ui.brushDensity",
    ] {
        assert!(h.state().has(id), "missing brush locator {id}");
    }
    click(&mut h, "check:brushAutoMask");
    assert_eq!(h.state_mut().take(), [BrushAction::SetAutoMask { owner, on: true }]);
    click(&mut h, "check:brushPressure");
    assert_eq!(h.state_mut().take(), [BrushAction::SetPressure { owner, on: false }]);
    click(&mut h, "button:brushErase");
    assert_eq!(h.state_mut().take(), [BrushAction::SetMode { owner, erase: true }]);

    tab_to(&mut h, "slider:ui.brushSize");
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    let actions = h.state_mut().take();
    assert!(
        matches!(actions.as_slice(), [BrushAction::SetField { owner: o, field: BrushField::Size, value }] if *o == owner && *value > 25.0 && *value <= 100.0),
        "a focused slider steps inside the 1..100 panel units: {actions:?}"
    );

    replace_text(&mut h, "sliderField:ui.brushFeather", "63%");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state_mut().take(), [BrushAction::SetField { owner, field: BrushField::Feather, value: 63.0 }]);

    // The compact non-workspace face still owns both modes.
    h.state_mut().extra = false;
    h.run_steps(2);
    assert!(h.state().has("button:brushAdd") && h.state().has("button:brushErase"));
    click(&mut h, "button:brushAdd");
    assert!(h.state_mut().take().is_empty(), "Add is already selected");
    click(&mut h, "button:brushErase");
    assert_eq!(h.state_mut().take(), [BrushAction::SetMode { owner, erase: true }]);

    let size_at = h.state().rect("slider:ui.brushSize").center();
    h.state_mut().disabled = true;
    h.run_steps(2);
    click_at(&mut h, size_at);
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "disabled brush controls emit nothing");
    h.state_mut().disabled = false;
    h.run_steps(2);

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no brush locator");
        click_at(&mut h, size_at);
        assert!(h.state_mut().take().is_empty(), "{pass:?} cannot change a brush preference");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty());
}

#[derive(Default)]
struct CreationUi {
    describe: Option<DescribeDraft>,
    selected_gradient: bool,
}

fn classic_creation_harness(model: CreationModel, extra: CreationUi) -> Harness<'static, View<CreationModel, CreateAction, CreationUi>> {
    harness(vec2(380., 760.), View::new(model, extra), |ui, s| {
        let pass = s.pass;
        let disabled = s.disabled;
        let model = s.model;
        let extra = &mut s.extra;
        let mut out = view::Emitted::default();
        run_pass(ui, pass, disabled, |ui| {
            let panel = ui.max_rect();
            out = view::classic_creation(ui, panel, &model, &Labels::default(), extra.selected_gradient, &mut extra.describe, &mut |_, _| {});
        });
        s.actions.extend(out.actions);
    })
}

struct PickerUi {
    count: usize,
    restore: bool,
    model: CreationModel,
}

fn picker_harness(extra: PickerUi) -> Harness<'static, View<(), CreateAction, PickerUi>> {
    harness(vec2(380., 760.), View::new((), extra), |ui, s| {
        let pass = s.pass;
        let disabled = s.disabled;
        let extra = &mut s.extra;
        let mut out = view::Emitted::default();
        run_pass(ui, pass, disabled, |ui| {
            out = view::workbench_picker(ui, extra.count, &extra.model, &Labels::default(), extra.restore);
        });
        s.actions.extend(out.actions);
    })
}

#[test]
fn creation_tiles_emit_surface_specific_actions() {
    // The tile layout always fits the panel, lets long translations grow a tile, and never folds below two columns.
    let (cols, tile, size) = view::tile_layout(300.0, |_| 40.0);
    assert!(cols > 1);
    assert!(cols as f32 * tile + (cols as f32 - 1.0) * view::TILE_GAP <= 300.999, "the tile grid fits the panel width");
    assert!(size >= 9.5);
    let (_, long_tile, _) = view::tile_layout(300.0, |_| 80.0);
    assert!(long_tile > view::TILE, "a long translated label widens its tile");
    let (narrow_cols, narrow_tile, _) = view::tile_layout(80.0, |_| 40.0);
    assert!(narrow_cols >= 2 && narrow_tile <= 80.0);

    let model = CreationModel { photo: PHOTO, segmenter_available: true, workspace: false, status: AiStatus::Idle, download: None };
    let mut h = classic_creation_harness(model, CreationUi::default());
    h.run_steps(3);
    assert!(h.state().actions.is_empty());
    for kind in CreateKind::CLASSIC_TILES {
        let id = format!("maskNew:{}", kind.key());
        assert!(h.state().has(&id), "missing classic creation tile {id}");
        assert!(h.state().has(&format!("maskNewLabel:{}", kind.key())));
    }
    assert!(h.state().has("button:selectHighlights"));
    assert!(h.state().has("maskNew:highlights"));
    assert!(!h.state().has("maskNew:findPeople"), "Find People belongs to the workbench picker");

    let take = |h: &mut Harness<'_, View<CreationModel, CreateAction, CreationUi>>| h.state_mut().take();
    click(&mut h, "maskNew:object");
    assert_eq!(take(&mut h), [CreateAction::BeginObject { photo: PHOTO, op: Combine::New }]);
    click(&mut h, "maskNew:prompt");
    assert_eq!(take(&mut h), [CreateAction::BeginDescribe { photo: PHOTO, op: Combine::New }]);
    click(&mut h, "maskNew:sky");
    assert_eq!(take(&mut h), [CreateAction::AddMask { photo: PHOTO, kind: CreateKind::Sky, surface: Surface::Classic }]);
    click(&mut h, "maskNew:brush");
    assert_eq!(take(&mut h), [CreateAction::StartBrush { photo: PHOTO, new_mask: true, op: None, surface: Surface::Classic }]);
    click(&mut h, "maskNew:linear");
    assert_eq!(
        take(&mut h),
        [CreateAction::StartGradient { photo: PHOTO, kind: GradientKind::Linear, op: None, placement: GradientPlacement::Draw }]
    );
    click(&mut h, "maskNew:highlights");
    assert_eq!(take(&mut h), [CreateAction::BeginHighlights { photo: PHOTO, op: Combine::New }]);

    // A picked gradient is cleared before the next gradient starts drawing.
    h.state_mut().extra.selected_gradient = true;
    h.run_steps(2);
    click(&mut h, "maskNew:radial");
    assert_eq!(
        take(&mut h),
        [
            CreateAction::ClearPickedGradient { photo: PHOTO },
            CreateAction::StartGradient { photo: PHOTO, kind: GradientKind::Radial, op: None, placement: GradientPlacement::Draw },
        ]
    );

    // Without a segmenter the Object and Describe tiles disappear while the deterministic tools remain.
    h.state_mut().model.segmenter_available = false;
    h.run_steps(2);
    assert!(h.state().has("maskNew:sky") && h.state().has("maskNew:brush"));
    assert!(!h.state().has("maskNew:object") && !h.state().has("maskNew:prompt"));

    // The Classic panel embeds the Describe field, AI status and download bar under its tile grid.
    h.state_mut().model.segmenter_available = true;
    h.state_mut().model.status = AiStatus::Analyzing;
    h.state_mut().model.download = Some(DownloadStatus { done: 5, total: 10 });
    h.state_mut().extra.describe = Some(DescribeDraft { op: Combine::New, text: "sky".into() });
    h.run_steps(2);
    for id in ["maskDescribe", "button:maskDescribeGo", "maskSamProgress", "button:maskSamDetails"] {
        assert!(h.state().has(id), "missing Classic creation status locator {id}");
    }
}

#[test]
fn workbench_picker_offers_empty_shortcut_and_expanded_choices() {
    // The workbench's empty-state grid lists every choice and restores focus to Select Highlights.
    let picker_model = CreationModel { photo: PHOTO, segmenter_available: true, workspace: true, status: AiStatus::Idle, download: None };
    let mut h = picker_harness(PickerUi { count: 0, restore: true, model: picker_model });
    h.run_steps(3);
    let all_choices = [
        "object",
        "prompt",
        "subject",
        "sky",
        "background",
        "brush",
        "linear",
        "radial",
        "luminanceRange",
        "colorRange",
        "highlights",
        "people",
        "findPeople",
    ];
    for key in all_choices {
        assert!(h.state().has(&format!("maskNew:{key}")), "missing empty-state picker choice {key}");
    }
    assert!(h.state().has("button:findPeople"));
    assert!(!h.state().has("button:maskCreate"), "the empty picker already shows its grid");
    let highlights = h.state().hit("maskNew:highlights").id;
    assert!(h.ctx.memory(|memory| memory.has_focus(highlights)), "the returned-to picker focuses Select Highlights");
    click(&mut h, "maskNew:highlights");
    assert_eq!(h.state_mut().take(), [CreateAction::BeginHighlights { photo: PHOTO, op: Combine::New }]);
    click(&mut h, "button:findPeople");
    assert_eq!(h.state_mut().take(), [CreateAction::FindPeople { photo: PHOTO }]);
    click(&mut h, "maskNew:linear");
    assert_eq!(h.state_mut().take(), [CreateAction::AddMask { photo: PHOTO, kind: CreateKind::Linear, surface: Surface::Workspace }]);
    click(&mut h, "maskNew:brush");
    assert_eq!(h.state_mut().take(), [CreateAction::StartBrush { photo: PHOTO, new_mask: true, op: None, surface: Surface::Workspace }]);

    // With masks present the picker collapses to six quick shortcuts and one expander.
    h.state_mut().extra.count = 3;
    h.run_steps(3);
    for key in ["brush", "linear", "radial", "luminanceRange", "colorRange", "findPeople"] {
        assert!(h.state().has(&format!("maskNew:{key}")), "missing collapsed shortcut {key}");
    }
    for key in ["object", "prompt", "highlights", "people"] {
        assert!(!h.state().has(&format!("maskNew:{key}")), "the collapsed bank has no {key} choice");
    }
    let create = h.state().hit("button:maskCreate").id;
    assert!(h.ctx.memory(|memory| memory.has_focus(create)), "the returned-to picker focuses the Create New Mask button");

    click(&mut h, "button:maskCreate");
    h.run_steps(2);
    for key in all_choices {
        assert!(h.state().has(&format!("maskNew:{key}")), "the expanded picker lists {key}");
    }
    click(&mut h, "maskNew:prompt");
    assert_eq!(h.state_mut().take(), [CreateAction::BeginDescribe { photo: PHOTO, op: Combine::New }]);
    h.run_steps(2);
    assert!(h.state().has("button:maskCreate") && !h.state().has("maskNew:prompt"), "picking a choice collapses the grid");

    let at = h.state().rect("button:maskCreate").center();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no picker locator");
        click_at(&mut h, at);
        assert!(h.state_mut().take().is_empty(), "{pass:?} cannot pick a mask kind");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty());
    h.state_mut().disabled = true;
    h.run_steps(2);
    click_at(&mut h, at);
    assert!(h.state_mut().take().is_empty(), "a disabled picker emits nothing");
}

#[derive(Default)]
struct DescribeUi {
    draft: Option<DescribeDraft>,
    new_mask: bool,
}

fn describe_harness(model: CreationModel, extra: DescribeUi) -> Harness<'static, View<CreationModel, CreateAction, DescribeUi>> {
    harness(vec2(420., 220.), View::new(model, extra), |ui, s| {
        let pass = s.pass;
        let disabled = s.disabled;
        let model = s.model;
        let extra = &mut s.extra;
        let mut out = view::Emitted::default();
        run_pass(ui, pass, disabled, |ui| {
            out = view::describe_field(ui, &model, &mut extra.draft, extra.new_mask, &Labels::default());
            if out.actions.iter().any(|action| matches!(action, CreateAction::SubmitDescribe { .. })) {
                extra.draft = None;
            }
        });
        s.actions.extend(out.actions);
    })
}

fn ai_status_harness(model: CreationModel) -> Harness<'static, View<CreationModel, CreateAction, ()>> {
    harness(vec2(420., 180.), View::new(model, ()), |ui, s| {
        let pass = s.pass;
        let disabled = s.disabled;
        let model = s.model;
        let mut out = view::Emitted::default();
        run_pass(ui, pass, disabled, |ui| out = view::ai_status(ui, &model, &Labels::default()));
        s.actions.extend(out.actions);
    })
}

#[test]
fn describe_field_respects_working_and_measurement_guards() {
    assert!(view::segmenter_working(true, false, false, false));
    assert!(view::segmenter_working(false, true, false, false));
    assert!(view::segmenter_working(false, false, true, false));
    assert!(view::segmenter_working(false, false, false, true));
    assert!(!view::segmenter_working(false, false, false, false));
    assert!(view::enter_submits(false, true, true));
    assert!(!view::enter_submits(true, true, true), "Return starts nothing while the segmenter works");
    assert!(!view::enter_submits(false, false, true), "Return only submits once the field ends its edit");
    assert!(!view::enter_submits(false, true, false));

    let model = CreationModel { photo: PHOTO, segmenter_available: true, workspace: true, status: AiStatus::Idle, download: None };
    let extra = DescribeUi { draft: Some(DescribeDraft { op: Combine::New, text: "sky".into() }), new_mask: true };
    let mut h = describe_harness(model, extra);
    h.run_steps(3);
    assert!(h.state().has("maskDescribe") && h.state().has("button:maskDescribeGo"));
    let _ = h.get_by_label("Describe what to select");
    click(&mut h, "maskDescribe");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state_mut().take(), [CreateAction::SubmitDescribe { photo: PHOTO, op: Combine::New, text: "sky".into() }]);
    assert!(h.state().extra.draft.is_none(), "the host consumes the submitted draft");

    // While the segmenter works, neither Return nor the Select button starts a second request.
    h.state_mut().model.status = AiStatus::Analyzing;
    h.state_mut().extra.draft = Some(DescribeDraft { op: Combine::New, text: "sky".into() });
    h.run_steps(3);
    click(&mut h, "maskDescribe");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    click(&mut h, "button:maskDescribeGo");
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "no describe request starts while the segmenter works");
    assert!(h.state().extra.draft.is_some());

    // A blank prompt never submits even when idle.
    h.state_mut().model.status = AiStatus::Idle;
    h.state_mut().extra.draft = Some(DescribeDraft { op: Combine::New, text: "   ".into() });
    h.run_steps(2);
    click(&mut h, "maskDescribe");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "a whitespace prompt does not submit");

    // Escape discards the draft without emitting a command.
    h.state_mut().extra.draft = Some(DescribeDraft { op: Combine::New, text: "sky".into() });
    h.run_steps(2);
    click(&mut h, "maskDescribe");
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty());
    assert!(h.state().extra.draft.is_none());

    // The prompt follows the combine mode and only draws for its own surface.
    h.state_mut().extra.new_mask = true;
    h.state_mut().extra.draft = Some(DescribeDraft { op: Combine::Subtract, text: "ceiling".into() });
    h.run_steps(2);
    assert!(!h.state().has("maskDescribe"), "a subtract draft belongs to the selected-mask flow");
    h.state_mut().extra.new_mask = false;
    h.run_steps(2);
    let _ = h.get_by_label("Describe what to leave out");
    click(&mut h, "maskDescribe");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state_mut().take(), [CreateAction::SubmitDescribe { photo: PHOTO, op: Combine::Subtract, text: "ceiling".into() }]);

    // Measurement passes publish no targets and never submit.
    h.state_mut().extra.draft = Some(DescribeDraft { op: Combine::Subtract, text: "ceiling".into() });
    h.run_steps(2);
    let at = h.state().rect("button:maskDescribeGo").center();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no describe locator");
        click_at(&mut h, at);
        assert!(h.state_mut().take().is_empty(), "{pass:?} cannot submit a describe request");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty());
}

#[test]
fn ai_status_and_download_bar_keep_proportions_and_measure_purely() {
    // AI status and the model download bar stay proportionate and the Details button opens the download surface.
    let mut h = ai_status_harness(CreationModel {
        photo: PHOTO,
        segmenter_available: true,
        workspace: true,
        status: AiStatus::Analyzing,
        download: Some(DownloadStatus { done: 5, total: 10 }),
    });
    h.run_steps(3);
    let _ = h.get_by_label("Analyzing the photo for AI masks…");
    let _ = h.get_by_label("SAM 3: 50 %");
    let known = h.state().rect("maskSamProgress");
    assert!(known.width() > 0.0 && known.height() > 0.0);
    assert!(h.state().rect("button:maskSamDetails").center().x > known.right());
    click(&mut h, "button:maskSamDetails");
    assert_eq!(h.state_mut().take(), [CreateAction::OpenSamDownload { photo: PHOTO }]);

    h.state_mut().model.download = Some(DownloadStatus { done: 0, total: 0 });
    h.run_steps(2);
    let _ = h.get_by_label("SAM 3");
    let unknown = h.state().rect("maskSamProgress");
    assert!((known.height() - unknown.height()).abs() < 0.5, "the bar keeps its height before the total is known");

    h.state_mut().model.status = AiStatus::Idle;
    h.state_mut().model.download = None;
    h.run_steps(2);
    if let Some(at) = h.state().rects().iter().find(|(id, _)| id == "maskSamProgress").map(|(_, rect)| rect.center()) {
        click_at(&mut h, at);
    }
    assert!(h.state_mut().take().is_empty());
    assert!(!h.state().has("maskSamProgress") && !h.state().has("button:maskSamDetails"));
    assert!(h.state().rects.is_empty(), "an idle status draws no controls");
}

fn people_harness(model: PeoplePicker, textures: Vec<egui::TextureId>) -> Harness<'static, View<PeoplePicker, CreateAction, Vec<egui::TextureId>>> {
    harness(vec2(380., 520.), View::new(model, textures), |ui, s| {
        let pass = s.pass;
        let disabled = s.disabled;
        let model = s.model.clone();
        let mut out = view::Emitted::default();
        run_pass(ui, pass, disabled, |ui| out = view::people_picker(ui, &model, &s.extra, &Labels::default()));
        s.actions.extend(out.actions);
    })
}

#[test]
fn people_picker_selects_candidates_parts_and_dismisses_on_escape() {
    let model = PeoplePicker {
        photo: PHOTO,
        batch: "batch-1".into(),
        pending: false,
        busy: false,
        candidates: 2,
        parts: vec![PersonPart { key: "face", label: "Face" }, PersonPart { key: "hair", label: "Hair" }],
    };
    let mut h = people_harness(model, vec![egui::TextureId::User(1), egui::TextureId::User(2)]);
    h.run_steps(3);
    assert!(h.state().actions.is_empty());
    for id in ["maskPerson:1", "maskPerson:2", "maskPerson:separate", "dropdown:personPart", "button:createPeople", "button:cancelPeople"] {
        assert!(h.state().has(id), "missing people picker locator {id}");
    }
    let _ = h.get_by_role_and_label(Role::CheckBox, "Person 1");
    let _ = h.get_by_role_and_label(Role::CheckBox, "Person 2");

    // Create is disabled until at least one candidate is chosen.
    click(&mut h, "button:createPeople");
    assert!(h.state_mut().take().is_empty(), "Create needs a chosen candidate");
    click(&mut h, "maskPerson:1");
    h.run_steps(2);
    click(&mut h, "button:createPeople");
    assert_eq!(
        h.state_mut().take(),
        [CreateAction::CreatePeople { photo: PHOTO, batch: "batch-1".into(), people: vec![1], separate: true, part: None }]
    );

    // Part and Separate masks carry into the same request.
    click(&mut h, "maskPerson:separate");
    h.run_steps(2);
    click(&mut h, "dropdown:personPart");
    h.run_steps(3);
    for key in ["whole", "face", "hair"] {
        assert!(h.state().has(&format!("personPart:{key}")), "missing part option {key}");
    }
    click(&mut h, "personPart:face");
    h.run_steps(3);
    click(&mut h, "button:createPeople");
    assert_eq!(
        h.state_mut().take(),
        [CreateAction::CreatePeople { photo: PHOTO, batch: "batch-1".into(), people: vec![1], separate: false, part: Some("face".into()) }]
    );

    // A busy host refuses Create but keeps the controls visible.
    h.state_mut().model.busy = true;
    h.run_steps(2);
    click(&mut h, "button:createPeople");
    assert!(h.state_mut().take().is_empty(), "a busy people picker emits no request");
    h.state_mut().model.busy = false;
    h.run_steps(2);

    click(&mut h, "button:cancelPeople");
    assert_eq!(h.state_mut().take(), [CreateAction::DismissPeople { photo: PHOTO }]);
    h.event(Event::PointerGone);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state_mut().take(), [CreateAction::DismissPeople { photo: PHOTO }]);

    // A new candidate batch starts from a blank selection and default options.
    h.state_mut().model.batch = "batch-2".into();
    h.run_steps(2);
    click(&mut h, "button:createPeople");
    assert!(h.state_mut().take().is_empty(), "the previous batch's selection does not carry over");
    click(&mut h, "maskPerson:2");
    h.run_steps(2);
    click(&mut h, "button:createPeople");
    assert_eq!(
        h.state_mut().take(),
        [CreateAction::CreatePeople { photo: PHOTO, batch: "batch-2".into(), people: vec![2], separate: true, part: None }]
    );

    // A pending segmenter pass offers only Cancel, which dismisses the picker.
    h.state_mut().model.pending = true;
    h.run_steps(2);
    assert!(!h.state().has("maskPerson:1"), "a pending batch shows no stale candidate rows");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert_eq!(h.state_mut().take(), [CreateAction::DismissPeople { photo: PHOTO }]);
    h.state_mut().model.pending = false;
    h.run_steps(2);

    // Sizing and measurement passes publish no targets and cannot change the choice.
    h.state_mut().model.batch = "batch-3".into();
    h.run_steps(2);
    click(&mut h, "maskPerson:1");
    h.run_steps(2);
    let at = h.state().rect("button:createPeople").center();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no people locator");
        click_at(&mut h, at);
        assert!(h.state_mut().take().is_empty(), "{pass:?} cannot create people");
        if let Some(row) = h.state().rects().iter().find(|(id, _)| id == "maskPerson:1").map(|(_, rect)| rect.center()) {
            click_at(&mut h, row);
        }
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    click(&mut h, "button:createPeople");
    assert_eq!(
        h.state_mut().take(),
        [CreateAction::CreatePeople { photo: PHOTO, batch: "batch-3".into(), people: vec![1], separate: true, part: None }],
        "measurement passes neither created nor dropped the chosen candidate"
    );

    h.state_mut().disabled = true;
    h.run_steps(2);
    click_at(&mut h, at);
    assert!(h.state_mut().take().is_empty(), "a disabled people picker emits nothing");
}

struct HighlightUi {
    model: HighlightReview,
    lo: f64,
    feather: f64,
    coverage: f64,
    texture: (egui::TextureId, egui::Vec2),
    first_frame: bool,
    returned: bool,
}

#[derive(Debug, PartialEq)]
enum HighlightEvent {
    Action(CreateAction),
    Values(f64, f64),
}

fn highlight_harness(extra: HighlightUi) -> Harness<'static, View<(), HighlightEvent, HighlightUi>> {
    harness(vec2(380., 420.), View::new((), extra), |ui, s| {
        let pass = s.pass;
        let disabled = s.disabled;
        let extra = &mut s.extra;
        let mut actions = Vec::new();
        let mut values = None;
        run_pass(ui, pass, disabled, |ui| {
            let shown = view::highlight_review(
                ui,
                view::HighlightView {
                    model: &extra.model,
                    lo: extra.lo,
                    feather: extra.feather,
                    coverage: extra.coverage,
                    texture: extra.texture,
                    first_frame: extra.first_frame,
                },
                &Labels::default(),
            );
            actions = shown.actions;
            values = shown.values;
        });
        if let Some((lo, feather)) = values {
            extra.lo = lo;
            extra.feather = feather;
            s.actions.push(HighlightEvent::Values(lo, feather));
        }
        extra.first_frame = false;
        let returned = ui.ctx().data_mut(|data| data.remove_temp::<bool>(egui::Id::unique("mask-highlight-return-to-picker"))).unwrap_or(false);
        extra.returned |= returned;
        s.actions.extend(actions.into_iter().map(HighlightEvent::Action));
    })
}

#[test]
fn highlight_review_classic_and_workspace_sliders_coverage_and_confirmation() {
    for workspace in [false, true] {
        let target = HighlightTarget { mask: MASK, op: MaskOp::Intersect };
        let extra = HighlightUi {
            model: HighlightReview {
                token: 4,
                photo: PHOTO,
                target: Some(target),
                initial_lo: 0.2,
                initial_feather: 0.25,
                workspace,
                workflow_open: true,
            },
            lo: 0.3,
            feather: 0.1,
            coverage: 0.425,
            texture: (egui::TextureId::User(3), vec2(80., 40.)),
            first_frame: true,
            returned: false,
        };
        let mut h = highlight_harness(extra);
        h.run_steps(3);
        for id in [
            "slider:highlightLimit",
            "slider:highlightFeather",
            "sliderValue:highlightLimit",
            "sliderValue:highlightFeather",
            "mask:highlightCoverage",
            "button:applyHighlights",
            "button:cancelHighlights",
        ] {
            assert!(h.state().has(id), "missing highlight review locator {id} (workspace={workspace})");
        }
        assert!(h.state().rect("mask:highlightCoverage").width() > 0.0);

        // Coverage is announced politely as the sliders change.
        let status = h.get_by_label("Estimated coverage 42.5%");
        assert_eq!(status.accesskit_node().live(), egui::accesskit::Live::Polite);
        let cancel_id = h.state().hit("button:cancelHighlights").id;
        assert!(h.ctx.memory(|memory| memory.has_focus(cancel_id)), "the first frame focuses Cancel for Escape handling");

        // Arrow keys on either slider report the changed pair back to the host.
        tab_to(&mut h, "slider:highlightLimit");
        h.key_press(if workspace { Key::ArrowUp } else { Key::ArrowRight });
        h.run_steps(3);
        let events = h.state_mut().take();
        let lo = h.state().extra.lo;
        let feather = h.state().extra.feather;
        assert!(
            events.iter().any(|event| matches!(event, HighlightEvent::Values(a, b) if (*a - lo).abs() < 1e-9 && (*b - feather).abs() < 1e-9)),
            "changing Lower limit reports a value pair (workspace={workspace}): {events:?}"
        );
        assert!(lo > 0.3 && lo <= 1.0, "the focused Lower limit rises (workspace={workspace}): {lo}");
        assert!((feather - 0.1).abs() < 1e-9, "the other slider stays (workspace={workspace}): {feather}");

        tab_to(&mut h, "slider:highlightFeather");
        h.key_press(if workspace { Key::ArrowUp } else { Key::ArrowRight });
        h.run_steps(3);
        let events = h.state_mut().take();
        let next_feather = h.state().extra.feather;
        assert!(
            events.iter().any(|event| matches!(event, HighlightEvent::Values(a, b) if (*a - lo).abs() < 1e-9 && (*b - next_feather).abs() < 1e-9)),
            "changing Feather reports a value pair (workspace={workspace}): {events:?}"
        );
        assert!(next_feather > feather && (h.state().extra.lo - lo).abs() < 1e-9);

        // Zero coverage disables Apply; a non-empty preview applies the reported values and returns to the picker.
        h.state_mut().extra.coverage = 0.0;
        h.run_steps(2);
        click(&mut h, "button:applyHighlights");
        assert!(h.state_mut().take().is_empty(), "Apply is inert when the preview covers nothing (workspace={workspace})");
        h.state_mut().extra.coverage = 0.425;
        h.run_steps(2);
        click(&mut h, "button:applyHighlights");
        assert_eq!(
            h.state_mut().take(),
            [HighlightEvent::Action(CreateAction::ApplyHighlights { photo: PHOTO, target: Some(target), lo, feather: next_feather })]
        );
        assert!(h.state().extra.returned, "Apply marks the review to return to the picker");

        h.state_mut().extra.returned = false;
        h.ctx.data_mut(|data| data.remove::<bool>(egui::Id::unique("mask-highlight-return-to-picker")));
        click(&mut h, "button:cancelHighlights");
        assert_eq!(h.state_mut().take(), [HighlightEvent::Action(CreateAction::CancelHighlights { photo: PHOTO })]);
        assert!(h.state().extra.returned, "Cancel marks the review to return to the picker");

        // Escape discards only the preview, even when a control or menu could own the key.
        h.state_mut().extra.returned = false;
        h.event(Event::PointerGone);
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert_eq!(h.state_mut().take(), [HighlightEvent::Action(CreateAction::CancelHighlights { photo: PHOTO })]);
        assert!(h.state().extra.returned);

        // Sizing and measurement passes publish no targets and never apply or cancel.
        let at = h.state().rect("button:applyHighlights").center();
        h.state_mut().extra.returned = false;
        for pass in [Pass::Sizing, Pass::Measure] {
            h.state_mut().pass = pass;
            h.run_steps(2);
            assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no highlight locator");
            click_at(&mut h, at);
            assert!(h.state_mut().take().is_empty(), "{pass:?} cannot apply highlights");
            assert!(!h.state().extra.returned, "{pass:?} leaves the picker return flag untouched");
        }
        h.state_mut().pass = Pass::Real;
        h.run_steps(2);
        assert!(h.state_mut().take().is_empty());
    }
}

#[test]
fn workbench_browser_dispatches_people_and_highlight_surfaces() {
    let extra = BrowserUi {
        people: Some(PeoplePicker {
            photo: PHOTO,
            batch: "batch".into(),
            pending: false,
            busy: false,
            candidates: 2,
            parts: vec![PersonPart { key: "face", label: "Face" }],
        }),
        textures: vec![egui::TextureId::User(1), egui::TextureId::User(2)],
        highlight: Some(HighlightUi {
            model: HighlightReview {
                token: 5,
                photo: PHOTO,
                target: Some(HighlightTarget { mask: OTHER_MASK, op: MaskOp::Add }),
                initial_lo: 0.2,
                initial_feather: 0.2,
                workspace: true,
                workflow_open: true,
            },
            lo: 0.25,
            feather: 0.15,
            coverage: 0.425,
            texture: (egui::TextureId::User(3), vec2(80., 40.)),
            first_frame: false,
            returned: false,
        }),
        ..Default::default()
    };
    let mut h = browser_harness(browser_stack(), extra);
    h.run_steps(3);
    assert!(
        !h.state().has("maskNew:highlights") && !h.state().has("button:maskCreate"),
        "the picker steps aside for an open people or highlight surface"
    );
    for id in [
        "maskPerson:1",
        "maskPerson:2",
        "maskPerson:separate",
        "dropdown:personPart",
        "button:createPeople",
        "button:cancelPeople",
        "slider:highlightLimit",
        "slider:highlightFeather",
        "mask:highlightCoverage",
        "button:applyHighlights",
        "button:cancelHighlights",
    ] {
        assert!(h.state().has(id), "missing dispatched creation surface locator {id}");
    }
    let status = h.get_by_label("Estimated coverage 42.5%");
    assert_eq!(status.accesskit_node().live(), egui::accesskit::Live::Polite);

    click(&mut h, "maskPerson:1");
    h.run_steps(2);
    click(&mut h, "button:createPeople");
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Create(CreateAction::CreatePeople { photo: PHOTO, batch: "batch".into(), people: vec![1], separate: true, part: None })]
    );
    click(&mut h, "button:applyHighlights");
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Create(CreateAction::ApplyHighlights {
            photo: PHOTO,
            target: Some(HighlightTarget { mask: OTHER_MASK, op: MaskOp::Add }),
            lo: 0.25,
            feather: 0.15,
        })]
    );
    assert!(h.state().extra.highlight.as_ref().is_some_and(|highlight| highlight.returned));

    // Changing a highlight slider updates the dispatched view's values.
    tab_to(&mut h, "slider:highlightLimit");
    h.key_press(Key::ArrowUp);
    h.run_steps(3);
    let updated = h.state().extra.highlight.as_ref().unwrap().lo;
    assert!(updated > 0.25, "the highlight review reports the changed lower limit back into the browser: {updated}");

    // Returning to the picker removes the people/highlight surfaces and restores the Create New Mask focus.
    h.state_mut().extra.people = None;
    h.run_steps(2);
    assert!(!h.state().has("maskPerson:1"), "closing the people picker removes its candidate rows");
    assert!(h.state().has("slider:highlightLimit") && !h.state().has("maskNew:highlights"), "the highlight review keeps its own surface");
    h.state_mut().extra.highlight = None;
    h.run_steps(3);
    assert!(h.state().has("button:maskCreate"));
    let create = h.state().hit("button:maskCreate").id;
    assert!(h.ctx.memory(|memory| memory.has_focus(create)), "the picker takes the focus back after confirmation");
}

fn range_model() -> Adjustments {
    let mut model = adjustments(PHOTO, MASK);
    model.components = vec![
        Component { index: 0, invert: false, shape: ComponentShape::Luminance { lo: 0.2, hi: 0.8, lo_feather: 0.1, hi_feather: 0.15 } },
        Component { index: 1, invert: false, shape: ComponentShape::Depth { lo: 0.1, hi: 0.9, feather: 0.2, available: false } },
        Component {
            index: 2,
            invert: false,
            shape: ComponentShape::ColorRange { samples: vec![[230, 30, 40], [40, 200, 70]], sample_count: 2, refine: 37.0 },
        },
        Component { index: 3, invert: false, shape: ComponentShape::Object { bounds: Some([0.1, 0.2, 0.6, 0.7]), edge: 12.0 } },
        Component { index: 4, invert: false, shape: ComponentShape::Radial { feather: 50.0 } },
    ];
    model
}

fn range_harness(size: Vec2) -> Harness<'static, View<Adjustments, AdjustmentAction, RangeUi>> {
    harness(
        size,
        View::<_, AdjustmentAction, RangeUi>::new(
            range_model(),
            RangeUi { color_picking: false, luminance_map: false, depth_map: false, workspace: true },
        ),
        |ui, s| {
            let pass = s.pass;
            let mut emitted = view::Emitted::default();
            run_pass(ui, pass, s.disabled, |ui| {
                for index in 0..s.model.components.len() {
                    ui.push_id(("range", index), |ui| {
                        let out = view::range_controls(ui, &s.model, index, s.extra, &Labels::default());
                        emitted.actions.extend(out.actions);
                        emitted.focus.extend(out.focus);
                    });
                }
                let out = view::radial_feather(ui, &s.model, 4, &Labels::default());
                emitted.actions.extend(out.actions);
            });
            s.actions.extend(emitted.actions);
            s.focus.extend(emitted.focus);
        },
    )
}

#[test]
fn luminance_and_depth_range_controls_emit_scoped_actions() {
    let mut h = range_harness(vec2(460., 2200.));
    h.run_steps(3);
    for id in [
        "lumRange:0",
        "check:lumMap0",
        "check:invert0",
        "slider:maskRange:0:lo",
        "slider:maskRange:0:hi",
        "slider:maskRange:0:lo_feather",
        "slider:maskRange:0:hi_feather",
        "slider:maskRange:0:smoothness",
        "depthRange:1",
        "check:depthMap1",
        "check:invert1",
        "slider:maskRange:1:lo",
        "slider:maskRange:1:hi",
        "slider:maskRange:1:feather",
        "slider:maskRange:1:smoothness",
    ] {
        assert!(h.state().has(id), "missing range locator {id}");
    }

    click(&mut h, "check:lumMap0");
    assert_eq!(h.state_mut().take(), [AdjustmentAction::SetLuminanceMap { photo: PHOTO, on: true }]);
    click(&mut h, "check:invert0");
    assert!(matches!(
        h.state_mut().take().as_slice(),
        [AdjustmentAction::Range(edit)]
            if edit.photo == PHOTO && edit.mask == MASK && edit.component == 0 && edit.control == "invert:0" && edit.event == RangeEvent::Invert
    ));

    // Luminance drag: the nearer handle is chosen at the press origin and kept for the drag.
    let bar = h.state().rect("lumRange:0");
    let start = egui::pos2(egui::lerp(bar.x_range(), 0.2), bar.center().y);
    let end = egui::pos2(egui::lerp(bar.x_range(), 0.45), bar.center().y);
    button(&mut h, start, true);
    h.event(Event::PointerMoved(end));
    h.run_steps(2);
    let held = h.state_mut().take();
    assert!(
        held.iter().any(|a| matches!(
            a,
            AdjustmentAction::Range(edit)
                if edit.photo == PHOTO && edit.mask == MASK && edit.component == 0 && edit.control == "mask-range:0:luminance"
                    && edit.event == RangeEvent::Begin { label: "Luminance Range" }
        )),
        "the bar opens a lease for its component: {held:?}"
    );
    assert!(
        held.iter().any(|a| matches!(
            a,
            AdjustmentAction::Range(edit)
                if matches!(edit.event, RangeEvent::SetLuminance { lo, hi } if (lo - 0.45).abs() < 0.02 && (hi - 0.8).abs() < 0.02)
        )),
        "the low handle moves while the high handle stays: {held:?}"
    );
    button(&mut h, end, false);
    h.run_steps(2);
    let released = h.state_mut().take();
    assert!(released.iter().any(|a| matches!(
        a,
        AdjustmentAction::Range(edit)
            if edit.control == "mask-range:0:luminance" && edit.event == RangeEvent::End
    )));

    // Depth controls stay disabled while depth maps are unavailable, then act when available.
    let depth = h.state().rect("depthRange:1");
    let depth_at = depth.center();
    click_at(&mut h, depth_at);
    click(&mut h, "check:depthMap1");
    assert!(h.state_mut().take().is_empty(), "unavailable depth controls emit nothing");
    if let Some(ComponentShape::Depth { available, .. }) = h.state_mut().model.components.get_mut(1).map(|c| &mut c.shape) {
        *available = true;
    }
    h.run_steps(2);
    click(&mut h, "check:depthMap1");
    assert_eq!(h.state_mut().take(), [AdjustmentAction::SetDepthMap { photo: PHOTO, on: true }]);
    let start = egui::pos2(egui::lerp(depth.x_range(), 0.9), depth.center().y);
    let end = egui::pos2(egui::lerp(depth.x_range(), 0.6), depth.center().y);
    button(&mut h, start, true);
    h.event(Event::PointerMoved(end));
    h.run_steps(2);
    let held = h.state_mut().take();
    assert!(held.iter().any(|a| matches!(
        a,
        AdjustmentAction::Range(edit)
            if edit.component == 1 && edit.control == "mask-range:1:depth"
                && edit.event == RangeEvent::Begin { label: "Depth Range" }
    )));
    assert!(
        held.iter().any(|a| matches!(
            a,
            AdjustmentAction::Range(edit)
                if matches!(edit.event, RangeEvent::SetDepth { lo, hi, feather } if (lo - 0.1).abs() < 0.02 && (hi - 0.6).abs() < 0.02 && (feather - 0.2).abs() < 1e-6)
        )),
        "the depth high handle moves with its feather intact: {held:?}"
    );
    button(&mut h, end, false);
    h.run_steps(2);
    h.state_mut().take();
    click(&mut h, "check:invert1");
    assert!(matches!(
        h.state_mut().take().as_slice(),
        [AdjustmentAction::Range(edit)] if edit.component == 1 && edit.event == RangeEvent::Invert
    ));
}

#[test]
fn color_range_and_refine_controls_emit_scoped_actions() {
    let mut h = range_harness(vec2(460., 2200.));
    h.run_steps(3);
    for id in ["button:colorPick2", "button:colorClear2", "slider:maskRange:2:refine"] {
        assert!(h.state().has(id), "missing range locator {id}");
    }

    // Color range: picker toggle, clear button and refine row.
    click(&mut h, "button:colorPick2");
    assert_eq!(h.state_mut().take(), [AdjustmentAction::SetColorPicking { photo: PHOTO, mask: MASK, component: 2, on: true }]);
    click(&mut h, "button:colorClear2");
    assert!(matches!(
        h.state_mut().take().as_slice(),
        [AdjustmentAction::Range(edit)]
            if edit.photo == PHOTO && edit.mask == MASK && edit.component == 2 && edit.control == "colorClear:2" && edit.event == RangeEvent::ClearColorSamples
    ));
    tab_to(&mut h, "slider:maskRange:2:refine");
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    let actions = h.state_mut().take();
    assert!(
        matches!(
            actions.as_slice(),
            [AdjustmentAction::Edit(edit)]
                if edit.photo == PHOTO && edit.mask == MASK
                    && edit.target == EditTarget::ComponentScalar { component: 2, field: ComponentField::Refine }
                    && edit.control == "refine"
                    && matches!(edit.event, EditEvent::Commit { value } if value > 37.0)
        ),
        "the refine slider commits its component value: {actions:?}"
    );
}

#[test]
fn object_bounds_and_radial_feather_controls_emit_scoped_actions() {
    let mut h = range_harness(vec2(460., 2200.));
    h.run_steps(3);
    for id in ["slider:maskRange:3:edge", "slider:mask.feather", "sliderValue:mask.feather", "sliderField:mask.feather"] {
        assert!(h.state().has(id), "missing range locator {id}");
    }

    // Object bounds live behind the disclosure; select/redraw/reset keep their per-component controls.
    h.get_by_label("Object rectangle").click();
    h.run_steps(3);
    for id in [
        "slider:objectBounds:3:left",
        "slider:objectBounds:3:top",
        "slider:objectBounds:3:right",
        "slider:objectBounds:3:bottom",
        "button:objectSelect3",
        "button:objectReset3",
        "button:objectRedraw3",
    ] {
        assert!(h.state().has(id), "missing object-bounds locator {id}");
    }
    click(&mut h, "button:objectReset3");
    assert!(matches!(
        h.state_mut().take().as_slice(),
        [AdjustmentAction::Range(edit)]
            if edit.component == 3 && edit.control == "objectReset:3" && edit.event == RangeEvent::ClearObjectBounds
    ));
    click(&mut h, "button:objectRedraw3");
    assert!(matches!(
        h.state_mut().take().as_slice(),
        [AdjustmentAction::Range(edit)]
            if edit.component == 3
                && edit.control == "objectRedraw:3"
                && matches!(edit.event, RangeEvent::SetObjectBounds { bounds } if bounds == [0.1, 0.2, 0.6, 0.7])
    ));
    click(&mut h, "button:objectSelect3");
    assert!(matches!(
        h.state_mut().take().as_slice(),
        [AdjustmentAction::Range(edit)]
            if edit.component == 3
                && edit.control == "objectSelect:3"
                && matches!(edit.event, RangeEvent::SetObjectBounds { bounds } if bounds == [0.1, 0.2, 0.6, 0.7])
    ));

    // A radial gradient's feather slider emits its own target.
    tab_to(&mut h, "slider:mask.feather");
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    let actions = h.state_mut().take();
    assert!(
        matches!(
            actions.as_slice(),
            [AdjustmentAction::Edit(edit)]
                if edit.photo == PHOTO && edit.mask == MASK
                    && edit.target == EditTarget::RadialFeather { component: 4 }
                    && edit.control == "mask.feather"
                    && matches!(edit.event, EditEvent::Commit { value } if value > 50.0)
        ),
        "the radial feather row commits to its component: {actions:?}"
    );
}

#[test]
fn range_controls_publish_nothing_while_measuring_or_disabled() {
    let mut h = range_harness(vec2(460., 2200.));
    h.run_steps(3);
    // Measurement passes publish nothing and disabled controls emit nothing.
    let lum_map_at = h.state().rect("check:lumMap0").center();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no range locator");
        click_at(&mut h, lum_map_at);
        assert!(h.state_mut().take().is_empty(), "{pass:?} cannot edit a range");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    h.state_mut().disabled = true;
    h.run_steps(2);
    click_at(&mut h, lum_map_at);
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "a disabled range emits nothing");
}

#[test]
fn stale_cross_photo_and_cross_mask_presses_and_drags_are_rejected() {
    // Local scalar drag held across a photo and mask replacement.
    let mut h = harness(vec2(460., 160.), View::<_, AdjustmentAction>::new(adjustments(PHOTO, MASK), ()), |ui, s| {
        let shown = view::local_scalar(ui, &s.model, AdjustmentField::Local(LocalField::Exposure), &Labels::default());
        s.actions.extend(shown.actions);
        s.focus.extend(shown.focus);
    });
    h.run_steps(3);
    let track = h.state().rect("slider:exposure");
    let start = track.center();
    let end = egui::pos2(start.x + 40.0, start.y);
    button(&mut h, start, true);
    h.event(Event::PointerMoved(end));
    h.run_steps(2);
    let held = h.state_mut().take();
    assert!(held.iter().any(
        |a| matches!(a, AdjustmentAction::Edit(edit) if edit.photo == PHOTO && edit.mask == MASK && matches!(edit.event, EditEvent::Begin { .. }))
    ));
    let old_id = h.state().hit("slider:exposure").id;
    h.state_mut().model.header.photo = OTHER;
    h.state_mut().model.header.mask = Some(MaskTitle { id: OTHER_MASK, name: "Other".into(), invert: false });
    h.run_steps(2);
    let switched = h.state_mut().take();
    assert!(
        switched.iter().any(|a| matches!(a, AdjustmentAction::Edit(edit) if edit.photo == PHOTO && edit.mask == MASK && edit.event == EditEvent::Retire { cancel: false })),
        "the old drag is retired for its owner: {switched:?}"
    );
    assert!(
        switched.iter().all(|a| matches!(a, AdjustmentAction::Edit(edit) if edit.photo == PHOTO && edit.mask == MASK)),
        "a held drag never reaches the replacement photo or mask: {switched:?}"
    );
    assert_ne!(h.state().hit("slider:exposure").id, old_id, "the local row identity follows its owner");
    button(&mut h, end, false);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "releasing after the switch cannot commit to the replacement");

    // Component range bar drag held across a mask replacement.
    let mut model = adjustments(PHOTO, MASK);
    model.components =
        vec![Component { index: 0, invert: false, shape: ComponentShape::Luminance { lo: 0.2, hi: 0.8, lo_feather: 0.1, hi_feather: 0.15 } }];
    let mut h =
        harness(vec2(460., 260.), View::<_, AdjustmentAction, RangeUi>::new(model, RangeUi { workspace: true, ..Default::default() }), |ui, s| {
            let shown = view::range_controls(ui, &s.model, 0, s.extra, &Labels::default());
            s.actions.extend(shown.actions);
        });
    h.run_steps(3);
    let bar = h.state().rect("lumRange:0");
    let start = egui::pos2(egui::lerp(bar.x_range(), 0.2), bar.center().y);
    let end = egui::pos2(egui::lerp(bar.x_range(), 0.45), bar.center().y);
    button(&mut h, start, true);
    h.event(Event::PointerMoved(end));
    h.run_steps(2);
    let held = h.state_mut().take();
    assert!(
        held.iter().any(|a| matches!(a, AdjustmentAction::Range(edit) if edit.mask == MASK && matches!(edit.event, RangeEvent::Begin { .. }))),
        "the range drag opened on the first mask: {held:?}"
    );
    let old_id = h.state().hit("lumRange:0").id;
    h.state_mut().model.header.mask = Some(MaskTitle { id: OTHER_MASK, name: "Other".into(), invert: false });
    h.run_steps(2);
    let switched = h.state_mut().take();
    assert!(
        switched
            .iter()
            .any(|a| matches!(a, AdjustmentAction::Range(edit) if edit.photo == PHOTO && edit.mask == MASK && edit.event == RangeEvent::End)),
        "the first mask's range drag ends instead of continuing: {switched:?}"
    );
    assert!(
        switched.iter().all(|a| matches!(a, AdjustmentAction::Range(edit) if edit.photo == PHOTO && edit.mask == MASK)),
        "no range change leaks to the replacement mask: {switched:?}"
    );
    assert_ne!(h.state().hit("lumRange:0").id, old_id, "the range bar identity follows its owner");
    button(&mut h, end, false);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "the release cannot start a drag on the replacement mask");

    // Classic overlay option press held across a photo change.
    let mut h = harness(vec2(460., 560.), View::<_, OverlayAction>::new(overlay(), ()), |ui, s| {
        let mut pins = |_ui: &mut egui::Ui| {};
        let shown = view::classic(ui, &s.model, &Labels::default(), &mut pins);
        s.actions.extend(shown.actions);
    });
    h.run_steps(2);
    let at = h.state().rect("check:maskPins").center();
    button(&mut h, at, true);
    h.state_mut().model.photo = OTHER;
    h.run_steps(2);
    button(&mut h, at, false);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "a held press from another photo must not toggle these pins");

    // Brush checkbox press held across a mask/photo replacement.
    let owner = BrushOwner { photo: PHOTO, mask: MASK };
    let mut h = harness(vec2(460., 520.), View::<_, BrushAction>::new(brush(owner), ()), |ui, s| {
        let shown = view::settings(ui, &s.model, &Labels::default());
        s.actions.extend(shown.actions);
    });
    h.run_steps(2);
    let at = h.state().rect("check:brushAutoMask").center();
    button(&mut h, at, true);
    h.state_mut().model.owner = BrushOwner { photo: OTHER, mask: OTHER_MASK };
    h.run_steps(2);
    button(&mut h, at, false);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "a held press from another owner must not toggle Auto Mask");
}

fn secondary_click_at<S: Recorded>(h: &mut Harness<'_, S>, at: Pos2) {
    h.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    h.run_steps(1);
}

fn secondary_click<S: Recorded>(h: &mut Harness<'_, S>, name: &str) {
    let at = h.state().rect(name).center();
    secondary_click_at(h, at);
}

fn double_click_at<S: Recorded>(h: &mut Harness<'_, S>, at: Pos2) {
    h.event(Event::PointerMoved(at));
    for _ in 0..2 {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(1);
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(1);
}

#[derive(Default)]
struct TestHost {
    previews: Vec<(u32, usize, String)>,
    hovers: Vec<u32>,
    matte: Vec<u32>,
    pins: usize,
    texture: Option<(egui::TextureId, egui::Vec2)>,
}

impl view::ComponentHost for TestHost {
    fn preview_component(&mut self, mask: u32, index: usize, name: &str) {
        self.previews.push((mask, index, name.to_owned()));
    }
    fn hover_mask(&mut self, mask: u32) {
        self.hovers.push(mask);
    }
}

impl view::MaskingHost for TestHost {
    fn matte_preview(&mut self, _ui: &mut egui::Ui, _rect: Rect, mask: u32) -> Option<(egui::TextureId, egui::Vec2)> {
        self.matte.push(mask);
        self.texture
    }
    fn pins_extra(&mut self, _ui: &mut egui::Ui) {
        self.pins += 1;
    }
}

fn component_row(mask: u32, index: usize, name: Option<&str>, kind: MaskKind, kind_label: &'static str, op: MaskOp) -> ComponentRow {
    ComponentRow { mask, index, name: name.map(str::to_owned), kind, kind_label, prompt: None, op, invert: false }
}

fn mask_layer(
    id: u32,
    name: &str,
    visible: bool,
    selected: bool,
    kind: MaskKind,
    kind_label: &'static str,
    components: Vec<ComponentRow>,
) -> MaskLayer {
    MaskLayer { id, name: name.to_owned(), visible, inverted: false, selected, kind, kind_label, compact_label: kind.compact_label(), components }
}

fn two_mask_stack(active: Option<u32>) -> MaskStack {
    MaskStack {
        photo: PHOTO,
        revision: 7,
        active_mask: active,
        masks: vec![
            mask_layer(
                MASK,
                "Sky mask",
                true,
                active == Some(MASK),
                MaskKind::Sky,
                "Sky",
                vec![component_row(MASK, 0, None, MaskKind::Sky, "Sky", MaskOp::Add)],
            ),
            mask_layer(
                OTHER_MASK,
                "Subject mask",
                false,
                active == Some(OTHER_MASK),
                MaskKind::Subject,
                "Subject",
                vec![
                    component_row(OTHER_MASK, 0, None, MaskKind::Subject, "Subject", MaskOp::Add),
                    component_row(OTHER_MASK, 1, Some("Hair"), MaskKind::Brush, "Brush", MaskOp::Intersect),
                ],
            ),
        ],
    }
}

#[derive(Debug, PartialEq)]
enum MaskingEvent {
    Stack(StackAction),
    Create(CreateAction),
    Overlay(OverlayAction),
}

#[derive(Default)]
struct ClassicUi {
    host: TestHost,
    renaming_mask: Option<(u32, String)>,
    renaming_component: Option<(u32, usize, String)>,
    describe: Option<DescribeDraft>,
    effects_shown: bool,
    effects_enabled: bool,
    overlay_shown: bool,
    overlay_all: bool,
    segmenter_available: bool,
    with_overlay: bool,
}

fn classic_harness(stack: MaskStack, extra: ClassicUi) -> Harness<'static, View<MaskStack, MaskingEvent, ClassicUi>> {
    harness(vec2(380., 760.), View::new(stack, extra), |ui, s| {
        let pass = s.pass;
        let disabled = s.disabled;
        let creation = CreationModel {
            photo: PHOTO,
            segmenter_available: s.extra.segmenter_available,
            workspace: false,
            status: AiStatus::Idle,
            download: None,
        };
        let stack = &s.model;
        let extra = &mut s.extra;
        let mut out = view::StackOut::default();
        run_pass(ui, pass, disabled, |ui| {
            let overlay = extra.with_overlay.then(overlay);
            out = view::classic_stack(
                ui,
                view::ClassicStack {
                    stack,
                    creation: &creation,
                    adjustments: None,
                    overlay: overlay.as_ref(),
                    brush: None,
                    parts: &[],
                    effects_shown: extra.effects_shown,
                    effects_enabled: extra.effects_enabled,
                    overlay_shown: extra.overlay_shown,
                    overlay_all: extra.overlay_all,
                    overlay_all_tip: "Show all overlays",
                    brush_active: false,
                    range: RangeUi::default(),
                    renaming_mask: &mut extra.renaming_mask,
                    renaming_component: &mut extra.renaming_component,
                    describe: &mut extra.describe,
                    host: &mut extra.host,
                },
                &Labels::default(),
            );
        });
        s.actions.extend(out.stack.into_iter().map(MaskingEvent::Stack));
        s.actions.extend(out.create.into_iter().map(MaskingEvent::Create));
        s.actions.extend(out.overlay.into_iter().map(MaskingEvent::Overlay));
    })
}

#[test]
fn classic_mask_stack_selects_toggles_renames_and_measures_cleanly() {
    let extra = ClassicUi { effects_enabled: true, segmenter_available: true, ..Default::default() };
    let mut h = classic_harness(two_mask_stack(Some(OTHER_MASK)), extra);
    h.run_steps(3);
    h.event(Event::PointerGone);
    h.run_steps(2);
    assert!(h.state().actions.is_empty());
    let expected = [
        format!("mask:{MASK}"),
        format!("mask:{OTHER_MASK}"),
        format!("maskName:{MASK}"),
        format!("maskName:{OTHER_MASK}"),
        format!("maskVisible:{OTHER_MASK}"),
        "icon:maskEffects".into(),
        "icon:maskOverlay".into(),
        "icon:maskOverlayAll".into(),
        format!("button:maskPlus:{OTHER_MASK}"),
        format!("button:maskMinus:{OTHER_MASK}"),
        "component:0".into(),
        "component:1".into(),
        "button:componentMenu0".into(),
        "button:componentMenu1".into(),
        "button:maskAddComp".into(),
        "button:maskSubComp".into(),
        "button:maskIntComp".into(),
        "button:maskInvert".into(),
        "icon:maskDelete".into(),
    ];
    for id in &expected {
        assert!(h.state().has(id), "missing classic stack locator {id}");
    }
    assert!(!h.state().has(&format!("maskVisible:{MASK}")), "a visible row's eye appears only under the pointer");

    click(&mut h, &format!("mask:{MASK}"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Select { photo: PHOTO, mask: MASK })]);

    click(&mut h, &format!("maskVisible:{OTHER_MASK}"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::ToggleVisible { photo: PHOTO, mask: OTHER_MASK })]);

    let sky_at = h.state().rect(&format!("mask:{MASK}")).center();
    h.event(Event::PointerMoved(sky_at));
    h.run_steps(2);
    assert!(h.state().has(&format!("maskVisible:{MASK}")), "hovering a visible row reveals its eye");
    click(&mut h, &format!("maskVisible:{MASK}"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::ToggleVisible { photo: PHOTO, mask: MASK })]);

    click(&mut h, "button:maskInvert");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Invert { photo: PHOTO, mask: OTHER_MASK })]);
    click(&mut h, "icon:maskDelete");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Delete { photo: PHOTO, mask: OTHER_MASK })]);
    click(&mut h, "icon:maskEffects");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::ToggleMaskEffects { photo: PHOTO })]);
    click(&mut h, "icon:maskOverlay");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::ToggleOverlay { photo: PHOTO })]);
    click(&mut h, "icon:maskOverlayAll");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::ToggleOverlayAll { photo: PHOTO })]);

    // Double-clicking a mask row asks the host to open its inline rename field.
    let sky_at = h.state().rect(&format!("mask:{MASK}")).center();
    double_click_at(&mut h, sky_at);
    let events = h.state_mut().take();
    assert!(
        events.contains(&MaskingEvent::Stack(StackAction::BeginRename { photo: PHOTO, mask: MASK, name: "Sky mask".into() })),
        "a double-click opens the mask's inline rename: {events:?}"
    );

    // The mask context menu offers rename, reorder, duplicate, visibility and deletion actions.
    h.event(Event::PointerGone);
    h.run_steps(2);
    secondary_click(&mut h, &format!("mask:{MASK}"));
    for key in ["rename", "duplicate", "duplicateInvert", "invert", "visible", "moveUp", "moveDown", "delete", "deleteAll"] {
        assert!(h.state().has(&format!("maskMenu:{key}")), "missing mask menu action {key}");
    }
    click(&mut h, "maskMenu:moveUp");
    assert!(h.state_mut().take().is_empty(), "the first mask cannot move up");
    click(&mut h, "maskMenu:rename");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::BeginRename { photo: PHOTO, mask: MASK, name: "Sky mask".into() })]);

    secondary_click(&mut h, &format!("mask:{MASK}"));
    click(&mut h, "maskMenu:moveDown");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Move { photo: PHOTO, mask: MASK, delta: 1 })]);
    secondary_click(&mut h, &format!("mask:{MASK}"));
    click(&mut h, "maskMenu:duplicateInvert");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Duplicate { photo: PHOTO, mask: MASK, invert: true })]);
    secondary_click(&mut h, &format!("mask:{MASK}"));
    click(&mut h, "maskMenu:deleteAll");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::DeleteAll { photo: PHOTO })]);
}

#[test]
fn classic_inline_rename_fields_commit_and_cancel() {
    let extra = ClassicUi { effects_enabled: true, segmenter_available: true, ..Default::default() };
    let mut h = classic_harness(two_mask_stack(Some(OTHER_MASK)), extra);
    h.run_steps(3);
    h.event(Event::PointerGone);
    h.run_steps(2);
    // Inline mask rename commits Return, discards Escape and keeps an unchanged name quiet.
    h.state_mut().extra.renaming_mask = Some((OTHER_MASK, "Subject mask".into()));
    h.run_steps(2);
    assert!(h.state().has(&format!("maskRename:{OTHER_MASK}")));
    overwrite_text(&mut h, &format!("maskRename:{OTHER_MASK}"), "Portrait");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Rename { photo: PHOTO, mask: OTHER_MASK, name: "Portrait".into() })]);
    assert!(h.state().extra.renaming_mask.is_none(), "Return closes the inline rename field");

    h.state_mut().extra.renaming_mask = Some((OTHER_MASK, "Subject mask".into()));
    h.run_steps(2);
    overwrite_text(&mut h, &format!("maskRename:{OTHER_MASK}"), "Discard");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "Escape cancels the inline mask rename");
    assert!(h.state().extra.renaming_mask.is_none());

    h.state_mut().extra.renaming_mask = Some((OTHER_MASK, "Subject mask".into()));
    h.run_steps(2);
    overwrite_text(&mut h, &format!("maskRename:{OTHER_MASK}"), "Subject mask");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "an unchanged mask name emits no edit");

    // Inline component rename scopes its edit to the live component target.
    h.state_mut().extra.renaming_component = Some((OTHER_MASK, 1, "Hair".into()));
    h.run_steps(2);
    assert!(h.state().has("componentRename:1"));
    overwrite_text(&mut h, "componentRename:1", "Strands");
    h.key_press(Key::Enter);
    h.run_steps(2);
    let target = h.state().model.component_target(OTHER_MASK, 1).unwrap();
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::RenameComponent { target, name: "Strands".into() })]);
    h.state_mut().extra.renaming_component = Some((OTHER_MASK, 1, "Hair".into()));
    h.run_steps(2);
    click(&mut h, "componentRename:1");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "an unchanged component name emits no edit");
    h.state_mut().extra.renaming_component = Some((OTHER_MASK, 1, "Hair".into()));
    h.run_steps(2);
    overwrite_text(&mut h, "componentRename:1", "Temporary");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "Escape cancels the inline component rename");
    assert!(h.state().extra.renaming_component.is_none());

    // Sizing and measurement passes publish no targets and never react to stale coordinates.
    let at = h.state().rect(&format!("mask:{MASK}")).center();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no classic stack locator");
        click_at(&mut h, at);
        assert!(h.state_mut().take().is_empty(), "{pass:?} cannot select a mask");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "speculative input is not replayed on the next real pass");

    h.state_mut().disabled = true;
    h.run_steps(2);
    click_at(&mut h, at);
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "a disabled classic stack emits nothing");
}

#[test]
fn classic_component_menus_pickers_and_stale_targets() {
    let extra = ClassicUi { effects_enabled: true, segmenter_available: true, ..Default::default() };
    let mut h = classic_harness(two_mask_stack(Some(OTHER_MASK)), extra);
    h.run_steps(3);
    h.event(Event::PointerGone);
    h.run_steps(2);
    let target0 = h.state().model.component_target(OTHER_MASK, 0).unwrap();
    let target1 = h.state().model.component_target(OTHER_MASK, 1).unwrap();
    let item = |component: usize, key: &str| format!("maskComponent:{OTHER_MASK}:{component}:{key}");

    click(&mut h, "button:componentMenu0");
    h.run_steps(2);
    for key in ["invert", "duplicate", "rename", "delete"] {
        assert!(h.state().has(&item(0, key)), "missing component menu action {key}");
    }
    assert!(!h.state().has(&item(0, "mode")), "the first component has no combine mode");
    click(&mut h, &item(0, "invert"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Component { target: target0, action: ComponentAction::Invert })]);

    h.run_steps(2);
    assert!(!h.state().has(&item(0, "invert")), "running an item closes the component popup");
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    assert!(h.state().has(&item(1, "mode")), "later components can change their combine mode");
    click(&mut h, &item(1, "duplicate"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Component { target: target1, action: ComponentAction::Duplicate })]);
    h.run_steps(2);
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    click(&mut h, &item(1, "rename"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::BeginComponentRename { target: target1, label: "Hair".into() })]);
    h.run_steps(2);
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    click(&mut h, &item(1, "delete"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Component { target: target1, action: ComponentAction::Delete })]);

    // The combine-mode submenu maps to one typed mode change on the captured component target.
    h.run_steps(2);
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    let mode_at = h.state().rect(&item(1, "mode")).center();
    h.event(Event::PointerMoved(mode_at));
    h.run_steps(3);
    assert!(h.state().has(&item(1, "subtract")), "the mode submenu lists the combine operations");
    click(&mut h, &item(1, "subtract"));
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Stack(StackAction::Component { target: target1, action: ComponentAction::Mode(MaskOp::Subtract) })]
    );

    // A captured (library, photo, revision, mask, component) target goes stale when the revision moves.
    h.run_steps(2);
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    let stale_at = h.state().rect(&item(1, "invert")).center();
    h.state_mut().model.revision += 1;
    h.run_steps(3);
    assert!(!h.state().has(&item(1, "invert")), "a stale component popup withdraws its actions");
    click_at(&mut h, stale_at);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty(), "a stale component popup cannot act on the revised component");

    let revised = h.state().model.component_target(OTHER_MASK, 1).unwrap();
    assert_ne!(revised, target1);
    for _ in 0..3 {
        h.key_press(Key::Escape);
        h.run_steps(3);
    }
    h.event(Event::PointerGone);
    h.run_steps(2);
    assert!(!h.state().has(&item(1, "invert")));
    click(&mut h, "button:componentMenu1");
    h.run_steps(3);
    click(&mut h, &item(1, "duplicate"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Component { target: revised, action: ComponentAction::Duplicate })]);
}

#[test]
fn classic_creation_menus_emit_scoped_actions() {
    let extra = ClassicUi { effects_enabled: true, segmenter_available: true, ..Default::default() };
    let mut h = classic_harness(two_mask_stack(Some(OTHER_MASK)), extra);
    h.run_steps(3);
    h.event(Event::PointerGone);
    h.run_steps(2);
    let item = |component: usize, key: &str| format!("maskComponent:{OTHER_MASK}:{component}:{key}");
    // Classic's Add, Subtract and Intersect menus map choices to creation actions.
    h.run_steps(2);
    click(&mut h, "button:maskAddComp");
    h.run_steps(2);
    for kind in ["sky", "linear", "brush", "object", "prompt"] {
        assert!(h.state().has(&format!("maskComp:add:{kind}")), "missing classic add choice {kind}");
    }
    click(&mut h, "maskComp:add:sky");
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Create(CreateAction::AddComponent {
            photo: PHOTO,
            op: MaskOp::Add,
            kind: CreateKind::Sky,
            part: None,
            surface: Surface::Classic,
        })]
    );
    if h.state().has("maskComp:add:sky") {
        click(&mut h, "button:maskAddComp");
        h.run_steps(2);
    }

    click(&mut h, &format!("button:maskMinus:{OTHER_MASK}"));
    h.run_steps(2);
    assert!(h.state().has("maskComp:subtract:brush"));
    click(&mut h, "maskComp:subtract:brush");
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Create(CreateAction::StartBrush { photo: PHOTO, new_mask: false, op: Some(MaskOp::Subtract), surface: Surface::Classic })]
    );
    if h.state().has("maskComp:subtract:brush") {
        click(&mut h, &format!("button:maskMinus:{OTHER_MASK}"));
        h.run_steps(2);
    }

    click(&mut h, "button:maskIntComp");
    h.run_steps(2);
    assert!(h.state().has("maskComp:intersect:sky"));
    assert!(!h.state().has("maskComp:intersect:brush"), "an intersection cannot add a brush component");
    click(&mut h, "maskComp:intersect:sky");
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Create(CreateAction::AddComponent {
            photo: PHOTO,
            op: MaskOp::Intersect,
            kind: CreateKind::Sky,
            part: None,
            surface: Surface::Classic,
        })]
    );
    if h.state().has("maskComp:intersect:sky") {
        click(&mut h, "button:maskIntComp");
        h.run_steps(2);
    }

    // A pointer-picked gradient draws on the canvas; keyboard picks fall through to the action path.
    click(&mut h, &format!("button:maskPlus:{OTHER_MASK}"));
    h.run_steps(2);
    click(&mut h, "maskComp:add:linear");
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Create(CreateAction::StartGradient {
            photo: PHOTO,
            kind: GradientKind::Linear,
            op: Some(MaskOp::Add),
            placement: GradientPlacement::Draw,
        })]
    );

    // A stale component popup is inert during measurement and ignores its old coordinates.
    if h.state().has("maskComp:add:linear") {
        click(&mut h, &format!("button:maskPlus:{OTHER_MASK}"));
        h.run_steps(2);
    }
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    let stale_at = h.state().rect(&item(1, "invert")).center();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no component menu locator");
        click_at(&mut h, stale_at);
        assert!(h.state_mut().take().is_empty(), "{pass:?} cannot activate a component menu item");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty());

    // Without a segmenter the Object and Describe component choices are absent.
    let extra = ClassicUi { effects_enabled: true, ..Default::default() };
    let mut h = classic_harness(two_mask_stack(Some(OTHER_MASK)), extra);
    h.run_steps(3);
    click(&mut h, "button:maskAddComp");
    h.run_steps(2);
    assert!(h.state().has("maskComp:add:sky"));
    assert!(!h.state().has("maskComp:add:object"));
    assert!(!h.state().has("maskComp:add:prompt"));
}

fn select_stack(stack: &mut MaskStack, id: u32) {
    stack.active_mask = Some(id);
    for layer in &mut stack.masks {
        layer.selected = layer.id == id;
    }
}

fn many_mask_stack(count: u32, active: u32) -> MaskStack {
    let masks = (1..=count)
        .map(|id| {
            mask_layer(
                id,
                &format!("Mask {id}"),
                true,
                id == active,
                MaskKind::Sky,
                "Sky",
                vec![component_row(id, 0, None, MaskKind::Sky, "Sky", MaskOp::Add)],
            )
        })
        .collect();
    MaskStack { photo: PHOTO, revision: 3, active_mask: Some(active), masks }
}

fn browser_stack() -> MaskStack {
    MaskStack {
        photo: PHOTO,
        revision: 11,
        active_mask: Some(OTHER_MASK),
        masks: vec![
            mask_layer(MASK, "Sky", true, false, MaskKind::Sky, "Sky", vec![component_row(MASK, 0, None, MaskKind::Sky, "Sky", MaskOp::Add)]),
            mask_layer(
                OTHER_MASK,
                "Subject",
                true,
                true,
                MaskKind::Subject,
                "Subject",
                vec![component_row(OTHER_MASK, 0, None, MaskKind::Subject, "Subject", MaskOp::Add)],
            ),
            mask_layer(
                7,
                "Gradient",
                false,
                false,
                MaskKind::Linear,
                "Linear Gradient",
                vec![component_row(7, 0, None, MaskKind::Linear, "Linear Gradient", MaskOp::Add)],
            ),
        ],
    }
}

fn component_stack() -> MaskStack {
    MaskStack {
        photo: PHOTO,
        revision: 11,
        active_mask: Some(OTHER_MASK),
        masks: vec![
            mask_layer(MASK, "Sky", true, false, MaskKind::Sky, "Sky", vec![component_row(MASK, 0, None, MaskKind::Sky, "Sky", MaskOp::Add)]),
            mask_layer(
                OTHER_MASK,
                "Subject",
                true,
                true,
                MaskKind::Subject,
                "Subject",
                vec![
                    component_row(OTHER_MASK, 0, None, MaskKind::Subject, "Subject", MaskOp::Add),
                    component_row(OTHER_MASK, 1, Some("Edge"), MaskKind::Brush, "Brush", MaskOp::Subtract),
                    component_row(OTHER_MASK, 2, None, MaskKind::Linear, "Linear Gradient", MaskOp::Intersect),
                ],
            ),
        ],
    }
}

struct BrowserUi {
    host: TestHost,
    renaming_mask: Option<(u32, String)>,
    renaming_component: Option<(u32, usize, String)>,
    describe: Option<DescribeDraft>,
    side: bool,
    workspace: bool,
    focused: Option<usize>,
    brush_active: bool,
    overlay: Option<Overlay>,
    people: Option<PeoplePicker>,
    textures: Vec<egui::TextureId>,
    highlight: Option<HighlightUi>,
    segmenter_available: bool,
    status: AiStatus,
    download: Option<DownloadStatus>,
}

impl Default for BrowserUi {
    fn default() -> Self {
        Self {
            host: TestHost::default(),
            renaming_mask: None,
            renaming_component: None,
            describe: None,
            side: false,
            workspace: true,
            focused: None,
            brush_active: false,
            overlay: None,
            people: None,
            textures: Vec::new(),
            highlight: None,
            segmenter_available: true,
            status: AiStatus::Idle,
            download: None,
        }
    }
}

fn browser_harness(stack: MaskStack, extra: BrowserUi) -> Harness<'static, View<MaskStack, MaskingEvent, BrowserUi>> {
    harness(vec2(380., 900.), View::new(stack, extra), |ui, s| {
        let pass = s.pass;
        let disabled = s.disabled;
        let stack = &s.model;
        let extra = &mut s.extra;
        let creation = CreationModel {
            photo: stack.photo,
            segmenter_available: extra.segmenter_available,
            workspace: extra.workspace,
            status: extra.status,
            download: extra.download,
        };
        let side = extra.side;
        let focused = extra.focused;
        let brush_active = extra.brush_active;
        let BrowserUi { host, renaming_mask, renaming_component, describe, overlay, people, textures, highlight, .. } = extra;
        let mut out = view::StackOut::default();
        run_pass(ui, pass, disabled, |ui| {
            let shown_people = people.as_ref().map(|model| (model, textures.as_slice()));
            let shown_highlight = highlight.as_ref().map(|view| view::HighlightView {
                model: &view.model,
                lo: view.lo,
                feather: view.feather,
                coverage: view.coverage,
                texture: view.texture,
                first_frame: view.first_frame,
            });
            out = view::workbench_browser(
                ui,
                view::WorkbenchBrowser {
                    stack,
                    creation: &creation,
                    adjustments: None,
                    radial: None,
                    overlay: overlay.as_ref(),
                    brush: None,
                    parts: &[],
                    side,
                    workspace: creation.workspace,
                    range: RangeUi::default(),
                    focused,
                    brush_active,
                    renaming_mask,
                    renaming_component,
                    describe,
                    people: shown_people,
                    highlight: shown_highlight,
                    host,
                },
                &Labels::default(),
            );
        });
        if let Some(view) = highlight.as_mut() {
            if let Some((lo, feather)) = out.highlight {
                view.lo = lo;
                view.feather = feather;
            }
            view.first_frame = false;
            view.returned |= ui.ctx().data(|data| data.get_temp::<bool>(egui::Id::unique("mask-highlight-return-to-picker"))).unwrap_or(false);
        }
        s.actions.extend(out.stack.into_iter().map(MaskingEvent::Stack));
        s.actions.extend(out.create.into_iter().map(MaskingEvent::Create));
        s.actions.extend(out.overlay.into_iter().map(MaskingEvent::Overlay));
    })
}

#[test]
fn workbench_browser_reveals_selected_mask_and_measures_purely() {
    let mut extra = BrowserUi::default();
    extra.host.texture = Some((egui::TextureId::User(7), vec2(44., 31.)));
    let mut h = browser_harness(many_mask_stack(14, 14), extra);
    h.run_steps(4);
    assert!(h.state().hit("mask:14").interact_rect.is_positive(), "the selected mask scrolls into the browser's viewport");
    assert!(!h.state().hit("mask:1").interact_rect.is_positive(), "an off-screen row stays clipped");
    assert!(h.state().extra.host.matte.contains(&14), "the visible selected row asks the host for its matte preview");
    assert!(h.state().has("maskName:14"));
    assert!(h.state().has("icon:layerEye:14"));
    assert!(h.state().has("icon:maskMenu:14"));

    // Changing the active mask reveals its own row instead.
    h.state_mut().extra.host.matte.clear();
    select_stack(&mut h.state_mut().model, 1);
    h.run_steps(4);
    assert!(h.state().hit("mask:1").interact_rect.is_positive(), "changing selection scrolls the new mask into the viewport");
    assert!(!h.state().hit("mask:14").interact_rect.is_positive());
    assert!(h.state().extra.host.matte.contains(&1));

    // Measurement passes publish no targets and never ask for a matte texture.
    let matte_before = h.state().extra.host.matte.len();
    let at = h.state().rect("mask:1").center();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no browser locator");
        assert!(h.state_mut().take().is_empty(), "{pass:?} emits no browser action");
        assert_eq!(h.state().extra.host.matte.len(), matte_before, "{pass:?} must not evaluate matte previews");
        click_at(&mut h, at);
        assert!(h.state_mut().take().is_empty(), "{pass:?} cannot select a mask");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty());
}

#[test]
fn workbench_browser_rows_eye_menus_rename_and_overlay_strip_emit_actions() {
    let extra = BrowserUi {
        side: true,
        overlay: Some(overlay()),
        host: TestHost { texture: Some((egui::TextureId::User(7), vec2(44., 31.))), ..Default::default() },
        ..Default::default()
    };
    let mut h = browser_harness(browser_stack(), extra);
    h.run_steps(3);
    h.event(Event::PointerGone);
    h.run_steps(2);
    for id in [
        "mask:5",
        "mask:6",
        "mask:7",
        "maskName:6",
        "maskVisible:5",
        "icon:layerEye:5",
        "icon:maskMenu:6",
        "icon:maskOverlay",
        "icon:maskOverlayAll",
        "check:maskPins",
        "button:maskCreate",
    ] {
        assert!(h.state().has(id), "missing workbench browser locator {id}");
    }
    for mask in [MASK, OTHER_MASK, 7] {
        assert!(h.state().extra.host.matte.contains(&mask), "every visible browser row asks for its matte preview: {mask}");
    }

    click(&mut h, &format!("mask:{MASK}"));
    let events = h.state_mut().take();
    assert!(events.contains(&MaskingEvent::Stack(StackAction::Select { photo: PHOTO, mask: MASK })));
    assert!(events.contains(&MaskingEvent::Stack(StackAction::ClearFocus { photo: PHOTO })));
    click(&mut h, &format!("mask:{OTHER_MASK}"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::ClearFocus { photo: PHOTO })]);
    click(&mut h, &format!("icon:layerEye:{MASK}"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::ToggleVisible { photo: PHOTO, mask: MASK })]);

    // The row's options button opens the mask menu; running an item emits its action.
    click(&mut h, &format!("icon:maskMenu:{OTHER_MASK}"));
    h.run_steps(2);
    for key in ["duplicate", "duplicateInvert", "invert", "visible", "moveUp", "moveDown", "rename", "delete", "deleteAll"] {
        assert!(h.state().has(&format!("maskMenu:{key}")), "missing browser mask menu item {key}");
    }
    click(&mut h, "maskMenu:invert");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Invert { photo: PHOTO, mask: OTHER_MASK })]);

    // Clicking the bottom overlay strip's eye toggles the overlay for the photo.
    h.event(Event::PointerGone);
    h.run_steps(2);
    click(&mut h, "icon:maskOverlay");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Overlay(OverlayAction::SetShown { photo: PHOTO, show: false })]);

    // Inline mask rename commits Return and discards Escape.
    h.state_mut().extra.renaming_mask = Some((OTHER_MASK, "Subject".into()));
    h.run_steps(2);
    assert!(h.state().has(&format!("maskRename:{OTHER_MASK}")));
    overwrite_text(&mut h, &format!("maskRename:{OTHER_MASK}"), "Portrait");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Rename { photo: PHOTO, mask: OTHER_MASK, name: "Portrait".into() })]);
    h.state_mut().extra.renaming_mask = Some((OTHER_MASK, "Subject".into()));
    h.run_steps(2);
    overwrite_text(&mut h, &format!("maskRename:{OTHER_MASK}"), "Discard");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty());
    assert!(h.state().extra.renaming_mask.is_none());

    // Inline component rename in the component bar is scoped to the live target.
    h.state_mut().extra.renaming_component = Some((OTHER_MASK, 0, "Subject".into()));
    h.run_steps(2);
    assert!(h.state().has("componentRename:0"));
    overwrite_text(&mut h, "componentRename:0", "Person");
    h.key_press(Key::Enter);
    h.run_steps(2);
    let target = h.state().model.component_target(OTHER_MASK, 0).unwrap();
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::RenameComponent { target, name: "Person".into() })]);

    // The non-side browser draws the same compact strip inline.
    h.state_mut().extra.side = false;
    h.state_mut().extra.overlay = Some(overlay());
    h.run_steps(2);
    for id in ["icon:maskOverlay", "button:maskOverlayColor", "icon:overlaySettings", "icon:maskOverlayAll", "check:maskPins"] {
        assert!(h.state().has(id), "missing inline compact overlay locator {id}");
    }

    let matte_before = h.state().extra.host.matte.len();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no browser/overlay locator");
        assert_eq!(h.state().extra.host.matte.len(), matte_before);
        assert!(h.state_mut().take().is_empty());
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty());
}

#[test]
fn workbench_component_bar_previews_focuses_and_menu_actions_guard_targets() {
    let extra = BrowserUi { focused: Some(1), ..Default::default() };
    let mut h = browser_harness(component_stack(), extra);
    h.run_steps(3);
    h.event(Event::PointerGone);
    h.run_steps(2);
    for id in [
        "button:maskWhole".into(),
        "component:0".into(),
        "component:1".into(),
        "component:2".into(),
        "button:componentMenu1".into(),
        "button:maskAddComp".into(),
        "button:maskSubComp".into(),
        "button:maskIntComp".into(),
        format!("button:maskPlus:{OTHER_MASK}"),
        format!("button:maskMinus:{OTHER_MASK}"),
    ] {
        assert!(h.state().has(&id), "missing component bar locator {id}");
    }

    click(&mut h, "button:maskWhole");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::ClearFocus { photo: PHOTO })]);
    click(&mut h, "component:0");
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Stack(StackAction::FocusComponent { photo: PHOTO, mask: OTHER_MASK, component: 0, kind: MaskKind::Subject })]
    );
    click(&mut h, "component:1");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::ClearFocus { photo: PHOTO })]);

    // Hovering and focusing a component both raise the host's preview signal.
    let component_at = h.state().rect("component:2").center();
    h.event(Event::PointerMoved(component_at));
    h.run_steps(3);
    assert!(
        h.state().extra.host.previews.iter().any(|(mask, index, name)| { *mask == OTHER_MASK && *index == 2 && name.contains("Linear") }),
        "hovering a component asks the host to preview it: {:?}",
        h.state().extra.host.previews
    );
    assert!(h.state().extra.host.hovers.contains(&OTHER_MASK));
    h.event(Event::PointerGone);
    h.run_steps(2);
    let previewed = h.state().extra.host.previews.len();
    tab_to(&mut h, "component:2");
    h.run_steps(2);
    assert!(h.state().extra.host.previews.len() > previewed, "keyboard focus also previews the focused component");
    let component_id = h.state().hit("component:2").id;
    h.ctx.memory_mut(|memory| memory.surrender_focus(component_id));
    h.run_steps(2);

    let target1 = h.state().model.component_target(OTHER_MASK, 1).unwrap();
    let item = |component: usize, key: &str| format!("maskComponent:{OTHER_MASK}:{component}:{key}");
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    for key in ["invert", "duplicate", "mode", "rename", "delete"] {
        assert!(h.state().has(&item(1, key)), "missing component popup item {key}");
    }
    click(&mut h, &item(1, "invert"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Component { target: target1, action: ComponentAction::Invert })]);
    h.run_steps(2);
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    click(&mut h, &item(1, "rename"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::BeginComponentRename { target: target1, label: "Edge".into() })]);
    h.run_steps(2);
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    click(&mut h, &item(1, "delete"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Component { target: target1, action: ComponentAction::Delete })]);

    h.run_steps(2);
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    let mode_at = h.state().rect(&item(1, "mode")).center();
    h.event(Event::PointerMoved(mode_at));
    h.run_steps(3);
    assert!(h.state().has(&item(1, "subtract")));
    click(&mut h, &item(1, "subtract"));
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Stack(StackAction::Component { target: target1, action: ComponentAction::Mode(MaskOp::Subtract) })]
    );

    // A revision change withdraws every captured popup action; Escape dismisses and a fresh open targets revision 12.
    h.run_steps(2);
    click(&mut h, "button:componentMenu1");
    h.run_steps(2);
    assert!(h.state().has(&item(1, "invert")));
    h.state_mut().model.revision += 1;
    h.run_steps(3);
    assert!(!h.state().has(&item(1, "invert")));
    assert!(h.state_mut().take().is_empty(), "a stale component row cannot act on the replacement revision");
    for _ in 0..3 {
        h.key_press(Key::Escape);
        h.run_steps(3);
    }
    h.event(Event::PointerGone);
    h.run_steps(2);
    let fresh = h.state().model.component_target(OTHER_MASK, 1).unwrap();
    assert_ne!(fresh, target1);
    click(&mut h, "button:componentMenu1");
    h.run_steps(3);
    click(&mut h, &item(1, "duplicate"));
    assert_eq!(h.state_mut().take(), [MaskingEvent::Stack(StackAction::Component { target: fresh, action: ComponentAction::Duplicate })]);
}

#[test]
fn workbench_component_pickers_emit_workspace_actions() {
    let extra = BrowserUi { focused: Some(1), ..Default::default() };
    let mut h = browser_harness(component_stack(), extra);
    h.run_steps(3);
    h.event(Event::PointerGone);
    h.run_steps(2);
    // The opener pickers emit workspace-scoped component creation requests.
    click(&mut h, "button:maskAddComp");
    h.run_steps(2);
    for kind in ["linear", "highlights", "people", "prompt"] {
        assert!(h.state().has(&format!("maskComp:add:{kind}")), "missing workspace add choice {kind}");
    }
    click(&mut h, "maskComp:add:highlights");
    assert_eq!(h.state_mut().take(), [MaskingEvent::Create(CreateAction::BeginHighlights { photo: PHOTO, op: Combine::Add })]);
    click(&mut h, "button:maskSubComp");
    h.run_steps(2);
    click(&mut h, "maskComp:subtract:brush");
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Create(CreateAction::StartBrush { photo: PHOTO, new_mask: false, op: Some(MaskOp::Subtract), surface: Surface::Workspace })]
    );
    click(&mut h, "button:maskIntComp");
    h.run_steps(2);
    click(&mut h, "maskComp:intersect:linear");
    assert_eq!(
        h.state_mut().take(),
        [MaskingEvent::Create(CreateAction::AddComponent {
            photo: PHOTO,
            op: MaskOp::Intersect,
            kind: CreateKind::Linear,
            part: None,
            surface: Surface::Workspace,
        })]
    );

    let matte_before = h.state().extra.host.matte.len();
    let previews_before = h.state().extra.host.previews.len();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} publishes no component bar locator");
        assert!(h.state_mut().take().is_empty());
        assert_eq!(h.state().extra.host.matte.len(), matte_before);
        assert_eq!(h.state().extra.host.previews.len(), previews_before);
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(h.state_mut().take().is_empty());
}
