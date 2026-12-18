//! Independent Masking parameter views: display models in, typed actions and no engine.
use super::import_forms::setup;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2, accesskit::Role, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::Input,
    masking::{
        AdjustmentAction, AdjustmentField, AdjustmentScalar, Adjustments, Brush, BrushAction, BrushField, BrushOwner, Component, ComponentField,
        ComponentShape, EditEvent, EditTarget, LocalField, MaskTitle, OVERLAY_COLORS, Overlay, OverlayAction, OverlayMode, RangeEvent, RangeUi,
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
    let mut h = harness(vec2(460., 1400.), View::<_, AdjustmentAction>::new(model, ()), move |ui, s| {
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
