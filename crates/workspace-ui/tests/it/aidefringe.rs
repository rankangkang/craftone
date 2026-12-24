//! AI Defringe sections and Settings run on display data and return scoped typed requests only.
use super::import_forms::setup;
use egui::{Event, Key, Modifiers, PointerButton, Rect, accesskit::Role, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use lightcraft_workspace_api::{
    PhotoRef,
    aidefringe::{Model, PhotoState, Section, SectionAction, Settings, SettingsAction, SettingsRequest, StoreScope},
    edit::{Parameter, Ramp, Scalar},
};
use lightcraft_workspace_ui::{aidefringe, labels::Labels, registry};

const PHOTO: PhotoRef = PhotoRef { library: 7, id: 42 };
const SCOPE: StoreScope = StoreScope { library: 7, models: 3 };

fn amount(value: f64, enabled: bool) -> Scalar {
    Scalar {
        parameter: Parameter { id: "optics.aiDefringe", value, default: 0., min: 0., max: 100., step: 1., position: value / 100., enabled },
        label: "Amount",
        id: None,
        spoken: None,
        shown: format!("{value:.0}"),
        ramp: Ramp::Plain,
    }
}

fn section(has_model: bool, enabled: bool, state: PhotoState) -> Section {
    Section { photo: PHOTO, runtime: true, has_model, enabled, amount: amount(100., enabled), state }
}

fn model() -> Model {
    Model {
        id: "push".into(),
        name: "Test push".into(),
        version: "2".into(),
        licence: "MIT".into(),
        notice: Some("Trained on nothing at all.".into()),
    }
}

fn picked() -> Model {
    Model {
        id: "pick".into(),
        name: "Picked model".into(),
        version: "1".into(),
        licence: "Apache-2.0".into(),
        notice: Some("Picked model notice.".into()),
    }
}

fn settings() -> Settings {
    Settings {
        scope: SCOPE,
        dir: Some("/tmp/synthetic-defringe-models".into()),
        runtime: true,
        model: Some(model()),
        picked: Some(picked()),
        rejected: None,
    }
}

fn pointer<S>(h: &Harness<'_, S>, at: egui::Pos2, pressed: bool) {
    if pressed {
        h.event(Event::PointerMoved(at));
    }
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
}

#[test]
fn section_explains_missing_model_keeps_orphan_switch_and_reports_running_and_failed_work() {
    struct State {
        view: Section,
        actions: Vec<SectionAction>,
        ids: Vec<String>,
        rect: Option<Rect>,
        measure: bool,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(420., 300.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            let ctx = ui.ctx().clone();
            let mut draw = |ui: &mut egui::Ui| {
                s.actions.extend(aidefringe::header(ui, &s.view, &text));
                if let Some(action) = aidefringe::status(ui, &s.view, &text) {
                    s.actions.push(action);
                }
            };
            if s.measure {
                craft::ui::runtime::measure::run(&ctx, || draw(ui));
            } else {
                draw(ui);
            }
            let (rects, _) = registry::take_registries(ui.ctx());
            s.rect = rects.iter().find(|(id, _)| id == "aidefringe:retry").map(|(_, rect)| *rect);
            s.ids = rects.into_iter().map(|(id, _)| id).collect();
        },
        State { view: section(false, false, PhotoState::Off), actions: Vec::new(), ids: Vec::new(), rect: None, measure: false },
    );
    h.run_steps(3);
    h.get_by_label("Removes colour fringes of every hue with a trained model. Install one first, in Settings under AI Defringe.");
    assert!(h.state().ids.iter().any(|id| id == "aidefringe:settings"));
    assert!(!h.state().ids.iter().any(|id| id == "aidefringe:enabled"));
    h.get_by_label("Open Settings…").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [SectionAction::OpenSettings]);
    h.state_mut().actions.clear();

    // A photo left on without a model still offers its switch to turn it off.
    h.state_mut().view = section(false, true, PhotoState::Off);
    h.run_steps(3);
    assert!(h.state().ids.iter().any(|id| id == "aidefringe:enabled"));
    h.get_by_label("AI Defringe").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [SectionAction::SetEnabled { photo: PHOTO, enabled: false }]);
    h.state_mut().actions.clear();

    h.state_mut().view = section(true, true, PhotoState::Running { done: 1, total: 2 });
    h.run_steps(3);
    let bar = h.get_by_label("Removing fringes… 50%");
    assert_eq!(bar.accesskit_node().numeric_value(), Some(50.0));
    assert!(h.state().actions.is_empty());

    h.state_mut().view = section(true, true, PhotoState::Waiting { done: 0, total: 0 });
    h.run_steps(3);
    h.get_by_label("Starting AI Defringe…");

    h.state_mut().view = section(true, true, PhotoState::Failed("no runtime".into()));
    h.run_steps(3);
    h.get_by_label("AI Defringe failed: no runtime");
    let at = h.state().rect.expect("retry rect").center();
    pointer(&h, at, true);
    h.run_steps(2);
    h.state_mut().view.photo = PhotoRef { library: 7, id: 43 };
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert!(h.state().actions.is_empty(), "a held retry press must not follow onto another photo");
    h.state_mut().view.photo = PHOTO;
    h.run_steps(3);
    h.get_by_label("Try again").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().actions, [SectionAction::Retry { photo: PHOTO }]);
    h.state_mut().actions.clear();

    h.state_mut().view = section(true, false, PhotoState::Ready { changed: 7 });
    h.run_steps(3);
    assert!(h.query_by_label("Try again").is_none());
    assert!(h.query_by_label("Removing fringes… 50%").is_none());

    // Speculative passes publish nothing.
    h.state_mut().view = section(true, true, PhotoState::Running { done: 1, total: 2 });
    h.state_mut().measure = true;
    h.run_steps(2);
    assert!(h.state().ids.is_empty());
    assert!(h.state().actions.is_empty());
}

#[test]
fn settings_page_shows_terms_then_emits_each_scoped_action_once() {
    struct State {
        settings: Settings,
        can_pick: bool,
        requests: Vec<SettingsRequest>,
        ids: Vec<String>,
        accept: Option<Rect>,
        measure: bool,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(620., 900.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            let options = aidefringe::SettingsOptions { can_pick_file: s.can_pick };
            let mut draw = |ui: &mut egui::Ui| {
                if let Some(request) = aidefringe::settings_page(ui, &s.settings, options, &text) {
                    s.requests.push(request);
                }
            };
            if s.measure {
                let ctx = ui.ctx().clone();
                craft::ui::runtime::measure::run(&ctx, || draw(ui));
            } else {
                draw(ui);
            }
            let (rects, _) = registry::take_registries(ui.ctx());
            s.accept = rects.iter().find(|(id, _)| id == "aidefringe:accept").map(|(_, rect)| *rect);
            s.ids = rects.into_iter().map(|(id, _)| id).collect();
        },
        State { settings: settings(), can_pick: true, requests: Vec::new(), ids: Vec::new(), accept: None, measure: false },
    );
    h.run_steps(3);
    h.get_by_label("Test push");
    h.get_by_label("Picked model");
    h.get_by_label("Licence: MIT");
    h.get_by_label("Licence: Apache-2.0");
    h.get_by_label("Trained on nothing at all.");
    h.get_by_label("Picked model notice.");
    h.get_by_label("Installing it means you accept its licence and its notice above.");
    for id in ["aidefringe:remove", "aidefringe:installFile", "aidefringe:accept", "aidefringe:cancel"] {
        assert!(h.state().ids.iter().any(|name| name == id), "missing {id}: {:?}", h.state().ids);
    }

    h.get_by_label("Remove").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope: SCOPE, action: SettingsAction::RemoveModel }));

    h.get_by_label("Install from file…").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope: SCOPE, action: SettingsAction::PickFile }));

    h.get_by_label("Accept and Install").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope: SCOPE, action: SettingsAction::AcceptPicked }));

    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope: SCOPE, action: SettingsAction::CancelPicked }));
    assert!(h.state().requests.is_empty());

    // A pointer held across a model-folder scope change releases on the new scope, not the old one.
    let at = h.state().accept.expect("accept rect").center();
    pointer(&h, at, true);
    h.run_steps(2);
    h.state_mut().settings.scope.models += 1;
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert!(h.state().requests.is_empty(), "stale scope release must not install");
    let scope = h.state().settings.scope;
    h.get_by_label("Accept and Install").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::AcceptPicked }));

    // No picker service, no install; no model, no Remove; measurement publishes nothing.
    h.state_mut().can_pick = false;
    h.state_mut().settings.picked = None;
    h.state_mut().settings.model = None;
    h.run_steps(3);
    h.get_by_label("No defringe model is installed. Craftone doesn't come with one: install any ONNX defringe model. A defringe-model.json beside it gives its name and licence; without one, Craftone names it after its file.");
    assert!(h.query_by_label("Remove").is_none());
    h.get_by_label("Install from file…").click();
    h.run_steps(2);
    assert!(h.state().requests.is_empty());

    h.state_mut().settings.dir = None;
    h.run_steps(3);
    h.get_by_label("This build has nowhere to keep a defringe model, so it cannot use one. (The desktop app has.)");
    assert!(h.query_by_label("Install from file…").is_none());

    h.state_mut().settings = settings();
    h.state_mut().can_pick = true;
    h.state_mut().measure = true;
    h.run_steps(2);
    assert!(h.state().ids.is_empty(), "measurement publishes no targets: {:?}", h.state().ids);
}

#[test]
fn settings_page_states_licence_and_notice_for_the_picked_model() {
    let mut s = settings();
    s.model = None;
    s.picked = Some(model());
    s.rejected = Some("The model description could not be read".into());
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(620., 800.)).build_ui_state(
        |ui, s: &mut Settings| {
            let _ = registry::take_registries(ui.ctx());
            let request = aidefringe::settings_page(ui, s, aidefringe::SettingsOptions { can_pick_file: true }, &Labels::default());
            assert!(request.is_none());
        },
        s,
    );
    h.run_steps(3);
    h.get_by_label("Licence: MIT");
    h.get_by_label("Trained on nothing at all.");
    h.get_by_label("The model description could not be read");
    h.get_by_role_and_label(Role::Button, "Accept and Install");
}
