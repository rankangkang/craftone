//! A held section eye belongs to the library that displayed it.
use super::import_forms::setup;
use egui::{Event, Modifiers, PointerButton, Rect, vec2};
use egui_kittest::Harness;
use lightcraft_workspace_api::PhotoRef;
use lightcraft_workspace_ui::{registry, sections};
struct State {
    owner: PhotoRef,
    actions: Vec<sections::Action>,
    rects: Vec<(String, Rect)>,
}
#[test]
fn a_section_eye_release_does_not_toggle_a_reused_photo_in_another_library() {
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(400., 200.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            s.actions.extend(sections::section(
                ui,
                sections::State { id: "effects", open: true, enabled: Some(true), single: false, workspace: true, owner: Some(s.owner) },
                sections::Text { title: "Effects", eye: "Show / hide", solo: "Solo Mode" },
            ));
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        State { owner: PhotoRef { library: 41, id: 1 }, actions: vec![], rects: vec![] },
    );
    h.run_steps(3);
    let at = h.state().rects.iter().find(|(id, _)| id == "sectionEye:effects").unwrap().1.center();
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.state_mut().owner.library += 1;
    h.run_steps(2);
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert!(h.state().actions.is_empty());
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    assert_eq!(h.state().actions, vec![sections::Action::Enabled(false)]);
}
