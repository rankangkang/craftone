//! Gestures and keyboard menus run with display data only.
use super::import_forms::setup;
use egui::{Event, Modifiers, PointerButton, Rect, pos2, vec2};
use egui_kittest::Harness;
use lightcraft_workspace_api::{
    PhotoRef,
    curve::{Action, Channel, Graph, Point, Preset, Presets},
    edit::{Object, Target},
};
use lightcraft_workspace_ui::{curve, labels::Labels, registry};
struct State {
    graph: Graph,
    actions: Vec<Action>,
    live: bool,
    rect: Rect,
    header: bool,
}
fn host() -> Harness<'static, State> {
    Harness::builder().with_context_setup(setup).with_size(vec2(400., 600.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            if s.header {
                let out = curve::header(ui, s.graph.target, Some(s.graph.channel), false, &text);
                if let Some(ch) = out.reset {
                    s.actions.push(Action::ResetChannel);
                    s.graph.channel = ch;
                }
            } else {
                let mut surface = curve::surface(ui, &s.graph, None, &text);
                s.rect = surface.rect;
                curve::interact(ui, &s.graph, &mut surface, [None, None], s.live);
                for action in surface.actions {
                    match action {
                        Action::Begin => s.live = true,
                        Action::End { .. } => s.live = false,
                        _ => {}
                    }
                    s.actions.push(action);
                }
            }
        },
        State {
            graph: Graph {
                target: Target { photo: PhotoRef { library: 1, id: 7 }, object: Object::Global },
                channel: Channel::Master,
                points: vec![Point::new(0., 0.), Point::new(0.5, 0.5), Point::new(1., 1.)],
                line: vec![Point::new(0., 0.), Point::new(1., 1.)],
                controls: vec![],
            },
            actions: vec![],
            live: false,
            rect: Rect::NOTHING,
            header: false,
        },
    )
}
fn button(h: &mut Harness<'_, State>, at: egui::Pos2, down: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: down, modifiers: Modifiers::NONE });
    h.run_steps(2);
}
#[test]
fn a_point_drag_released_outside_emits_one_begin_and_end_and_cannot_resume_in_another_library() {
    let mut h = host();
    h.run_steps(3);
    let at = h.state().rect.center();
    button(&mut h, at, true);
    h.event(Event::PointerMoved(at + vec2(10., -10.)));
    h.run_steps(2);
    assert!(h.state().live);
    assert_eq!(h.state().actions.iter().filter(|a| matches!(a, Action::Begin)).count(), 1);
    h.event(Event::PointerMoved(pos2(900., 900.)));
    h.run_steps(2);
    button(&mut h, pos2(900., 900.), false);
    assert!(!h.state().live);
    assert_eq!(h.state().actions.iter().filter(|a| matches!(a, Action::End { cancel: false })).count(), 1);
    h.state_mut().actions.clear();
    button(&mut h, at, true);
    h.state_mut().actions.clear();
    h.state_mut().graph.target.photo.library += 1;
    h.state_mut().live = false;
    h.run_steps(2);
    h.event(Event::PointerMoved(at + vec2(20., -20.)));
    h.run_steps(2);
    button(&mut h, at, false);
    assert!(h.state().actions.is_empty(), "old pointer ownership must not start a new photo's edit");
}
#[test]
fn a_preset_reset_release_is_scoped_to_the_displayed_library() {
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(500., 200.)).build_ui_state(
        |ui, s: &mut (PhotoRef, Vec<Action>, Rect)| {
            let _ = registry::take_registries(ui.ctx());
            s.1.extend(curve::footer(
                ui,
                s.0,
                &Presets {
                    entries: vec![Preset { name: "Linear".into(), builtin: true }],
                    current: Some("Linear".into()),
                    can_import: false,
                    can_export: false,
                },
                &Labels::default(),
            ));
            s.2 = registry::take_registries(ui.ctx()).0.iter().find(|(id, _)| id == "button:curveReset").unwrap().1;
        },
        (PhotoRef { library: 1, id: 7 }, Vec::new(), Rect::NOTHING),
    );
    h.run_steps(3);
    let at = h.state().2.center();
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.state_mut().0.library += 1;
    h.run_steps(2);
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(h.state().1.is_empty());
}
