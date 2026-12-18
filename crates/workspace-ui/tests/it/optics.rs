//! Optics, lens-profile picker and Defringe controls run on display data and typed actions only.
use super::import_forms::setup;
use egui::{Event, Key, Modifiers, PointerButton, Rect, accesskit::Role, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::{Parameter, Ramp, Scalar},
    optics::{Action, LensInfo, LensPicker, LensReadout, Optics},
};
use lightcraft_workspace_ui::{labels::Labels, optics, registry};
use std::sync::Arc;

const PHOTO: PhotoRef = PhotoRef { library: 11, id: 42 };

fn scalar(id: &'static str, value: f64) -> Scalar {
    Scalar {
        parameter: Parameter { id, value, default: 0., min: -100., max: 100., step: 1., position: (value + 100.) / 200., enabled: true },
        label: "Synthetic control",
        id: None,
        spoken: None,
        shown: format!("{value:.0}"),
        ramp: Ramp::Plain,
    }
}

fn model(photo: PhotoRef) -> Optics {
    Optics {
        photo,
        remove_ca: false,
        lens_profile: true,
        lens: Some(LensInfo {
            readout: LensReadout::Chosen("Testcam 50mm f/1.8".into()),
            picker: Some(LensPicker {
                key: 7,
                current: Some("Testcam 50mm f/1.8".into()),
                names: Arc::from(vec!["Othercam 35mm f/2".to_owned(), "Testcam 50mm f/1.8".to_owned()]),
            }),
        }),
        profile: vec![scalar("optics.profileDistortion", 0.)],
        manual: vec![scalar("optics.distortion", 0.)],
        defringe: vec![scalar("optics.defringePurple", 0.)],
        lateral: vec![scalar("optics.caRed", 0.)],
    }
}

#[test]
fn header_registers_real_targets_emits_one_action_and_ignores_measurement_or_stale_presses() {
    struct State {
        model: Optics,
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
            let mut draw = |ui: &mut egui::Ui| s.actions.extend(optics::header(ui, &s.model, &text));
            if s.measure {
                craft::ui::runtime::measure::run(&ctx, || draw(ui));
            } else {
                draw(ui);
            }
            let (rects, _) = registry::take_registries(ui.ctx());
            s.rect = rects.iter().find(|(id, _)| id == "check:optics.lensProfile").map(|(_, rect)| *rect);
            s.ids = rects.into_iter().map(|(id, _)| id).collect();
        },
        State { model: model(PHOTO), actions: Vec::new(), ids: Vec::new(), rect: None, measure: false },
    );
    h.run_steps(3);
    for id in ["check:optics.removeCA", "check:optics.lensProfile", "optics:lensProfile", "combo:lensProfile"] {
        assert!(h.state().ids.iter().any(|name| name == id), "missing {id}: {:?}", h.state().ids);
    }
    h.get_by_label("Profile: Testcam 50mm f/1.8 (chosen)");

    h.get_by_label("Remove Chromatic Aberration").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Remove Chromatic Aberration").is_focused());
    h.key_press(Key::Space);
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::SetRemoveCa { photo: PHOTO, value: true }]);
    h.state_mut().actions.clear();

    h.get_by_label("Enable Lens Corrections").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::SetLensProfile { photo: PHOTO, value: false }]);
    h.state_mut().actions.clear();

    h.state_mut().measure = true;
    h.run_steps(2);
    assert!(h.state().ids.is_empty(), "measurement publishes no targets: {:?}", h.state().ids);
    h.state_mut().measure = false;
    h.run_steps(2);

    let at = h.state().rect.expect("checkbox rect").center();
    pointer(&h, at, true);
    h.run_steps(2);
    h.state_mut().model.photo = PhotoRef { library: 11, id: 43 };
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert!(h.state().actions.is_empty(), "a held release from another photo must not edit the new one");
    pointer(&h, at, true);
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert_eq!(h.state().actions, [Action::SetLensProfile { photo: PhotoRef { library: 11, id: 43 }, value: false }]);
}

fn pointer<S>(h: &Harness<'_, S>, at: egui::Pos2, pressed: bool) {
    if pressed {
        h.event(Event::PointerMoved(at));
    }
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
}

#[test]
fn every_lens_readout_explains_the_source_or_why_there_is_none() {
    let text = Labels::default();
    let cases = [
        (LensReadout::FromFile, "Profile: from the file (the camera's own correction)".to_owned()),
        (LensReadout::Chosen("Testcam 50mm".into()), "Profile: Testcam 50mm (chosen)".to_owned()),
        (LensReadout::Database("Testcam 50mm".into()), "Profile: Testcam 50mm (lens database)".to_owned()),
        (LensReadout::RenderedImage, "Lens profiles apply to raw files only. Any correction the camera made is already in this image.".to_owned()),
        (LensReadout::PreviewOnly, "Lens profiles apply to raws Craftone develops. This one is shown from its embedded preview.".to_owned()),
        (LensReadout::Video, "Lens profiles apply to photos only.".to_owned()),
        (LensReadout::DownloadingDatabase, "Downloading the lens database…".to_owned()),
        (LensReadout::DatabaseFailed, "The lens database could not be downloaded. Craftone tries again the next time it starts.".to_owned()),
        (LensReadout::NoLens, "This file names no lens.".to_owned()),
        (LensReadout::NotFound("EF35mm".into()), "No lens profile found for EF35mm.".to_owned()),
    ];
    for (readout, expected) in cases {
        assert_eq!(optics::readout_text(&readout, &text), expected);
    }
}

#[test]
fn lens_picker_filters_picks_restores_focus_and_asks_once_per_key() {
    struct State {
        key: u64,
        chosen: Option<String>,
        picked: Vec<String>,
        asked: usize,
        measure: bool,
        ids: Vec<String>,
    }
    let names = ["Othercam 35mm f/2", "Testcam 18-55mm f/3.5-5.6", "Testcam 50mm f/1.8"].map(str::to_owned).to_vec();
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(380., 420.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            let chosen = s.chosen.clone();
            let names = names.clone();
            let mut draw = |ui: &mut egui::Ui| {
                if let Some(picked) = optics::lens_profile_picker(
                    ui,
                    PHOTO,
                    s.key,
                    chosen.as_deref(),
                    || {
                        s.asked += 1;
                        names.clone()
                    },
                    &text,
                ) {
                    s.picked.push(picked);
                }
            };
            if s.measure {
                let ctx = ui.ctx().clone();
                craft::ui::runtime::measure::run(&ctx, || draw(ui));
            } else {
                draw(ui);
            }
            s.ids = registry::take_registries(ui.ctx()).0.into_iter().map(|(id, _)| id).collect();
        },
        State { key: 7, chosen: None, picked: Vec::new(), asked: 0, measure: false, ids: Vec::new() },
    );
    h.run_steps(3);
    assert!(h.state().ids.iter().any(|id| id == "combo:lensProfile"));
    assert_eq!(h.state().asked, 1);
    let combo = h.get_by_role_and_label(Role::ComboBox, "Lens Profile");
    assert_eq!(combo.value().as_deref(), Some("Choose…"));

    h.get_by_role_and_label(Role::ComboBox, "Lens Profile").click();
    h.run_steps(3);
    assert_eq!(h.state().asked, 1, "opening does not ask again");
    h.event(Event::Text("testcam 50".into()));
    h.run_steps(3);
    h.get_by_role_and_label(Role::ListBoxOption, "Testcam 50mm f/1.8").click();
    h.run_steps(3);
    assert_eq!(h.state().picked, ["Testcam 50mm f/1.8"]);
    assert_eq!(h.state().asked, 1);

    h.state_mut().chosen = Some("Testcam 50mm f/1.8".into());
    h.run_steps(3);
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Lens Profile").value().as_deref(), Some("Testcam 50mm f/1.8"));

    // Escape closes without a pick and gives the keyboard back to the field.
    h.get_by_role_and_label(Role::ComboBox, "Lens Profile").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().picked.len() == 1);
    assert!(h.get_by_role_and_label(Role::ComboBox, "Lens Profile").is_focused());

    // Changing the key asks for the list again; measurement passes ask for nothing.
    h.state_mut().measure = true;
    h.state_mut().key = 8;
    h.run_steps(3);
    assert_eq!(h.state().asked, 1);
    assert!(h.state().ids.is_empty());
    h.state_mut().measure = false;
    h.run_steps(3);
    assert_eq!(h.state().asked, 2);
}

#[test]
fn defringe_row_and_sample_fringe_emit_typed_tool_actions_only_when_real() {
    struct State {
        photo: PhotoRef,
        open: bool,
        active: bool,
        clicks: usize,
        actions: Vec<Action>,
        ids: Vec<String>,
        measure: bool,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(380., 180.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            let ctx = ui.ctx().clone();
            let mut draw = |ui: &mut egui::Ui| {
                if optics::defringe_row(ui, s.photo, s.open, false, &text) {
                    s.clicks += 1;
                    s.open = !s.open;
                }
                if let Some(action) = optics::sample_fringe(ui, s.photo, s.active, &text) {
                    s.actions.push(action);
                }
            };
            if s.measure {
                craft::ui::runtime::measure::run(&ctx, || draw(ui));
            } else {
                draw(ui);
            }
            s.ids = registry::take_registries(ui.ctx()).0.into_iter().map(|(id, _)| id).collect();
        },
        State { photo: PHOTO, open: false, active: false, clicks: 0, actions: Vec::new(), ids: Vec::new(), measure: false },
    );
    h.run_steps(3);
    assert!(h.state().ids.iter().any(|id| id == "flyout:defringe"));
    assert!(h.state().ids.iter().any(|id| id == "button:tat-defringe"));
    h.get_by_label("Defringe").click();
    h.run_steps(2);
    assert_eq!((h.state().clicks, h.state().open), (1, true));

    h.get_by_label("Sample Fringe").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::SetTool { photo: PHOTO, tool: Some(lightcraft_workspace_api::optics::Tool::SampleFringe) }]);
    h.state_mut().actions.clear();
    h.state_mut().active = true;
    h.run_steps(2);
    h.get_by_label("Sample Fringe").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::SetTool { photo: PHOTO, tool: None }]);

    h.state_mut().measure = true;
    h.run_steps(2);
    assert!(h.state().ids.is_empty());
    assert!(h.state().actions.len() == 1, "measurement adds no action");
}
