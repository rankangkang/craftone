//! Independent Color Grading view: wheels, constraints, eyes and typed actions without an engine.
use super::import_forms::setup;
use egui::{CursorIcon, Event, Key, Modifiers, PointerButton, Pos2, Rect, ViewportCommand, ViewportId, accesskit::Role, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::{Parameter, Ramp, Scalar},
    grading::{Action, Grading, Mode, Wheel, WheelState},
};
use lightcraft_workspace_ui::{
    basic::Scope,
    develop::{WheelGrab, WheelMods},
    grading,
    labels::Labels,
    registry::{self, WidgetHit},
};

const PHOTO: PhotoRef = PhotoRef { library: 9, id: 42 };
const OTHER: PhotoRef = PhotoRef { library: 9, id: 43 };

fn scalar(id: &'static str, label: &'static str, value: f64) -> Scalar {
    Scalar {
        parameter: Parameter {
            id,
            value,
            default: 0.0,
            min: -100.0,
            max: 100.0,
            step: 1.0,
            position: ((value + 100.0) / 200.0).clamp(0.0, 1.0),
            enabled: true,
        },
        label,
        id: None,
        spoken: None,
        shown: format!("{value:.0}"),
        ramp: Ramp::Plain,
    }
}

fn scalars(mode: Mode) -> Vec<Scalar> {
    let mut rows = match mode {
        Mode::ThreeWay => vec![
            scalar("grading.shadows.lum", "Shadows Luminance", 10.0),
            scalar("grading.midtones.lum", "Midtones Luminance", 5.0),
            scalar("grading.highlights.lum", "Highlights Luminance", -5.0),
        ],
        Mode::Shadows => vec![
            scalar("grading.shadows.hue", "Shadows Hue", 30.0),
            scalar("grading.shadows.sat", "Shadows Saturation", 40.0),
            scalar("grading.shadows.lum", "Shadows Luminance", 10.0),
        ],
        Mode::Midtones => vec![
            scalar("grading.midtones.hue", "Midtones Hue", 120.0),
            scalar("grading.midtones.sat", "Midtones Saturation", 50.0),
            scalar("grading.midtones.lum", "Midtones Luminance", 5.0),
        ],
        Mode::Highlights => vec![
            scalar("grading.highlights.hue", "Highlights Hue", 240.0),
            scalar("grading.highlights.sat", "Highlights Saturation", 60.0),
            scalar("grading.highlights.lum", "Highlights Luminance", -5.0),
        ],
    };
    rows.push(scalar("grading.blending", "Blending", 55.0));
    rows.push(scalar("grading.balance", "Balance", -12.0));
    rows
}

fn model(mode: Mode) -> Grading {
    Grading {
        photo: PHOTO,
        mode,
        wheels: [
            WheelState { hue: 30.0, sat: 40.0, hidden: false },
            WheelState { hue: 120.0, sat: 50.0, hidden: false },
            WheelState { hue: 240.0, sat: 60.0, hidden: false },
        ],
        scalars: scalars(mode),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Real,
    Sizing,
    Measure,
}

struct State {
    model: Grading,
    text: Labels,
    pass: Pass,
    disabled: bool,
    actions: Vec<Action>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
    eye_nodes: Vec<(String, Option<String>, String, bool)>,
    cursor: CursorIcon,
}

impl State {
    fn rect(&self, name: &str) -> Rect {
        self.rects
            .iter()
            .find(|(id, _)| id == name)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("missing rect {name}; have {:?}", self.rects.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>()))
    }
    fn hit(&self, name: &str) -> WidgetHit {
        self.hits
            .iter()
            .find(|(id, _)| id == name)
            .map(|(_, hit)| *hit)
            .unwrap_or_else(|| panic!("missing hit {name}; have {:?}", self.hits.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>()))
    }
    fn has(&self, name: &str) -> bool {
        self.rects.iter().any(|(id, _)| id == name)
    }
    fn take(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }
    fn eye_node(&self, name: &str) -> &(String, Option<String>, String, bool) {
        self.eye_nodes.iter().find(|(id, ..)| id == name).unwrap_or_else(|| panic!("no eye node for {name}: {:?}", self.eye_nodes))
    }
}

fn harness(model: Grading) -> Harness<'static, State> {
    Harness::builder().with_context_setup(setup).with_size(vec2(460., 1100.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let ctx = ui.ctx().clone();
            let scope = Scope { epoch: 1, salt: egui::Id::unique("grading-view-test") };
            let options = lightcraft_workspace_ui::text_field::Options::default();
            let (pass, disabled) = (s.pass, s.disabled);
            let mut draw = |ui: &mut egui::Ui| {
                let shown = grading::show(ui, &s.model, scope, &s.text, options);
                s.actions.extend(shown.actions);
            };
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
                Pass::Measure => craft::ui::runtime::measure::run(&ctx, || {
                    if disabled {
                        ui.add_enabled_ui(false, draw);
                    } else {
                        draw(ui);
                    }
                }),
            }
            let (rects, hits) = registry::take_registries(ui.ctx());
            s.rects = rects;
            s.hits = hits;
            s.eye_nodes.clear();
            for (name, hit) in &s.hits {
                if !name.starts_with("wheelEye:") {
                    continue;
                }
                let facts = ui.ctx().accesskit_node_builder(hit.id, |node| {
                    (
                        node.label().map(str::to_owned),
                        node.description().map(str::to_owned).unwrap_or_default(),
                        node.toggled().is_some_and(|t| t == egui::accesskit::Toggled::True),
                    )
                });
                if let Some((label, description, toggled)) = facts {
                    s.eye_nodes.push((name.clone(), label, description, toggled));
                }
            }
            s.cursor = ui.ctx().output(|o| o.cursor_icon);
        },
        State {
            model,
            text: Labels::default(),
            pass: Pass::Real,
            disabled: false,
            actions: Vec::new(),
            rects: Vec::new(),
            hits: Vec::new(),
            eye_nodes: Vec::new(),
            cursor: CursorIcon::Default,
        },
    )
}

fn button(h: &mut Harness<'_, State>, at: Pos2, down: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: down, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click(h: &mut Harness<'_, State>, name: &str) {
    let at = h.state().rect(name).center();
    button(h, at, true);
    button(h, at, false);
    h.run_steps(1);
}

fn click_at(h: &mut Harness<'_, State>, at: Pos2) {
    button(h, at, true);
    button(h, at, false);
    h.run_steps(1);
}

fn drag_at(h: &mut Harness<'_, State>, from: Pos2, to: Pos2, modifiers: Modifiers) -> Vec<ViewportCommand> {
    h.event(Event::ModifiersChanged(modifiers));
    h.event(Event::PointerMoved(from));
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers });
    h.run_steps(2);
    h.event(Event::PointerMoved(to));
    h.run_steps(2);
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers });
    h.step();
    let commands = pointer_commands(h);
    h.step();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(1);
    commands
}

fn pointer_commands(h: &Harness<'_, State>) -> Vec<ViewportCommand> {
    h.output()
        .viewport_output
        .get(&ViewportId::ROOT)
        .map(|viewport| {
            viewport
                .commands
                .iter()
                .filter(|command| matches!(command, ViewportCommand::CursorGrab(_) | ViewportCommand::CursorPosition(_)))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn eye_paths(h: &Harness<'_, State>, name: &str) -> usize {
    let rect = h.state().rect(name).expand(1.0);
    h.output()
        .shapes
        .iter()
        .filter(|clipped| matches!(&clipped.shape, egui::Shape::Path(_)) && rect.contains_rect(clipped.shape.visual_bounding_rect()))
        .count()
}

fn commands_over(h: &mut Harness<'_, State>, steps: usize) -> Vec<ViewportCommand> {
    let mut seen = Vec::new();
    for _ in 0..steps {
        h.step();
        seen.extend(pointer_commands(h));
    }
    seen
}

#[test]
fn modes_choose_wheels_scalars_and_the_pure_math_hue_disc() {
    let mut h = harness(model(Mode::ThreeWay));
    h.run_steps(3);
    for mode in Mode::ALL {
        let id = format!("icon:grading-{}", mode.key());
        assert!(h.state().has(&id), "missing {id}");
    }
    for wheel in Wheel::ALL {
        assert!(h.state().has(&format!("wheel:{}", wheel.key())));
        assert!(h.state().has(&format!("wheelEye:{}", wheel.key())));
        h.get_by_role_and_label(Role::Button, &format!("Color wheel {}", wheel.key()));
    }
    let width = h.state().rect("wheel:shadows").width();
    assert!(h.state().rect("wheel:midtones").width() == width && h.state().rect("wheel:highlights").width() == width);
    for id in ["grading.shadows.lum", "grading.midtones.lum", "grading.highlights.lum", "grading.blending", "grading.balance"] {
        assert!(h.state().has(&format!("slider:{id}")), "missing {id}");
    }
    assert!(!h.state().has("slider:grading.shadows.hue"));

    click(&mut h, "icon:grading-shadows");
    assert_eq!(h.state_mut().take(), [Action::SetMode { photo: PHOTO, mode: Mode::Shadows }]);
    h.state_mut().model.mode = Mode::Shadows;
    h.state_mut().model.scalars = scalars(Mode::Shadows);
    h.run_steps(3);
    assert!(!h.state().has("wheel:midtones"));
    assert!(!h.state().has("wheel:highlights"));
    assert!(!h.state().has("wheelEye:midtones"));
    assert!(h.state().rect("wheel:shadows").width() > width, "the single wheel is larger");
    for id in ["grading.shadows.hue", "grading.shadows.sat", "grading.shadows.lum", "grading.blending", "grading.balance"] {
        assert!(h.state().has(&format!("slider:{id}")), "missing {id}");
    }
    assert!(!h.state().has("slider:grading.midtones.lum"));

    for mode in [Mode::Midtones, Mode::Highlights, Mode::ThreeWay] {
        click(&mut h, &format!("icon:grading-{}", mode.key()));
        assert_eq!(h.state_mut().take(), [Action::SetMode { photo: PHOTO, mode }]);
    }

    let mesh = grading::wheel_mesh(pos2(60.0, 60.0), 40.0);
    assert_eq!(mesh.vertices.len(), 1 + 12 * 73);
    let centre = mesh.vertices[0].color;
    assert!(centre.r() == centre.g() && centre.g() == centre.b(), "centre is neutral: {centre:?}");
    let rim = &mesh.vertices[1 + 11 * 73..1 + 12 * 73];
    for vertex in rim {
        let (hi, lo) = (vertex.color.r().max(vertex.color.g()).max(vertex.color.b()), vertex.color.r().min(vertex.color.g()).min(vertex.color.b()));
        assert!(hi >= 225 && lo <= 40, "rim is vivid: {vertex:?}");
        let distance = (vertex.pos - pos2(60.0, 60.0)).length();
        assert!((distance - 40.0).abs() < 0.1, "rim lies on the radius: {distance}");
    }
}

#[test]
fn wheel_drag_constraints_release_reset_and_escape_emit_typed_actions() {
    let mut h = harness(model(Mode::ThreeWay));
    h.run_steps(3);
    let rect = h.state().rect("wheel:midtones");
    let c = rect.center();
    let rad = rect.width() / 2.0;

    // Shift keeps the grabbed puck's hue and only moves saturation.
    h.state_mut().model.wheels[1] = WheelState { hue: 30.0, sat: 50.0, hidden: false };
    h.run_steps(2);
    h.state_mut().take();
    let p0 = c + vec2(rad * 0.3, 0.0);
    let p1 = c + vec2(rad * 0.7, 0.0);
    let release = drag_at(&mut h, p0, p1, Modifiers { shift: true, ..Default::default() });
    let actions = h.state_mut().take();
    assert!(actions.contains(&Action::BeginDrag { photo: PHOTO, wheel: Wheel::Midtones }), "{actions:?}");
    assert!(actions.contains(&Action::EndDrag { photo: PHOTO, wheel: Wheel::Midtones }), "{actions:?}");
    assert!(!actions.iter().any(|a| matches!(a, Action::CancelDrag { .. })));
    let shift = actions
        .iter()
        .filter_map(|a| match a {
            Action::UpdateDrag { hue, sat, .. } => Some((*hue, *sat)),
            _ => None,
        })
        .next_back()
        .expect("a drag updates the wheel");
    assert!((shift.0 - 30.0).abs() < 0.5, "shift locks the grabbed hue: {shift:?}");
    assert!((shift.1 - 50.0).abs() > 1.0, "shift still moves saturation: {shift:?}");
    assert!(h.state().cursor != CursorIcon::None, "release shows the pointer again");
    assert!(release.contains(&ViewportCommand::CursorPosition(p0)), "release restores the press origin: {release:?}");

    // Cmd/Ctrl keeps saturation and moves only the hue.
    h.state_mut().model.wheels[1] = WheelState { hue: 30.0, sat: 50.0, hidden: false };
    h.run_steps(2);
    h.state_mut().take();
    let q1 = c + vec2(0.0, -rad * 0.8);
    let _ = drag_at(&mut h, p0, q1, Modifiers { command: true, ..Default::default() });
    let actions = h.state_mut().take();
    let cmd = actions
        .iter()
        .filter_map(|a| match a {
            Action::UpdateDrag { hue, sat, .. } => Some((*hue, *sat)),
            _ => None,
        })
        .next_back()
        .expect("a constrained drag updates the wheel");
    assert!((cmd.1 - 50.0).abs() < 0.01, "cmd keeps saturation: {cmd:?}");
    assert!((cmd.0 - 90.0).abs() < 1.0, "cmd follows the pointer's angle: {cmd:?}");
    assert_eq!(actions.iter().filter(|a| matches!(a, Action::EndDrag { .. })).count(), 1);

    // Alt fine-adjusts the puck to a tenth of the pointer travel.
    h.state_mut().model.wheels[1] = WheelState { hue: 30.0, sat: 50.0, hidden: false };
    h.run_steps(2);
    h.state_mut().take();
    let fine_p1 = p0 + vec2(10.0, 0.0);
    let _ = drag_at(&mut h, p0, fine_p1, Modifiers { alt: true, ..Default::default() });
    let actions = h.state_mut().take();
    let fine = actions
        .iter()
        .filter_map(|a| match a {
            Action::UpdateDrag { hue, sat, .. } => Some((*hue, *sat)),
            _ => None,
        })
        .next_back()
        .expect("a fine drag updates the wheel");
    let grab = WheelGrab::new(WheelMods { fine: true, ..Default::default() }, 30.0, 50.0, p0 - c, rad);
    let (want_hue, want_sat) = grab.pick(fine_p1 - c, rad);
    assert!((fine.0 - want_hue).abs() < 0.5 && (fine.1 - want_sat).abs() < 0.5, "{fine:?} vs {want_hue} {want_sat}");

    // A double-click resets the wheel rather than moving or dragging it.
    h.state_mut().model.wheels[1] = WheelState { hue: 30.0, sat: 50.0, hidden: false };
    h.run_steps(2);
    h.state_mut().take();
    click_at(&mut h, c);
    let first = h.state_mut().take();
    assert!(first.iter().all(|a| !matches!(a, Action::Reset { .. })));
    click_at(&mut h, c);
    let second = h.state_mut().take();
    assert!(second.contains(&Action::Reset { photo: PHOTO, wheel: Wheel::Midtones }), "{second:?}");
    assert!(!second.iter().any(|a| matches!(a, Action::UpdateDrag { .. })), "double-click resets instead of moving: {second:?}");

    // Escape during a drag cancels it rather than committing.
    let p0 = c + vec2(rad * 0.3, 0.0);
    h.state_mut().take();
    h.event(Event::PointerMoved(p0));
    h.event(Event::PointerButton { pos: p0, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.event(Event::PointerMoved(c + vec2(rad * 0.6, 0.0)));
    h.run_steps(2);
    h.event(Event::Key { key: Key::Escape, physical_key: Some(Key::Escape), pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    let cancelled = h.state_mut().take();
    h.event(Event::Key { key: Key::Escape, physical_key: Some(Key::Escape), pressed: false, repeat: false, modifiers: Modifiers::NONE });
    assert!(cancelled.contains(&Action::CancelDrag { photo: PHOTO, wheel: Wheel::Midtones }), "{cancelled:?}");
    assert!(!cancelled.contains(&Action::EndDrag { photo: PHOTO, wheel: Wheel::Midtones }), "{cancelled:?}");
    button(&mut h, c + vec2(rad * 0.6, 0.0), false);
}

#[test]
fn wheel_eye_reveals_on_focus_isolates_photos_and_never_edits_the_wheel() {
    let mut m = model(Mode::Shadows);
    m.wheels[0] = WheelState { hue: 30.0, sat: 50.0, hidden: false };
    let mut h = harness(m);
    h.run_steps(3);
    let eye_rect = h.state().rect("wheelEye:shadows");
    assert_eq!(eye_rect.size(), vec2(16.0, 16.0));
    assert_eq!(h.state().hit("wheelEye:shadows").interact_rect, eye_rect);
    let (_, label, description, hidden) = h.state().eye_node("wheelEye:shadows");
    assert_eq!(label.as_deref(), Some("Show / hide"));
    assert_eq!(description, "Shadows: Hide this wheel's effect");
    assert!(!hidden);
    h.event(Event::PointerGone);
    h.run_steps(2);
    assert_eq!(eye_paths(&h, "wheelEye:shadows"), 0, "an unhovered, unfocused eye is invisible");

    let id = h.state().hit("wheelEye:shadows").id;
    for _ in 0..40 {
        if h.ctx.memory(|memory| memory.has_focus(id)) {
            break;
        }
        h.key_press(Key::Tab);
        h.run_steps(2);
    }
    assert!(h.ctx.memory(|memory| memory.has_focus(id)), "the eye is a real Tab stop");
    assert!(eye_paths(&h, "wheelEye:shadows") >= 2, "keyboard focus alone reveals the eye glyph");
    assert!(
        h.output().shapes.iter().any(|clipped| matches!(&clipped.shape,
            egui::Shape::Rect(outline) if outline.stroke.width > 0.0 && eye_rect.expand(4.0).contains_rect(outline.rect)
        )),
        "focus draws a visible ring"
    );
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(!h.ctx.memory(|memory| memory.has_focus(id)));
    assert_eq!(eye_paths(&h, "wheelEye:shadows"), 0, "blur hides the eye again");

    // A press held across a photo change never toggles the new photo's preview.
    h.state_mut().take();
    let wheel_id = h.state().hit("wheel:shadows").id;
    let mode_id = h.state().hit("icon:grading-shadows").id;
    let at = eye_rect.center();
    button(&mut h, at, true);
    h.state_mut().model.photo = OTHER;
    h.run_steps(2);
    assert_ne!(h.state().hit("wheelEye:shadows").id, id, "eye identity follows the photo");
    assert_ne!(h.state().hit("wheel:shadows").id, wheel_id, "wheel identity follows the photo");
    assert_ne!(h.state().hit("icon:grading-shadows").id, mode_id, "mode button identity follows the photo");
    button(&mut h, at, false);
    h.run_steps(1);
    assert!(h.state_mut().take().is_empty(), "a held press from the previous photo must not toggle the new one");

    h.state_mut().model.photo = PHOTO;
    h.run_steps(2);
    h.state_mut().model.wheels[0] = WheelState { hue: 30.0, sat: 50.0, hidden: false };
    h.run_steps(2);
    h.state_mut().take();
    click(&mut h, "wheelEye:shadows");
    assert_eq!(h.state_mut().take(), [Action::ToggleHidden { photo: PHOTO, wheel: Wheel::Shadows }]);
    h.state_mut().model.wheels[0].hidden = true;
    h.run_steps(2);
    let (_, _, description, hidden) = h.state().eye_node("wheelEye:shadows");
    assert!(hidden, "the eye reports the hidden preview state");
    assert_eq!(description, "Shadows: Show this wheel's effect");
    click(&mut h, "wheelEye:shadows");
    assert_eq!(h.state_mut().take(), [Action::ToggleHidden { photo: PHOTO, wheel: Wheel::Shadows }]);

    // The eye overlaps the wheel's corner; a press there is never also a wheel click or reset.
    h.state_mut().model.wheels[0].hidden = false;
    h.run_steps(2);
    h.state_mut().take();
    let at = h.state().rect("wheelEye:shadows").center();
    click_at(&mut h, at);
    let actions = h.state_mut().take();
    assert_eq!(actions, [Action::ToggleHidden { photo: PHOTO, wheel: Wheel::Shadows }]);
    assert!(!actions.iter().any(|a| matches!(a, Action::UpdateDrag { .. } | Action::Reset { .. })));
}

#[test]
fn measurement_and_sizing_passes_publish_nothing_and_cannot_start_a_wheel_drag() {
    let mut h = harness(model(Mode::ThreeWay));
    h.run_steps(3);
    let wheel = h.state().rect("wheel:midtones");
    let c = wheel.center();
    let rad = wheel.width() / 2.0;
    let eye = h.state().rect("wheelEye:midtones").center();
    let mode = h.state().rect("icon:grading-shadows").center();
    let slider = h.state().rect("slider:grading.blending").center();
    h.state_mut().take();

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published targets");
        for at in [c, eye, mode, slider] {
            h.event(Event::PointerMoved(at));
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
            assert!(commands_over(&mut h, 2).is_empty(), "{pass:?} moved the pointer");
            h.event(Event::PointerMoved(at));
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
            assert!(commands_over(&mut h, 2).is_empty(), "{pass:?} moved the pointer");
        }
        h.event(Event::PointerMoved(c));
        h.event(Event::PointerButton { pos: c, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        assert!(commands_over(&mut h, 2).is_empty());
        h.event(Event::PointerMoved(c + vec2(rad * 0.6, 0.0)));
        assert!(commands_over(&mut h, 2).is_empty());
        h.event(Event::PointerButton { pos: c + vec2(rad * 0.6, 0.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        assert!(commands_over(&mut h, 2).is_empty());
        assert!(h.state_mut().take().is_empty(), "{pass:?} emitted an action");
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published targets under input");
        assert!(h.state().cursor != CursorIcon::None, "{pass:?} hid the pointer");
    }

    // An actual drag in progress is left alone by a measuring pass, not ended or committed.
    h.state_mut().pass = Pass::Real;
    h.run_steps(3);
    h.state_mut().take();
    button(&mut h, c, true);
    h.event(Event::PointerMoved(c + vec2(rad * 0.6, 0.0)));
    h.run_steps(2);
    let started = h.state_mut().take();
    assert!(started.contains(&Action::BeginDrag { photo: PHOTO, wheel: Wheel::Midtones }), "{started:?}");
    h.state_mut().pass = Pass::Measure;
    h.run_steps(2);
    h.event(Event::PointerMoved(c + vec2(rad * 0.8, 0.0)));
    assert!(commands_over(&mut h, 2).is_empty());
    h.event(Event::PointerButton { pos: c + vec2(rad * 0.8, 0.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    assert!(commands_over(&mut h, 2).is_empty());
    assert!(h.state_mut().take().is_empty(), "measurement must not end, update or cancel the drag");
    assert!(h.state().rects.is_empty() && h.state().hits.is_empty());

    h.state_mut().pass = Pass::Real;
    h.run_steps(3);
    assert!(h.state().has("wheel:midtones"));
    assert!(h.state().has("slider:grading.blending"));
    assert!(h.state_mut().take().is_empty(), "no measurement action replays on a real pass");
}
