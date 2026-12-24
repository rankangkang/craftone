//! The numeric form owns draft lifetime and emits a single unnormalized request.
use super::import_forms::setup;
use egui::{Id, Key, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::edit::{Input, Motion, Parameter};
use lightcraft_workspace_ui::{number, parameter, theme};
#[derive(Default)]
struct State {
    owner: u64,
    requests: Vec<Input>,
    typing: bool,
    invalid: bool,
}
fn host() -> Harness<'static, State> {
    Harness::builder().with_context_setup(setup).with_size(vec2(400., 200.)).build_ui_state(
        |ui, s: &mut State| {
            let t = theme::Tokens::get(ui.ctx());
            let palette = theme::palette(ui, &t);
            let style = parameter::Style { palette: &palette, height: t.slider_row_h, plain: t.track, stops: None };
            let p = Parameter { id: "light.exposure", value: 0., default: 0., min: -5., max: 5., step: 0.05, position: 0.5, enabled: true };
            let row = parameter::row(
                ui,
                &style,
                Id::unique(("numeric-owner", s.owner)),
                p,
                parameter::Labels {
                    caption: "Exposure",
                    spoken: "Exposure",
                    shown: "0",
                    reset: "Reset Exposure",
                    reset_name: "Reset Exposure",
                    value_name: "Exposure value",
                    value_hint: "Click to type a value, drag to change it",
                },
            );
            let words =
                number::Text { value_name: "Exposure value", range_hint: "Enter a number from -5 to 5. Esc cancels.", control_id: "light.exposure" };
            let e = number::edit(ui, &row, "0", &words, Default::default());
            s.typing = e.typing;
            s.invalid = e.invalid;
            if e.input != Input::default() {
                s.requests.push(e.input);
            }
            row.paint(
                ui,
                &style,
                "Exposure",
                "0",
                p,
                if e.invalid {
                    parameter::Readout::Invalid
                } else if e.typing {
                    parameter::Readout::Typing
                } else {
                    parameter::Readout::Value
                },
            );
            if e.invalid {
                number::error(ui, &row, "0", &words);
            }
        },
        State::default(),
    )
}
#[test]
fn numeric_return_emits_once_and_leaves_normalization_to_the_runtime() {
    let mut h = host();
    h.run_steps(3);
    h.get_by_label("Exposure value").click();
    h.run_steps(3);
    h.event(egui::Event::Text("1,23".into()));
    h.run_steps(2);
    h.run_steps(2);
    assert!(h.state().requests.is_empty());
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().requests.len(), 1);
    assert_eq!(h.state().requests[0].motion, Some(Motion::Typed(1.23)));
    assert!(h.state().requests[0].begin && h.state().requests[0].end);
    assert!(!h.state().typing);
}
#[test]
fn an_invalid_number_stays_open_and_escape_returns_focus_without_committing() {
    let mut h = host();
    h.run_steps(3);
    h.get_by_label("Exposure value").click();
    h.run_steps(3);
    h.event(egui::Event::Text("999".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().typing && h.state().invalid);
    assert!(h.state().requests.is_empty());
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().requests.is_empty());
    assert!(!h.state().typing);
    assert!(h.get_by_label("Exposure").is_focused());
}
#[test]
fn a_numeric_draft_cannot_follow_its_owner_into_another_photo() {
    let mut h = host();
    h.run_steps(3);
    h.get_by_label("Exposure value").click();
    h.run_steps(3);
    h.event(egui::Event::Text("2".into()));
    h.run_steps(2);
    h.state_mut().owner = 1;
    h.run_steps(3);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().requests.is_empty());
    assert!(!h.state().typing);
}
