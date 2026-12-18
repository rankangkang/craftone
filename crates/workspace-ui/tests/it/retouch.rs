//! Headless workspace-ui coverage for Crop/Geometry, Remove, Red Eye and Tool Overlay.
//! These tests use only workspace-api models and the independent views.
use super::import_forms::setup;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, UiBuilder, Vec2, pos2, vec2};
use egui_kittest::Harness;
use lightcraft_workspace_api::{
    PhotoRef,
    crop::{self as crop_api, Action as CropAction, AspectValue, Crop, CropGeometry, CropOverlay, CropStyle, Upright},
    edit::{EditPhase, Slider, SliderSpec, SpotField},
    red_eye::{self as eye_api, Action as EyeAction, Field as EyeField, Owner as EyeOwner, Selected as EyeSelected},
    remove::{
        self as remove_api, Action as RemoveAction, FEATHER_SPEC, Mode as RemoveMode, OPACITY_SPEC, SIZE_SPEC, SelectedSpot, SpotMode, THRESHOLD_SPEC,
    },
    tool_overlay::{Action as OverlayAction, Mode as OverlayMode, Options as OverlayOptions},
};
use lightcraft_workspace_ui::{
    crop as crop_view,
    labels::Labels,
    red_eye as eye_view,
    registry::{self, WidgetHit},
    remove as remove_view, slider, tool_overlay as overlay_view,
};

const PHOTO: PhotoRef = PhotoRef { library: 77, id: 9 };
const OTHER_PHOTO: PhotoRef = PhotoRef { library: 77, id: 10 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Real,
    Sizing,
    Measure,
}

struct Probe {
    pass: Pass,
    disabled: bool,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
    egui_focus: Option<egui::Id>,
    escape: bool,
}

impl Probe {
    fn new() -> Self {
        Self { pass: Pass::Real, disabled: false, rects: vec![], hits: vec![], egui_focus: None, escape: false }
    }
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
        self.hits
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, hit)| *hit)
            .unwrap_or_else(|| panic!("missing hit {id}; have {:?}", self.hits.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }
}

trait Recorded {
    fn probe(&self) -> &Probe;
}

fn run_view(ui: &mut egui::Ui, probe: &mut Probe, draw: impl FnOnce(&mut egui::Ui)) {
    let _ = registry::take_registries(ui.ctx());
    match probe.pass {
        Pass::Real => {
            if probe.disabled {
                ui.add_enabled_ui(false, draw);
            } else {
                draw(ui);
            }
        }
        Pass::Sizing => {
            let mut child = ui.new_child(UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            if probe.disabled {
                child.add_enabled_ui(false, draw);
            } else {
                draw(&mut child);
            }
        }
        Pass::Measure => {
            let ctx = ui.ctx().clone();
            craft::ui::runtime::measure::run(&ctx, || {
                if probe.disabled {
                    ui.add_enabled_ui(false, draw);
                } else {
                    draw(ui);
                }
            });
        }
    }
    let (rects, hits) = registry::take_registries(ui.ctx());
    probe.rects = rects;
    probe.hits = hits;
    probe.egui_focus = ui.ctx().memory(|memory| memory.focused());
    probe.escape = registry::escape_taken(ui.ctx());
}

fn harness<State: 'static>(size: Vec2, state: State, draw: fn(&mut egui::Ui, &mut State)) -> Harness<'static, State> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(size).with_step_dt(1.0 / 60.0).build_ui_state(
        move |ui, state: &mut State| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| draw(ui, state));
        },
        state,
    )
}

fn pointer_button<State: Recorded>(h: &mut Harness<'_, State>, at: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click_at<State: Recorded>(h: &mut Harness<'_, State>, at: Pos2) {
    pointer_button(h, at, true);
    pointer_button(h, at, false);
    h.run_steps(1);
}

fn click<State: Recorded>(h: &mut Harness<'_, State>, id: &str) {
    let at = h.state().probe().rect(id).center();
    click_at(h, at);
}

fn select_all<State: Recorded>(h: &mut Harness<'_, State>) {
    h.key_press_modifiers(Modifiers { ctrl: true, command: true, ..Default::default() }, Key::A);
    h.run_steps(2);
}

fn replace_text<State: Recorded>(h: &mut Harness<'_, State>, id: &str, text: &str) {
    click(h, id);
    h.run_steps(3);
    select_all(h);
    h.event(Event::Text(text.to_owned()));
    h.run_steps(2);
}

fn type_and_enter<State: Recorded>(h: &mut Harness<'_, State>, id: &str, text: &str) {
    replace_text(h, id, text);
    h.key_press(Key::Enter);
    h.run_steps(3);
}

fn escape_down<State: Recorded>(h: &mut Harness<'_, State>) {
    h.event(Event::Key { key: Key::Escape, physical_key: Some(Key::Escape), pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

fn escape_up<State: Recorded>(h: &mut Harness<'_, State>) {
    h.event(Event::Key { key: Key::Escape, physical_key: Some(Key::Escape), pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

fn take<T: Default>(slot: &mut T) -> T {
    std::mem::take(slot)
}

fn angle_slider(value: f64) -> Slider {
    SliderSpec { id: "crop.angle", label: "Straighten", min: -45.0, max: 45.0, default: 0.0, step: 0.01, decimals: 2 }.slider(value, true)
}

fn crop_model() -> Crop {
    Crop {
        photo: PHOTO,
        revision: 3,
        active: true,
        aspect: None,
        aspect_label: "Free".into(),
        size: Some("6000 × 4000".into()),
        flip_h: false,
        flip_v: false,
        angle: angle_slider(0.0),
        geometry: CropGeometry { rect: [0.1, 0.2, 0.9, 0.8], angle: 0.0 },
        straighten_active: false,
        overlay: CropOverlay::Thirds,
        overlay_orientation: 0,
        style: CropStyle::Photoshop,
        upright: Upright::Off,
        guides: 0,
        drawing_guides: false,
        constrain_crop: false,
        geometry_rows: vec![
            SliderSpec { id: "geometry.vertical", label: "Vertical", min: -100.0, max: 100.0, default: 0.0, step: 1.0, decimals: 0 }
                .slider(0.0, true),
            SliderSpec { id: "geometry.horizontal", label: "Horizontal", min: -100.0, max: 100.0, default: 0.0, step: 1.0, decimals: 0 }
                .slider(0.0, true),
            SliderSpec { id: "geometry.rotate", label: "Rotate", min: -10.0, max: 10.0, default: 0.0, step: 0.1, decimals: 1 }.slider(0.0, true),
            SliderSpec { id: "geometry.aspect", label: "Aspect", min: -100.0, max: 100.0, default: 0.0, step: 1.0, decimals: 0 }.slider(0.0, true),
            SliderSpec { id: "geometry.scale", label: "Scale", min: 50.0, max: 150.0, default: 100.0, step: 1.0, decimals: 0 }.slider(100.0, true),
            SliderSpec { id: "geometry.offsetX", label: "Offset X", min: -100.0, max: 100.0, default: 0.0, step: 0.1, decimals: 1 }.slider(0.0, true),
            SliderSpec { id: "geometry.offsetY", label: "Offset Y", min: -100.0, max: 100.0, default: 0.0, step: 0.1, decimals: 1 }.slider(0.0, true),
        ],
    }
}

fn remove_model() -> remove_api::Remove {
    remove_api::Remove {
        photo: PHOTO,
        revision: 4,
        active: true,
        mode: RemoveMode::Heal,
        spots: 2,
        selected: Some(SelectedSpot { index: 1, count: 2, mode: SpotMode::Heal, size: 0.02, feather: 37.0, opacity: 91.0 }),
        size: SIZE_SPEC.slider(20.0, true),
        feather: FEATHER_SPEC.slider(37.0, true),
        opacity: OPACITY_SPEC.slider(91.0, true),
        visualize_spots: false,
        threshold: THRESHOLD_SPEC.slider(50.0, false),
        overlay: OverlayOptions { owner: Some(PHOTO), masking: false, mask_pins: true, mode: OverlayMode::Auto },
    }
}

fn eye_slider(id: &'static str, label: &'static str, value: f64, control: &str) -> Slider {
    let mut slider = SliderSpec { id, label, min: 0.0, max: 100.0, default: 50.0, step: 1.0, decimals: 0 }.slider(value, true);
    slider.control = Some(control.to_owned());
    slider
}

fn red_eye_model(pet: bool, index: usize) -> eye_api::RedEye {
    eye_api::RedEye {
        photo: PHOTO,
        revision: 5,
        active: true,
        pet_mode: pet,
        count: 2,
        selected: Some(EyeSelected {
            owner: EyeOwner { photo: PHOTO, index, count: 2, geometry: [1, 2, 3, 4], pet },
            catchlight: false,
            pupil: eye_slider("redEye.pupilSize", "Pupil Size", 50.0, &format!("redEye.{index}.pupilSize")),
            darken: eye_slider("redEye.darken", "Darken", 50.0, &format!("redEye.{index}.darken")),
        }),
    }
}

// ------------------------------------------------------------------ Aspect picker

struct AspectState {
    owner: u64,
    current: String,
    enabled: bool,
    picked: Vec<AspectValue>,
    probe: Probe,
}
impl Recorded for AspectState {
    fn probe(&self) -> &Probe {
        &self.probe
    }
}
fn draw_aspect(ui: &mut egui::Ui, state: &mut AspectState) {
    let AspectState { owner, current, enabled, picked, probe } = state;
    run_view(ui, probe, |ui| {
        ui.set_width(320.0);
        if let Some(value) = crop_view::aspect_picker(ui, *owner, current, *enabled, &Labels::default()) {
            picked.push(value);
        }
    });
}

#[test]
fn aspect_picker_presets_custom_bounds_escape_disabled_and_outside_dismissal() {
    let mut h = harness(
        vec2(380.0, 520.0),
        AspectState { owner: PHOTO.id, current: "Free".into(), enabled: true, picked: vec![], probe: Probe::new() },
        draw_aspect,
    );
    h.run_steps(3);

    click(&mut h, "dropdown:cropAspect");
    assert!(h.state().probe.has("button:cropAspect-16x9") && h.state().probe.has("button:cropAspect-free"));
    click(&mut h, "button:cropAspect-16x9");
    assert_eq!(h.state().picked.last(), Some(&AspectValue::Preset("16x9")));
    assert!(!h.state().probe.has("button:cropAspect-16x9"), "a valid preset closes the picker");

    h.state_mut().picked.clear();
    click(&mut h, "dropdown:cropAspect");
    click(&mut h, "button:cropAspect-free");
    assert_eq!(h.state().picked.last(), Some(&AspectValue::Free));
    assert!(!h.state().probe.has("button:cropAspect-free"));

    h.state_mut().picked.clear();
    click(&mut h, "dropdown:cropAspect");
    click(&mut h, "button:cropAspect-original");
    assert_eq!(h.state().picked.last(), Some(&AspectValue::Original));
    assert!(!h.state().probe.has("button:cropAspect-original"));

    h.state_mut().picked.clear();
    click(&mut h, "dropdown:cropAspect");
    replace_text(&mut h, "field:cropCustomW", "3");
    replace_text(&mut h, "field:cropCustomH", "2");
    click(&mut h, "button:cropCustomApply");
    assert_eq!(h.state().picked.last(), Some(&AspectValue::Custom { width: 3.0, height: 2.0 }));
    assert!(!h.state().probe.has("button:cropCustomApply"));

    h.state_mut().picked.clear();
    click(&mut h, "dropdown:cropAspect");
    replace_text(&mut h, "field:cropCustomW", "5");
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(h.state().picked.is_empty(), "leaving a custom field by Tab never applies the draft");
    assert!(h.state().probe.has("button:cropCustomApply"), "blur keeps the custom popover open for an explicit Apply");

    h.state_mut().picked.clear();
    replace_text(&mut h, "field:cropCustomW", "21");
    replace_text(&mut h, "field:cropCustomH", "1");
    click(&mut h, "button:cropCustomApply");
    assert!(h.state().picked.is_empty(), "a custom ratio beyond 20:1 is inert");
    assert!(h.state().probe.has("button:cropCustomApply"), "invalid input keeps the picker open");

    let old_owner = h.state().probe.hit("button:cropCustomApply").id;
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!h.state().probe.has("button:cropCustomApply"), "Escape dismisses without a pick");
    assert!(!h.state().probe.egui_focus.is_some_and(|id| id == old_owner));
    assert!(h.state().picked.is_empty());

    click(&mut h, "dropdown:cropAspect");
    assert!(h.state().probe.has("button:cropAspect-16x9"));
    click_at(&mut h, pos2(5.0, 5.0));
    h.run_steps(2);
    assert!(!h.state().probe.has("button:cropAspect-16x9"), "an outside press dismisses without a pick");
    assert!(h.state().picked.is_empty());

    h.state_mut().enabled = false;
    h.run_steps(2);
    assert!(!h.state().probe.hit("dropdown:cropAspect").enabled);
    click(&mut h, "dropdown:cropAspect");
    assert!(!h.state().probe.has("button:cropAspect-16x9"), "a disabled aspect picker cannot open");
    assert!(h.state().picked.is_empty());

    // Sizing and measurement passes never publish targets or consume edits.
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().enabled = true;
        h.state_mut().probe.pass = pass;
        h.run_steps(2);
        assert!(h.state().probe.rects.is_empty() && h.state().probe.hits.is_empty(), "{pass:?} must stay pure");
        assert!(h.state().picked.is_empty());
    }
}

// ------------------------------------------------------------------ Crop/Geometry

struct CropState {
    model: Crop,
    interaction: crop_view::Interaction,
    actions: Vec<CropAction>,
    probe: Probe,
}
impl Recorded for CropState {
    fn probe(&self) -> &Probe {
        &self.probe
    }
}
fn draw_crop(ui: &mut egui::Ui, state: &mut CropState) {
    let CropState { model, interaction, actions, probe } = state;
    let mut next = *interaction;
    run_view(ui, probe, |ui| {
        ui.set_width(360.0);
        let out = crop_view::panel_view(ui, model, next, slider::Context::default(), &Labels::default());
        actions.extend(out.actions);
        next = out.interaction;
    });
    *interaction = next;
}

fn straighten(actions: &[CropAction]) -> Vec<crop_api::CropEdit> {
    actions
        .iter()
        .filter_map(|action| match action {
            CropAction::Straighten(edit) => Some(*edit),
            _ => None,
        })
        .collect()
}

#[test]
fn crop_angle_field_scrubs_typed_commits_and_cancels_with_geometry_ownership() {
    let mut h = harness(
        vec2(360.0, 900.0),
        CropState { model: crop_model(), interaction: Default::default(), actions: vec![], probe: Probe::new() },
        draw_crop,
    );
    h.run_steps(3);
    let field = h.state().probe.rect("cropAngleField");
    let at = field.center();

    // Scrub: one continuous drag keeps the crop geometry it began with on every live event.
    h.event(Event::PointerMoved(at));
    h.run_steps(2);
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.event(Event::PointerMoved(at + vec2(50.0, 0.0)));
    h.run_steps(3);
    let edits = straighten(&h.state().actions);
    assert!(edits.iter().any(|edit| edit.phase == EditPhase::Begin && edit.field), "a scrub begins a real interaction: {edits:?}");
    let live = edits.iter().find(|edit| edit.phase == EditPhase::Live).expect("a scrub emits live updates");
    assert_eq!(live.from, Some(crop_model().geometry), "live scrub steps carry the starting geometry");
    assert!(live.field);
    assert!(h.state().interaction.angle_owned && h.state().interaction.angle_field);
    assert_eq!(h.state().interaction.angle_from, Some(crop_model().geometry));

    h.event(Event::PointerButton { pos: at + vec2(50.0, 0.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    let commit = straighten(&h.state().actions)
        .into_iter()
        .rfind(|edit| matches!(edit.phase, EditPhase::Commit | EditPhase::End))
        .expect("releasing a scrub commits or ends its interaction");
    assert!(commit.field && commit.phase == EditPhase::Commit, "a changed scrub commits: {commit:?}");
    assert_eq!(commit.from, Some(crop_model().geometry), "the commit still carries the starting crop");
    assert!(!h.state().interaction.angle_owned && h.state().interaction.angle_from.is_none());

    // Typed angle: no held scrub, so the exact value is a one-shot Direct edit with no from.
    h.state_mut().actions.clear();
    type_and_enter(&mut h, "cropAngleField", "2.5");
    let typed = straighten(&h.state().actions);
    assert_eq!(typed.len(), 1, "typing applies once on Return: {typed:?}");
    assert_eq!((typed[0].phase, typed[0].value, typed[0].field, typed[0].from), (EditPhase::Direct, 2.5, true, None));
    assert!(!h.state().interaction.angle_owned);

    // Typed Escape restores the value, takes Escape, and gives up focus without editing.
    h.state_mut().actions.clear();
    click(&mut h, "cropAngleField");
    h.run_steps(3);
    select_all(&mut h);
    h.event(Event::Text("3.5".into()));
    h.run_steps(2);
    h.state_mut().actions.clear();
    escape_down(&mut h);
    assert!(straighten(&h.state().actions).is_empty(), "Escape while typing must not apply a half-typed angle");
    assert!(h.state().probe.escape, "the field consumes Escape before the crop tool");
    assert_ne!(h.state().probe.egui_focus, Some(h.state().probe.hit("cropAngleField").id));
    escape_up(&mut h);
    h.run_steps(1);

    // Escape during a held scrub cancels the owned interaction and carries the starting crop.
    let at = h.state().probe.rect("cropAngleField").center();
    h.event(Event::PointerMoved(at));
    h.run_steps(2);
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.event(Event::PointerMoved(at + vec2(40.0, 0.0)));
    h.run_steps(3);
    h.state_mut().actions.clear();
    escape_down(&mut h);
    let cancel = straighten(&h.state().actions);
    assert_eq!(cancel.len(), 1, "Escape during a scrub cancels exactly once: {cancel:?}");
    assert_eq!((cancel[0].phase, cancel[0].field, cancel[0].from), (EditPhase::Cancel, true, Some(crop_model().geometry)));
    assert!(h.state().probe.escape, "scrub Escape is taken by the exact-angle field");
    assert!(!h.state().interaction.angle_owned && h.state().interaction.angle_from.is_none());
    escape_up(&mut h);
    h.event(Event::PointerButton { pos: at + vec2(40.0, 0.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.state_mut().actions.clear();
    h.run_steps(2);
    assert!(straighten(&h.state().actions).is_empty(), "the release after a cancelled scrub is inert");
}

#[test]
fn crop_overlay_style_upright_guides_constrain_and_geometry_rows_emit_typed_actions() {
    let mut model = crop_model();
    model.overlay = CropOverlay::Triangle;
    model.upright = Upright::Guided;
    model.guides = 2;
    let mut h = harness(vec2(360.0, 1400.0), CropState { model, interaction: Default::default(), actions: vec![], probe: Probe::new() }, draw_crop);
    h.run_steps(3);

    click(&mut h, "button:cropLock");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::Aspect { photo: PHOTO, aspect: AspectValue::Toggle }]);
    click(&mut h, "button:cropRotateLeft");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::RotateLeft { photo: PHOTO }]);
    click(&mut h, "button:cropRotateRight");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::RotateRight { photo: PHOTO }]);
    click(&mut h, "button:cropFlipH");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::FlipHorizontal { photo: PHOTO }]);
    click(&mut h, "button:cropFlipV");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::FlipVertical { photo: PHOTO }]);
    click(&mut h, "button:cropSwapAspect");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::SwapAspect { photo: PHOTO }]);
    click(&mut h, "button:cropReset");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::Reset { photo: PHOTO }]);
    click(&mut h, "button:straightenTool");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::ToggleStraightenTool { photo: PHOTO, active: true }]);
    click(&mut h, "button:straightenAuto");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::AutoStraighten { photo: PHOTO }]);

    click(&mut h, "dropdown:cropOverlay");
    assert!(h.state().probe.has("cropOverlay:spiral"));
    click(&mut h, "cropOverlay:spiral");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::SetOverlay { photo: PHOTO, overlay: CropOverlay::Spiral }]);
    click(&mut h, "button:cropOverlayOrient");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::FlipOverlay { photo: PHOTO }]);
    click(&mut h, "button:cropStyle-lightroom");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::SetStyle { photo: PHOTO, style: CropStyle::Lightroom }]);

    click(&mut h, "dropdown:upright");
    assert!(h.state().probe.has("upright:vertical"));
    click(&mut h, "upright:vertical");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::SetUpright { photo: PHOTO, mode: Upright::Vertical }]);
    click(&mut h, "button:uprightDraw");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::ToggleGuides { photo: PHOTO, drawing: true }]);
    click(&mut h, "button:uprightClear");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::ClearGuides { photo: PHOTO }]);
    assert!(!h.state().probe.has("button:uprightUpdate"), "Update is not offered while Guided");

    click(&mut h, "check:crop.constrain");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::SetConstrainCrop { photo: PHOTO, on: true }]);

    type_and_enter(&mut h, "sliderValue:geometry.vertical", "25");
    let geometry = take(&mut h.state_mut().actions);
    assert_eq!(geometry.len(), 1, "{geometry:?}");
    match &geometry[0] {
        CropAction::Geometry(edit) => {
            assert_eq!((edit.photo, edit.control, edit.phase, edit.value), (PHOTO, crop_api::GeometryControl::Vertical, EditPhase::Set, 25.0));
        }
        other => panic!("expected a geometry edit, got {other:?}"),
    }

    h.state_mut().model.upright = Upright::Auto;
    h.run_steps(2);
    click(&mut h, "button:uprightUpdate");
    assert_eq!(take(&mut h.state_mut().actions), vec![CropAction::UpdateUpright { photo: PHOTO }]);
}

// ------------------------------------------------------------------ Remove

struct RemoveState {
    model: remove_api::Remove,
    actions: Vec<RemoveAction>,
    cancel: Vec<String>,
    probe: Probe,
}
impl Recorded for RemoveState {
    fn probe(&self) -> &Probe {
        &self.probe
    }
}
fn draw_remove(ui: &mut egui::Ui, state: &mut RemoveState) {
    let RemoveState { model, actions, cancel, probe } = state;
    run_view(ui, probe, |ui| {
        ui.set_width(360.0);
        let out = remove_view::panel_view(ui, model, slider::Context::default(), &Labels::default());
        actions.extend(out.actions);
        cancel.extend(out.cancel);
    });
}

fn spot_edits(actions: &[RemoveAction]) -> Vec<remove_api::SpotEdit> {
    actions
        .iter()
        .filter_map(|action| match action {
            RemoveAction::Edit(edit) => Some(*edit),
            _ => None,
        })
        .collect()
}

#[test]
fn remove_brush_sliders_spot_actions_threshold_and_gesture_cancellation() {
    let mut h =
        harness(vec2(360.0, 1000.0), RemoveState { model: remove_model(), actions: vec![], cancel: vec![], probe: Probe::new() }, draw_remove);
    h.run_steps(3);
    click(&mut h, "dropdown:removeMode");
    assert!(h.state().probe.has("removeMode:clone"));
    click(&mut h, "removeMode:clone");
    assert_eq!(take(&mut h.state_mut().actions), vec![RemoveAction::SetMode { photo: PHOTO, mode: RemoveMode::Clone }]);
    click(&mut h, "button:findDust");
    assert_eq!(take(&mut h.state_mut().actions), vec![RemoveAction::FindDust { photo: PHOTO }]);
    click(&mut h, "button:spotRefresh");
    assert_eq!(take(&mut h.state_mut().actions), vec![RemoveAction::RefreshSource { photo: PHOTO, index: 1 }]);
    click(&mut h, "button:spotDelete");
    assert_eq!(take(&mut h.state_mut().actions), vec![RemoveAction::DeleteSpot { photo: PHOTO, index: 1 }]);
    click(&mut h, "button:removeClear");
    assert_eq!(take(&mut h.state_mut().actions), vec![RemoveAction::DeleteAll { photo: PHOTO }]);

    type_and_enter(&mut h, "sliderValue:ui.removeSize", "125");
    let actions = take(&mut h.state_mut().actions);
    assert!(actions.contains(&RemoveAction::SetBrush { photo: PHOTO, field: SpotField::Size, value: 125.0 }), "{actions:?}");
    let edits = spot_edits(&actions);
    assert_eq!(edits.len(), 1, "a selected brush edit reaches the selected spot: {edits:?}");
    assert_eq!((edits[0].spot, edits[0].field, edits[0].phase, edits[0].value), (1, SpotField::Size, EditPhase::Set, 125.0));

    // Visualize Spots gates the threshold and its edit.
    type_and_enter(&mut h, "sliderValue:ui.spotsThreshold", "80");
    assert!(take(&mut h.state_mut().actions).is_empty(), "a disabled threshold cannot change");
    h.state_mut().model.visualize_spots = true;
    h.state_mut().model.threshold = THRESHOLD_SPEC.slider(50.0, true);
    h.run_steps(2);
    type_and_enter(&mut h, "sliderValue:ui.spotsThreshold", "80");
    assert!(take(&mut h.state_mut().actions).contains(&RemoveAction::SetThreshold { photo: PHOTO, value: 80.0 }));
    h.state_mut().model.visualize_spots = false;
    h.state_mut().model.threshold = THRESHOLD_SPEC.slider(50.0, false);
    h.run_steps(2);
    click(&mut h, "check:remove.visualizeSpots");
    assert_eq!(take(&mut h.state_mut().actions), vec![RemoveAction::SetVisualizeSpots { photo: PHOTO, on: true }]);

    // With no selected spot, the brush changes host preferences only.
    h.state_mut().model.selected = None;
    h.state_mut().model.spots = 0;
    h.state_mut().actions.clear();
    h.run_steps(2);
    assert!(!h.state().probe.has("button:spotRefresh") && !h.state().probe.has("button:removeClear"));
    type_and_enter(&mut h, "sliderValue:ui.removeFeather", "25");
    let unselected = take(&mut h.state_mut().actions);
    assert_eq!(unselected, vec![RemoveAction::SetBrush { photo: PHOTO, field: SpotField::Feather, value: 25.0 }]);

    // A held selected-spot brush gesture is cancelled when the selected spot, photo or enablement changes.
    h.state_mut().model = remove_model();
    h.run_steps(2);
    let start_drag = |h: &mut Harness<'_, RemoveState>| -> Pos2 {
        let thumb = h.state().probe.rect("sliderThumb:ui.removeFeather").center();
        let track = h.state().probe.rect("slider:ui.removeFeather");
        let end = pos2(track.left() + track.width() * 0.75, track.center().y);
        h.state_mut().actions.clear();
        h.event(Event::PointerMoved(thumb));
        h.run_steps(2);
        h.event(Event::PointerButton { pos: thumb, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(2);
        h.event(Event::PointerMoved(thumb.lerp(end, 0.5)));
        h.run_steps(2);
        h.event(Event::PointerMoved(end));
        h.run_steps(2);
        end
    };
    let end = start_drag(&mut h);
    let live = spot_edits(&h.state().actions);
    assert!(live.iter().any(|edit| edit.spot == 1 && edit.phase == EditPhase::Begin), "selected brush starts on spot 1: {live:?}");
    h.state_mut().model.selected = Some(SelectedSpot { index: 0, count: 2, mode: SpotMode::Clone, size: 0.03, feather: 53.0, opacity: 87.0 });
    h.state_mut().cancel.clear();
    h.run_steps(2);
    assert_eq!(h.state().cancel, vec!["ui.removeFeather"], "a changed selected spot cancels the owned gesture");
    h.event(Event::PointerButton { pos: end, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);

    h.state_mut().model = remove_model();
    h.state_mut().probe.disabled = false;
    h.run_steps(2);
    let end = start_drag(&mut h);
    h.state_mut().model.photo = OTHER_PHOTO;
    h.state_mut().cancel.clear();
    h.run_steps(2);
    assert_eq!(h.state().cancel, vec!["ui.removeFeather"], "a changed photo cancels the owned gesture");
    h.event(Event::PointerButton { pos: end, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);

    h.state_mut().model = remove_model();
    h.state_mut().probe.disabled = false;
    h.run_steps(2);
    let end = start_drag(&mut h);
    h.state_mut().probe.disabled = true;
    h.state_mut().cancel.clear();
    h.run_steps(2);
    assert_eq!(h.state().cancel, vec!["ui.removeFeather"], "disabling the panel cancels the owned gesture");
    h.event(Event::PointerButton { pos: end, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);

    // Sizing and measurement passes stay pure.
    h.state_mut().probe.disabled = false;
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().probe.pass = pass;
        h.state_mut().actions.clear();
        h.state_mut().cancel.clear();
        h.run_steps(2);
        assert!(h.state().probe.rects.is_empty() && h.state().probe.hits.is_empty(), "{pass:?} must publish nothing");
        assert!(h.state().actions.is_empty() && h.state().cancel.is_empty());
    }
}

// ------------------------------------------------------------------ Red Eye

struct EyeState {
    model: eye_api::RedEye,
    actions: Vec<EyeAction>,
    cancel: Option<eye_view::Gesture>,
    clear_dragging: Option<eye_view::Gesture>,
    gesture_start: Option<(EyeOwner, String)>,
    host_owns: bool,
    interaction_open: bool,
    dragging_matches: bool,
    probe: Probe,
}
impl Recorded for EyeState {
    fn probe(&self) -> &Probe {
        &self.probe
    }
}
fn draw_eye(ui: &mut egui::Ui, state: &mut EyeState) {
    let EyeState { model, actions, cancel, clear_dragging, gesture_start, host_owns, interaction_open, dragging_matches, probe } = state;
    let host = eye_view::Host { owns: *host_owns, interaction_open: *interaction_open, dragging_matches: *dragging_matches };
    let mut recorded = None;
    run_view(ui, probe, |ui| {
        ui.set_width(360.0);
        let out = eye_view::panel_view(ui, model, host, slider::Context::default(), &Labels::default());
        actions.extend(out.actions);
        if out.cancel.is_some() {
            *cancel = out.cancel;
        }
        if out.clear_dragging.is_some() {
            *clear_dragging = out.clear_dragging;
        }
        if out.gesture_start.is_some() {
            *gesture_start = out.gesture_start.clone();
        }
        if let Some((owner, control)) = out.gesture_start {
            recorded = Some(eye_view::Gesture { owner, control, serial: 7 });
        }
    });
    if let Some(gesture) = recorded {
        eye_view::record(ui, gesture);
    }
}

#[test]
fn red_eye_mode_sliders_catchlight_delete_and_owner_epoch_cancellation() {
    let mut h = harness(
        vec2(360.0, 700.0),
        EyeState {
            model: red_eye_model(true, 1),
            actions: vec![],
            cancel: None,
            clear_dragging: None,
            gesture_start: None,
            host_owns: true,
            interaction_open: true,
            dragging_matches: true,
            probe: Probe::new(),
        },
        draw_eye,
    );
    h.run_steps(3);
    assert!(h.state().probe.has("sliderLabel:redEye.pupilSize"));
    assert!(h.state().probe.has("slider:redEye.pupilSize"));
    assert!(h.state().probe.has("sliderValue:redEye.pupilSize"));
    assert!(h.state().probe.has("sliderThumb:redEye.pupilSize"));
    assert!(h.state().probe.has("sliderLabel:redEye.darken"));
    assert!(h.state().probe.has("slider:redEye.darken"));
    let record_key = egui::Id::unique(("red-eye-field-record", PHOTO.id, 1, "redEye.pupilSize"));
    assert!(craft::ui::runtime::inspect::recorded(&h.ctx, record_key).is_some(), "the host record key is retained");

    click(&mut h, "button:eyeMode-red");
    assert_eq!(take(&mut h.state_mut().actions), vec![EyeAction::SetPet { photo: PHOTO, pet: false }]);
    click(&mut h, "button:eyeMode-pet");
    assert_eq!(take(&mut h.state_mut().actions), vec![EyeAction::SetPet { photo: PHOTO, pet: true }]);
    click(&mut h, "check:redeye.catchlight");
    assert_eq!(take(&mut h.state_mut().actions), vec![EyeAction::SetCatchlight { photo: PHOTO, index: 1, pet: true, on: true }]);
    click(&mut h, "button:eyeDelete");
    assert_eq!(take(&mut h.state_mut().actions), vec![EyeAction::Delete { photo: PHOTO, index: 1 }]);
    click(&mut h, "button:eyeDeleteAll");
    assert_eq!(take(&mut h.state_mut().actions), vec![EyeAction::DeleteAll { photo: PHOTO }]);

    type_and_enter(&mut h, "sliderValue:redEye.pupilSize", "83");
    let typed = take(&mut h.state_mut().actions);
    let edit = typed.iter().find_map(|action| match action {
        EyeAction::Edit(edit) => Some(*edit),
        _ => None,
    });
    let edit = edit.expect("typed Pupil Size emits an indexed edit");
    assert_eq!((edit.owner.index, edit.field, edit.phase, edit.value), (1, EyeField::PupilSize, EditPhase::Set, 83.0));

    // A non-pet eye hides the catchlight control; a single correction hides Delete all.
    h.state_mut().model = red_eye_model(false, 0);
    h.state_mut().model.count = 1;
    if let Some(selected) = &mut h.state_mut().model.selected {
        selected.owner.count = 1;
        selected.pupil.control = Some("redEye.0.pupilSize".into());
        selected.darken.control = Some("redEye.0.darken".into());
    }
    h.run_steps(2);
    assert!(!h.state().probe.has("check:redeye.catchlight"), "catchlight belongs to Pet Eye only");
    assert!(!h.state().probe.has("button:eyeDeleteAll"), "one eye has no Delete all");

    // A live drag records an owner gesture; a selection change rebinds the epoch and cancels only that gesture.
    h.state_mut().model = red_eye_model(true, 1);
    h.run_steps(2);
    let thumb = h.state().probe.rect("sliderThumb:redEye.darken").center();
    let track = h.state().probe.rect("slider:redEye.darken");
    let end = pos2(track.left() + track.width() * 0.3, track.center().y);
    h.state_mut().actions.clear();
    h.event(Event::PointerMoved(thumb));
    h.run_steps(2);
    h.event(Event::PointerButton { pos: thumb, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.event(Event::PointerMoved(thumb.lerp(end, 0.5)));
    h.run_steps(2);
    h.event(Event::PointerMoved(end));
    h.run_steps(2);
    let drag = take(&mut h.state_mut().actions);
    assert!(drag.iter().any(|action| matches!(action, EyeAction::Edit(edit) if edit.phase == EditPhase::Begin && edit.owner.index == 1)));
    assert!(h.state().gesture_start.is_some());
    assert!(eye_view::pending(&h.ctx).is_some(), "the host recorded the gesture after the begin pass");
    // Change the selected eye while the drag is held: prepare() bumps epoch and cancels the recorded gesture.
    if let Some(selected) = &mut h.state_mut().model.selected {
        selected.owner.index = 0;
        selected.owner.pet = false;
        selected.pupil.control = Some("redEye.0.pupilSize".into());
        selected.darken.control = Some("redEye.0.darken".into());
    }
    h.state_mut().cancel = None;
    h.run_steps(2);
    let cancel = h.state().cancel.clone().expect("changing the selected eye cancels the owned gesture");
    assert_eq!((cancel.owner.index, cancel.control.as_str(), cancel.serial), (1, "redEye.darken", 7));
    assert!(eye_view::pending(&h.ctx).is_none(), "the cancelled gesture is forgotten");
    h.event(Event::PointerButton { pos: end, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);

    // Losing the engine interaction drops the stale pointer owner without cancelling a foreign one.
    h.state_mut().model = red_eye_model(true, 1);
    h.state_mut().host_owns = true;
    h.state_mut().interaction_open = true;
    h.run_steps(2);
    let thumb = h.state().probe.rect("sliderThumb:redEye.darken").center();
    h.state_mut().actions.clear();
    h.event(Event::PointerMoved(thumb));
    h.run_steps(2);
    h.event(Event::PointerButton { pos: thumb, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.event(Event::PointerMoved(thumb + vec2(-20.0, 0.0)));
    h.run_steps(2);
    assert!(eye_view::pending(&h.ctx).is_some());
    h.state_mut().host_owns = false;
    h.state_mut().interaction_open = false;
    h.state_mut().dragging_matches = true;
    h.state_mut().clear_dragging = None;
    h.run_steps(2);
    assert!(h.state().clear_dragging.is_some(), "a lost interaction with no engine target clears the stale pointer owner");
    h.event(Event::PointerButton { pos: thumb + vec2(-20.0, 0.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);

    // Sizing and measurement passes are pure.
    h.state_mut().host_owns = true;
    h.state_mut().interaction_open = true;
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().probe.pass = pass;
        h.state_mut().actions.clear();
        h.state_mut().cancel = None;
        h.run_steps(2);
        assert!(h.state().probe.rects.is_empty() && h.state().probe.hits.is_empty(), "{pass:?} must publish nothing");
        assert!(h.state().actions.is_empty() && h.state().cancel.is_none());
    }
}

// ------------------------------------------------------------------ Tool Overlay

struct OverlayState {
    model: OverlayOptions,
    owner_id: Option<u64>,
    actions: Vec<OverlayAction>,
    probe: Probe,
}
impl Recorded for OverlayState {
    fn probe(&self) -> &Probe {
        &self.probe
    }
}
fn draw_overlay(ui: &mut egui::Ui, state: &mut OverlayState) {
    let OverlayState { model, owner_id, actions, probe } = state;
    run_view(ui, probe, |ui| {
        ui.set_width(320.0);
        if let Some(action) = overlay_view::options(ui, model, *owner_id, &Labels::default()) {
            actions.push(action);
        }
    });
}

#[test]
fn tool_overlay_menu_explicit_modes_parent_gates_escape_outside_and_purity() {
    let mut h = harness(
        vec2(360.0, 300.0),
        OverlayState {
            model: OverlayOptions { owner: Some(PHOTO), masking: false, mask_pins: false, mode: OverlayMode::Auto },
            owner_id: Some(PHOTO.id),
            actions: vec![],
            probe: Probe::new(),
        },
        draw_overlay,
    );
    h.run_steps(3);
    click(&mut h, "dropdown:toolOverlay");
    for mode in OverlayMode::ALL {
        assert!(h.state().probe.has(&format!("toolOverlay:{}", mode.name())), "open menu exposes {}", mode.name());
    }
    click(&mut h, "toolOverlay:selected");
    assert_eq!(take(&mut h.state_mut().actions), vec![OverlayAction { photo: PHOTO, masking: false, mask_pins: false, mode: OverlayMode::Selected }]);
    assert!(!h.state().probe.has("toolOverlay:selected"), "a pick closes the menu");

    click(&mut h, "dropdown:toolOverlay");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!h.state().probe.has("toolOverlay:always"), "Escape closes the menu without a pick");
    assert!(take(&mut h.state_mut().actions).is_empty());

    click(&mut h, "dropdown:toolOverlay");
    click_at(&mut h, pos2(5.0, 5.0));
    h.run_steps(2);
    assert!(!h.state().probe.has("toolOverlay:auto"), "an outside press closes the menu without a pick");
    assert!(take(&mut h.state_mut().actions).is_empty());

    h.state_mut().model = OverlayOptions { owner: Some(PHOTO), masking: true, mask_pins: false, mode: OverlayMode::Auto };
    h.run_steps(2);
    assert!(!h.state().probe.hit("dropdown:toolOverlay").enabled, "Masking without pins disables Tool Overlay");
    click(&mut h, "dropdown:toolOverlay");
    assert!(!h.state().probe.has("toolOverlay:always"));
    assert!(take(&mut h.state_mut().actions).is_empty());

    h.state_mut().model = OverlayOptions { owner: Some(PHOTO), masking: true, mask_pins: true, mode: OverlayMode::Always };
    h.run_steps(2);
    assert!(h.state().probe.hit("dropdown:toolOverlay").enabled);
    click(&mut h, "dropdown:toolOverlay");
    click(&mut h, "toolOverlay:never");
    assert_eq!(take(&mut h.state_mut().actions), vec![OverlayAction { photo: PHOTO, masking: true, mask_pins: true, mode: OverlayMode::Never }]);

    h.state_mut().model = OverlayOptions { owner: None, masking: false, mask_pins: true, mode: OverlayMode::Auto };
    h.state_mut().owner_id = None;
    h.run_steps(2);
    assert!(!h.state().probe.hit("dropdown:toolOverlay").enabled, "no active photo disables Tool Overlay");
    click(&mut h, "dropdown:toolOverlay");
    assert!(!h.state().probe.has("toolOverlay:auto"));
    assert!(take(&mut h.state_mut().actions).is_empty());

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().probe.pass = pass;
        h.run_steps(2);
        assert!(h.state().probe.rects.is_empty() && h.state().probe.hits.is_empty(), "{pass:?} must publish nothing");
        assert!(take(&mut h.state_mut().actions).is_empty());
    }
}

// ------------------------------------------------------------------ Cross-surface purity

struct PurityState {
    crop: Crop,
    remove: remove_api::Remove,
    eye: eye_api::RedEye,
    crop_actions: Vec<CropAction>,
    remove_actions: Vec<RemoveAction>,
    eye_actions: Vec<EyeAction>,
    overlay_actions: Vec<OverlayAction>,
    probe: Probe,
}
impl Recorded for PurityState {
    fn probe(&self) -> &Probe {
        &self.probe
    }
}
fn draw_purity(ui: &mut egui::Ui, state: &mut PurityState) {
    let PurityState { crop, remove, eye, crop_actions, remove_actions, eye_actions, overlay_actions, probe } = state;
    run_view(ui, probe, |ui| {
        ui.set_width(420.0);
        let crop_out = crop_view::panel_view(ui, crop, Default::default(), slider::Context::default(), &Labels::default());
        crop_actions.extend(crop_out.actions);
        let remove_out = remove_view::panel_view(ui, remove, slider::Context::default(), &Labels::default());
        remove_actions.extend(remove_out.actions);
        let eye_out = eye_view::panel_view(
            ui,
            eye,
            eye_view::Host { owns: true, interaction_open: false, dragging_matches: false },
            slider::Context::default(),
            &Labels::default(),
        );
        eye_actions.extend(eye_out.actions);
        if let Some(action) = overlay_view::options(ui, &remove.overlay, Some(PHOTO.id), &Labels::default()) {
            overlay_actions.push(action);
        }
    });
}

#[test]
fn all_retouch_surfaces_stay_pure_in_sizing_and_measurement_passes_then_publish_on_real_passes() {
    let mut h = harness(
        vec2(480.0, 1400.0),
        PurityState {
            crop: crop_model(),
            remove: remove_model(),
            eye: red_eye_model(true, 1),
            crop_actions: vec![],
            remove_actions: vec![],
            eye_actions: vec![],
            overlay_actions: vec![],
            probe: Probe::new(),
        },
        draw_purity,
    );
    h.run_steps(3);
    h.state_mut().crop_actions.clear();
    h.state_mut().remove_actions.clear();
    h.state_mut().eye_actions.clear();
    h.state_mut().overlay_actions.clear();
    assert!(h.state().probe.has("sliderValue:crop.angle"));
    assert!(h.state().probe.has("sliderValue:ui.removeSize"));
    assert!(h.state().probe.has("sliderValue:redEye.pupilSize"));
    assert!(h.state().probe.has("dropdown:toolOverlay"));

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().probe.pass = pass;
        h.run_steps(2);
        assert!(h.state().probe.rects.is_empty(), "{pass:?} published rects");
        assert!(h.state().probe.hits.is_empty(), "{pass:?} published hits");
        assert!(
            h.state().crop_actions.is_empty()
                && h.state().remove_actions.is_empty()
                && h.state().eye_actions.is_empty()
                && h.state().overlay_actions.is_empty(),
            "{pass:?} emitted actions"
        );
    }
}
