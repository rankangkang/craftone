//! AI Denoise Detail, Settings and model-term surfaces use display data and return typed requests only.
use super::import_forms::setup;
use egui::{Event, Key, Modifiers, PointerButton, Rect, accesskit::Role, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use lightcraft_workspace_api::{
    PhotoRef,
    denoise::{
        Detail, DetailAction, DetailStatus, Device, DeviceKind, Download, DownloadState, Licence, Method, MethodChoice, Model, ModelTerms,
        PhotoState, RunOn, Running, Settings, SettingsAction, SettingsRequest, StoreScope, TermsKind, Work,
    },
    edit::{Parameter, Ramp, Scalar},
};
use lightcraft_workspace_ui::{denoise, labels::Labels, registry};

fn pointer<S>(h: &Harness<'_, S>, at: egui::Pos2, pressed: bool) {
    if pressed {
        h.event(Event::PointerMoved(at));
    }
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
}

fn photo() -> PhotoRef {
    PhotoRef { library: 11, id: 42 }
}

fn scalar(id: &'static str, value: f64) -> Scalar {
    Scalar {
        parameter: Parameter { id, value, default: 0., min: 0., max: 100., step: 1., position: value / 100., enabled: true },
        label: "Synthetic control",
        id: None,
        spoken: None,
        shown: format!("{value:.0}"),
        ramp: Ramp::Plain,
    }
}

fn model(id: &str, name: &str, installed: bool, selected: bool) -> Model {
    Model {
        id: id.into(),
        name: name.into(),
        version: "1".into(),
        provenance: Some("Synthetic images".into()),
        source: Some(format!("https://example.org/{id}")),
        size_bytes: Some(12_400_000),
        download_host: Some("example.org".into()),
        installed,
        selected,
        licence: Licence {
            name: "GPL-3.0".into(),
            commercial: "yes".into(),
            url: Some(format!("https://example.org/{id}/licence")),
            notice: "Synthetic licence notice".into(),
        },
        self_test: installed.then_some(true),
    }
}

fn detail(applicable: bool) -> Detail {
    Detail {
        photo: photo(),
        applicable,
        enabled: false,
        sharpening: vec![scalar("detail.sharpenAmount", 0.)],
        denoise_amount: scalar("enhance.denoise", 50.),
        noise: vec![scalar("detail.nrLuminance", 10.)],
        hot_pixels: Some(false),
        method: Some(Method {
            id: "custom".into(),
            name: "Studio".into(),
            version: "2".into(),
            available: false,
            choices: vec![
                MethodChoice { id: "builtin".into(), name: String::new(), version: String::new() },
                MethodChoice { id: "custom".into(), name: "Studio".into(), version: "2".into() },
            ],
        }),
    }
}

fn settings() -> Settings {
    Settings {
        scope: StoreScope { library: 7, models: 3 },
        dir: Some("/tmp/synthetic-denoise-models".into()),
        runtime: true,
        default_model: Some("studio".into()),
        auto: false,
        cache_gb: 20,
        run_on: RunOn::Auto,
        models: vec![model("studio", "Studio", true, true)],
        downloads: vec![],
        work: Some(Work {
            ready: 2,
            queued: 1,
            running: Some(Running { photo: PhotoRef { library: 7, id: 9 }, name: "RAW_9.dng".into(), done: 2, total: 8 }),
            device: Device {
                kind: DeviceKind::Cpu,
                adapter: Some("Synthetic GPU".into()),
                reason: Some("No compatible graphics card.".into()),
                retry: true,
            },
            cache_files: 3,
            cache_bytes: 2_460_000,
        }),
    }
}

#[test]
fn detail_controls_use_real_focus_and_emit_one_action_for_the_displayed_photo() {
    struct State {
        detail: Detail,
        actions: Vec<DetailAction>,
        hot: Vec<bool>,
        ids: Vec<String>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(420., 160.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            if let Some(action) = denoise::detail_toggle(ui, &s.detail, &text) {
                s.actions.push(action);
            }
            if let Some(on) = denoise::hot_pixels(ui, &s.detail, &text) {
                s.hot.push(on);
            }
            s.ids = registry::take_registries(ui.ctx()).0.into_iter().map(|(id, _)| id).collect();
        },
        State { detail: detail(true), actions: Vec::new(), hot: Vec::new(), ids: Vec::new() },
    );
    h.run_steps(3);
    assert!(h.state().ids.iter().any(|id| id == "denoise:enabled"));
    assert!(h.state().ids.iter().any(|id| id == "check:detail.nrOutliers"));

    h.get_by_label("AI Denoise").focus();
    h.run_steps(2);
    assert!(h.get_by_label("AI Denoise").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().actions, [DetailAction::Toggle { photo: photo(), enabled: true }]);
    h.state_mut().actions.clear();

    h.get_by_label("AI Denoise").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [DetailAction::Toggle { photo: photo(), enabled: true }]);
    h.state_mut().actions.clear();

    h.state_mut().detail.applicable = false;
    h.run_steps(2);
    h.get_by_label("AI Denoise").click();
    h.run_steps(2);
    assert!(h.state().actions.is_empty(), "a disabled denoiser cannot be switched on");
    h.state_mut().detail.applicable = true;
    h.run_steps(2);

    h.get_by_label("Remove Hot Pixels").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Remove Hot Pixels").is_focused());
    h.key_press(Key::Space);
    h.run_steps(2);
    assert_eq!(h.state().hot, [true]);

    h.state_mut().detail.hot_pixels = None;
    h.run_steps(2);
    assert!(h.query_by_label("Remove Hot Pixels").is_none(), "non-raw photos do not offer hot-pixel removal");
}

#[test]
fn detail_status_hands_pending_work_back_as_one_request_and_exposes_progress() {
    struct State {
        detail: Detail,
        status: DetailStatus,
        actions: Vec<DetailAction>,
        expedite: usize,
    }
    let mut detail = detail(true);
    detail.enabled = true;
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(420., 180.)).build_ui_state(
        |ui, s: &mut State| {
            let out = denoise::detail_status(ui, &s.detail, &s.status, &Labels::default());
            s.expedite += usize::from(out.expedite_pump);
            if let Some(action) = out.action {
                s.actions.push(action);
            }
        },
        State { detail, status: DetailStatus { state: PhotoState::Idle, auto: true }, actions: Vec::new(), expedite: 0 },
    );
    h.run_steps(3);
    assert!(h.state().expedite > 0);
    h.get_by_label("Waiting to start…");
    assert!(h.state().actions.is_empty());

    h.state_mut().status.auto = false;
    h.run_steps(3);
    h.get_by_label("Make it now").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().actions, [DetailAction::Make { photo: photo() }]);
    h.state_mut().actions.clear();

    h.state_mut().status.state = PhotoState::Queued { ahead: 2 };
    h.run_steps(3);
    h.get_by_label("In line for AI Denoise (2 ahead)…");
    assert!(h.state().actions.is_empty());

    h.state_mut().status.state = PhotoState::Running { done: 3, total: 10 };
    h.run_steps(3);
    let bar = h.get_by_label("Making the denoised picture… 30%");
    assert_eq!(bar.accesskit_node().numeric_value(), Some(30.0));

    h.state_mut().status.state = PhotoState::Failed { why: "no accelerator".into(), unsupported: false };
    h.run_steps(3);
    h.get_by_label("No accelerator.");
    h.get_by_label("Try again").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().actions, [DetailAction::Retry { photo: photo() }]);
    h.state_mut().actions.clear();

    h.state_mut().status.state = PhotoState::Failed { why: "this raw has no bayer sensor".into(), unsupported: true };
    h.run_steps(3);
    h.get_by_label("This raw has no bayer sensor.");
    assert!(h.query_by_label("Try again").is_none());
    assert!(h.state().actions.is_empty());
}

#[test]
fn speculative_detail_status_passes_do_not_request_a_pump() {
    #[derive(Clone, Copy, PartialEq)]
    enum Pass {
        Real,
        Measure,
        Sizing,
    }
    struct State {
        detail: Detail,
        status: DetailStatus,
        pass: Pass,
        expedite: usize,
    }
    let mut detail = detail(true);
    detail.enabled = true;
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(420., 180.)).build_ui_state(
        |ui, s: &mut State| {
            let ctx = ui.ctx().clone();
            let out = match s.pass {
                Pass::Real => denoise::detail_status(ui, &s.detail, &s.status, &Labels::default()),
                Pass::Measure => craft::ui::runtime::measure::run(&ctx, || denoise::detail_status(ui, &s.detail, &s.status, &Labels::default())),
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().sizing_pass().max_rect(ui.max_rect()));
                    denoise::detail_status(&mut child, &s.detail, &s.status, &Labels::default())
                }
            };
            s.expedite += usize::from(out.expedite_pump);
        },
        State { detail, status: DetailStatus { state: PhotoState::Idle, auto: true }, pass: Pass::Real, expedite: 0 },
    );
    h.run_steps(2);
    assert!(h.state().expedite > 0);
    for pass in [Pass::Measure, Pass::Sizing] {
        h.state_mut().pass = pass;
        h.state_mut().expedite = 0;
        h.run_steps(2);
        assert_eq!(h.state().expedite, 0, "speculative passes must not ask the host to expedite the pump");
    }
}

#[test]
fn a_held_hot_pixel_checkbox_does_not_carry_over_to_another_photo() {
    struct State {
        detail: Detail,
        events: Vec<(PhotoRef, bool)>,
        rect: Option<Rect>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(420., 160.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            if let Some(on) = denoise::hot_pixels(ui, &s.detail, &Labels::default()) {
                s.events.push((s.detail.photo, on));
            }
            s.rect = registry::take_registries(ui.ctx()).0.into_iter().find(|(id, _)| id == "check:detail.nrOutliers").map(|(_, rect)| rect);
        },
        State { detail: detail(true), events: Vec::new(), rect: None },
    );
    h.run_steps(3);
    let at = h.state().rect.expect("hot-pixel checkbox registered").center();
    pointer(&h, at, true);
    h.run_steps(3);
    assert!(h.state().events.is_empty());
    h.state_mut().detail.photo = PhotoRef { library: 11, id: 43 };
    h.run_steps(2);
    pointer(&h, at, false);
    h.run_steps(3);
    assert!(h.state().events.is_empty(), "a held release from the previous photo must not edit the new one");
    pointer(&h, at, true);
    h.run_steps(3);
    pointer(&h, at, false);
    h.run_steps(3);
    assert_eq!(h.state().events, [(PhotoRef { library: 11, id: 43 }, true)]);
}

#[test]
fn unavailable_methods_stay_explicit_and_an_installed_replacement_can_be_chosen() {
    struct State {
        detail: Detail,
        available: bool,
        actions: Vec<DetailAction>,
        ids: Vec<String>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(460., 260.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let out = denoise::detail_method(ui, &s.detail, &Labels::default());
            s.available = out.available;
            if let Some(action) = out.action {
                s.actions.push(action);
            }
            s.ids = registry::take_registries(ui.ctx()).0.into_iter().map(|(id, _)| id).collect();
        },
        State { detail: detail(true), available: true, actions: Vec::new(), ids: Vec::new() },
    );
    h.run_steps(3);
    assert!(!h.state().available);
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Denoise Method").value().as_deref(), Some("Studio (2) (unavailable)"));
    h.get_by_label("The saved method is unavailable. Choose an installed method or reinstall the saved model.");
    assert!(h.state().ids.iter().any(|id| id == "denoise:method"));

    h.get_by_role_and_label(Role::ComboBox, "Denoise Method").click();
    h.run_steps(3);
    assert!(h.state().ids.iter().any(|id| id == "denoise:method:custom"), "{:?}", h.state().ids);
    h.get_by_role_and_label(Role::ListBoxOption, "Studio (2)").click();
    h.run_steps(3);
    assert_eq!(h.state().actions, [DetailAction::SelectModel { photo: photo(), model: "custom".into() }]);

    h.state_mut().actions.clear();
    h.state_mut().detail.method.as_mut().unwrap().available = true;
    h.run_steps(3);
    assert!(h.state().available);
    assert!(h.query_by_label("The saved method is unavailable. Choose an installed method or reinstall the saved model.").is_none());
    h.get_by_role_and_label(Role::ComboBox, "Denoise Method").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::ListBoxOption, "Studio (2)").click();
    h.run_steps(3);
    assert!(h.state().actions.is_empty(), "the already selected method is not committed again");
    h.get_by_role_and_label(Role::ComboBox, "Denoise Method").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::ListBoxOption, "Built-in").click();
    h.run_steps(3);
    assert_eq!(h.state().actions, [DetailAction::SelectModel { photo: photo(), model: "builtin".into() }]);
}

#[test]
fn settings_controls_emit_one_scoped_request_per_activation() {
    struct State {
        settings: Settings,
        requests: Vec<SettingsRequest>,
        ids: Vec<String>,
        speed_choices: Vec<Rect>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(760., 1100.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let options = denoise::SettingsOptions { can_pick_file: true, rejected: None, joined_choices: false };
            if let Some(request) = denoise::settings_page(ui, &s.settings, &Labels::default(), options) {
                s.requests.push(request);
            }
            let registered = registry::take_registries(ui.ctx()).0;
            s.speed_choices = registered.iter().filter(|(id, _)| id.starts_with("button:denoiseRunOn-")).map(|(_, rect)| *rect).collect();
            s.ids = registered.into_iter().map(|(id, _)| id).collect();
        },
        State { settings: settings(), requests: Vec::new(), ids: Vec::new(), speed_choices: Vec::new() },
    );
    h.run_steps(3);
    let scope = h.state().settings.scope;
    assert!(h.state().ids.iter().any(|id| id == "denoise:installFile"));
    assert!(h.state().ids.iter().any(|id| id.starts_with("button:denoiseRunOn-")));
    assert_eq!(h.state().speed_choices.len(), 3);
    assert!(h.state().speed_choices.windows(2).all(|pair| pair[0].center().x < pair[1].center().x));
    assert!(h.state().speed_choices.windows(2).all(|pair| (pair[0].center().y - pair[1].center().y).abs() < 0.5));

    h.get_by_label("Install from file…").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::PickModelFile }));

    h.get_by_label("Processor").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::SetRunOn(RunOn::Cpu) }));

    let auto = "Make the denoised picture of the photos I am looking at";
    h.get_by_label(auto).focus();
    h.run_steps(2);
    assert!(h.get_by_label(auto).is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::SetAuto(true) }));

    h.get_by_label("Denoise all photos with an Amount").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::QueueAll }));

    h.get_by_label("Stop").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::CancelAll }));

    h.get_by_label("Clear cache").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::ClearCache }));

    h.get_by_role_and_label(Role::ComboBox, "Cache limit").focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(3);
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::SetCacheGb(50) }));
    assert!(h.state().requests.is_empty());
}

#[test]
fn model_rows_keep_default_install_download_and_removal_requests_scoped() {
    struct State {
        settings: Settings,
        requests: Vec<SettingsRequest>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(760., 1100.)).build_ui_state(
        |ui, s: &mut State| {
            let options = denoise::SettingsOptions { can_pick_file: true, rejected: None, joined_choices: false };
            if let Some(request) = denoise::settings_page(ui, &s.settings, &Labels::default(), options) {
                s.requests.push(request);
            }
        },
        State { settings: settings(), requests: Vec::new() },
    );
    h.run_steps(3);
    let scope = h.state().settings.scope;

    h.get_by_label("Use Built-in").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::SelectDefault(None) }));
    h.get_by_label("Remove").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::RemoveModel("studio".into()) }));

    h.state_mut().settings.models = vec![model("beta", "Beta", false, false)];
    h.run_steps(3);
    h.get_by_label("Open page").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::OpenPage("https://example.org/beta".into()) }));
    h.get_by_label("Download").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::Download("beta".into()) }));

    h.state_mut().settings.downloads = vec![Download { id: "beta".into(), state: DownloadState::Running { bytes: 5_000_000, total: 10_000_000 } }];
    h.run_steps(3);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::CancelDownload("beta".into()) }));

    h.state_mut().settings.downloads = vec![Download { id: "beta".into(), state: DownloadState::Failed { error: Some("no space left".into()) } }];
    h.run_steps(3);
    h.get_by_label("No space left.");
    h.get_by_label("Try again").click();
    h.run_steps(2);
    assert_eq!(h.state_mut().requests.pop(), Some(SettingsRequest { scope, action: SettingsAction::Download("beta".into()) }));
    assert!(h.state().requests.is_empty());
}

#[test]
fn held_settings_presses_do_not_cross_into_a_replaced_scope() {
    struct State {
        settings: Settings,
        requests: Vec<SettingsRequest>,
        rects: Vec<(String, Rect)>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(760., 1100.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let options = denoise::SettingsOptions { can_pick_file: true, rejected: None, joined_choices: false };
            if let Some(request) = denoise::settings_page(ui, &s.settings, &Labels::default(), options) {
                s.requests.push(request);
            }
            s.rects = registry::take_registries(ui.ctx()).0;
        },
        State { settings: settings(), requests: Vec::new(), rects: Vec::new() },
    );
    let controls = [
        ("denoise:queueAll", SettingsAction::QueueAll),
        ("check:settings.denoiseAuto", SettingsAction::SetAuto(true)),
        ("denoise:off:studio", SettingsAction::SelectDefault(None)),
        ("denoise:installFile", SettingsAction::PickModelFile),
    ];
    for (index, (id, expected)) in controls.into_iter().enumerate() {
        let old = StoreScope { library: 20 + index as u64, models: 30 + index as u64 };
        let next = StoreScope { library: old.library + 100, models: old.models + 100 };
        h.state_mut().settings.scope = old;
        h.state_mut().requests.clear();
        h.run_steps(3);
        let at = h.state().rects.iter().find(|(rid, _)| rid == id).unwrap_or_else(|| panic!("{id} registered")).1.center();
        pointer(&h, at, true);
        h.run_steps(3);
        assert!(h.state().requests.is_empty(), "{id}: press alone emits nothing");
        h.state_mut().settings.scope = next;
        h.run_steps(2);
        pointer(&h, at, false);
        h.run_steps(3);
        assert!(h.state().requests.is_empty(), "{id}: release after scope replacement must be dropped");
        pointer(&h, at, true);
        h.run_steps(3);
        pointer(&h, at, false);
        h.run_steps(3);
        assert_eq!(h.state().requests, [SettingsRequest { scope: next, action: expected }], "{id}: fresh activation in the new scope works");
    }
}

#[test]
fn speculative_settings_passes_register_and_emit_nothing() {
    #[derive(Clone, Copy, PartialEq)]
    enum Pass {
        Real,
        Measure,
        Sizing,
    }
    struct State {
        settings: Settings,
        pass: Pass,
        requests: Vec<SettingsRequest>,
        ids: Vec<(String, Rect)>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(760., 900.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let ctx = ui.ctx().clone();
            let options = denoise::SettingsOptions { can_pick_file: true, rejected: None, joined_choices: false };
            let request = match s.pass {
                Pass::Real => denoise::settings_page(ui, &s.settings, &Labels::default(), options),
                Pass::Measure => craft::ui::runtime::measure::run(&ctx, || denoise::settings_page(ui, &s.settings, &Labels::default(), options)),
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().sizing_pass().max_rect(ui.max_rect()));
                    denoise::settings_page(&mut child, &s.settings, &Labels::default(), options)
                }
            };
            if let Some(request) = request {
                s.requests.push(request);
            }
            s.ids = registry::take_registries(ui.ctx()).0;
        },
        State { settings: settings(), pass: Pass::Real, requests: Vec::new(), ids: Vec::new() },
    );
    h.run_steps(3);
    let at = h.state().ids.iter().find(|(id, _)| id == "denoise:queueAll").unwrap().1.center();
    assert!(!h.state().ids.is_empty());

    for pass in [Pass::Measure, Pass::Sizing] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().ids.is_empty());
        h.event(Event::PointerMoved(at));
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(2);
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
        assert!(h.state().requests.is_empty());
    }

    h.state_mut().pass = Pass::Real;
    h.run_steps(3);
    h.get_by_label("Denoise all photos with an Amount").click();
    h.run_steps(2);
    let scope = h.state().settings.scope;
    assert_eq!(h.state().requests, [SettingsRequest { scope, action: SettingsAction::QueueAll }]);
}

#[test]
fn model_terms_show_unsupported_files_and_return_page_and_acceptance_events_once() {
    struct State {
        terms: ModelTerms,
        accepted: bool,
        accepted_events: Vec<bool>,
        pages: Vec<String>,
    }
    let unsupported = ModelTerms {
        kind: TermsKind::Unsupported,
        denoise: false,
        path: None,
        download: None,
        file_name: "model.onnx".into(),
        size_bytes: Some(1_500_000),
        model: None,
        already_installed: false,
        host: None,
        assumptions: vec![],
        reason: Some("no denoise manifest".into()),
    };
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(560., 500.)).build_ui_state(
        |ui, s: &mut State| {
            let out = denoise::model_terms(ui, &s.terms, s.accepted, &Labels::default());
            if let Some(on) = out.accepted {
                s.accepted = on;
                s.accepted_events.push(on);
            }
            if let Some(url) = out.open_page {
                s.pages.push(url);
            }
        },
        State { terms: unsupported, accepted: false, accepted_events: Vec::new(), pages: Vec::new() },
    );
    h.run_steps(3);
    h.get_by_label("This file cannot be used yet");
    h.get_by_label("No denoise manifest.");
    h.get_by_label("model.onnx · 1.5 MB");
    assert!(h.query_by_label("I have read these terms and accept them for my own use").is_none());

    h.state_mut().terms = ModelTerms {
        kind: TermsKind::Model,
        denoise: true,
        path: None,
        download: Some("studio".into()),
        file_name: "studio".into(),
        size_bytes: Some(12_400_000),
        model: Some(model("studio", "Studio", false, false)),
        already_installed: false,
        host: Some("example.org".into()),
        assumptions: vec![],
        reason: None,
    };
    h.run_steps(3);
    h.get_by_label("Studio");
    h.get_by_label("GPL-3.0 · commercial use subject to GPL conditions");
    h.get_by_label("Open the model's page").click();
    h.run_steps(2);
    assert_eq!(h.state().pages, ["https://example.org/studio"]);

    let accept = "I have read these terms and accept them for my own use";
    h.get_by_label(accept).focus();
    h.run_steps(2);
    assert!(h.get_by_label(accept).is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().accepted_events, [true]);
    h.key_press(Key::Space);
    h.run_steps(2);
    assert_eq!(h.state().accepted_events, [true, false]);

    h.state_mut().terms.kind = TermsKind::Draft;
    h.state_mut().terms.assumptions = vec!["denoise-domain".into()];
    h.run_steps(3);
    h.get_by_label("Craftone does not know this model, so it assumed:");
    h.get_by_label("•  denoise-domain");
}

#[test]
fn detail_and_settings_bars_expose_their_widths_labels_and_accessible_values() {
    struct State {
        widths: [f32; 2],
        ids: Vec<String>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(800., 160.)).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let text = Labels::default();
            s.widths = [
                denoise::detail_bar(ui, 3, 10, &text).rect.width(),
                denoise::settings_bar(ui, 3, 10, "Denoising RAW_9.dng: 3 of 10 tiles").rect.width(),
            ];
            s.ids = registry::take_registries(ui.ctx()).0.into_iter().map(|(id, _)| id).collect();
        },
        State { widths: [0.; 2], ids: Vec::new() },
    );
    h.run_steps(3);
    assert_eq!(h.state().widths, [240.0, 380.0]);
    assert!(h.state().ids.iter().any(|id| id == "denoise:progress"));
    assert!(h.state().ids.iter().any(|id| id == "denoise:settingsProgress"));
    let detail = h.get_by_role_and_label(Role::ProgressIndicator, "Making the denoised picture… 30%");
    assert_eq!(detail.accesskit_node().numeric_value(), Some(30.0));
    let settings = h.get_by_role_and_label(Role::ProgressIndicator, "Denoising RAW_9.dng: 3 of 10 tiles");
    assert_eq!(settings.accesskit_node().numeric_value(), Some(30.0));

    let mut unknown = Harness::builder()
        .with_context_setup(setup)
        .with_size(vec2(800., 100.))
        .build_ui_state(|ui, width: &mut f32| *width = denoise::detail_bar(ui, 0, 0, &Labels::default()).rect.width(), 0.);
    unknown.run_steps(3);
    assert_eq!(*unknown.state(), 240.0);
    let bar = unknown.get_by_role_and_label(Role::ProgressIndicator, "Starting…");
    assert_eq!(bar.accesskit_node().numeric_value(), None);
}
